//! Python-only execution: unchanged memory, one persistent external interpreter per chat.

mod bridge;
mod install;
mod kernel;
pub mod said;
#[cfg(test)]
mod tests;

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};

use alpaa_core::{Say, ToolSpec};
use parking_lot::Mutex;
use serde_json::{Value, json};

use crate::conversations::{self, Meta, Parent};
use crate::{Engine, Inner};

pub const NAME: &str = "python";
struct Slot {
    halt: tokio_util::sync::CancellationToken,
    kernel: tokio::sync::Mutex<Option<Arc<kernel::Kernel>>>,
}

/// Runtime objects are never serialized or replayed after restart.
#[derive(Default)]
pub(crate) struct Kernels {
    slots: Mutex<HashMap<String, Arc<Slot>>>,
}

impl Kernels {
    pub(crate) fn stop(&self, id: &str, rt: &tokio::runtime::Handle) {
        // Shared outside the book's lock, including when installation still holds the slot.
        let slot = self.slots.lock().get(id).map(Arc::clone);
        if let Some(slot) = slot {
            slot.halt.cancel();
            let kernel = slot
                .kernel
                .try_lock()
                .ok()
                .and_then(|s| s.as_ref().map(Arc::clone));
            if let Some(kernel) = kernel {
                kernel.invalidate();
                // Process enumeration and waiting never run on a front end's calling thread.
                rt.spawn_blocking(move || kernel.stop());
            }
        }
    }

    pub(crate) fn stop_all(&self, rt: &tokio::runtime::Handle) {
        // Owned keys outlive the book lock while each runtime is cancelled.
        let ids: Vec<String> = self.slots.lock().keys().cloned().collect();
        for id in ids {
            self.stop(&id, rt);
        }
    }
}

pub fn specs() -> Arc<[ToolSpec]> {
    static SPECS: OnceLock<Arc<[ToolSpec]>> = OnceLock::new();
    // Shared: one immutable schema for the entire process and every transport.
    Arc::clone(SPECS.get_or_init(|| {
        // Owned once: schema and prose form the fixed cached tool prefix.
        vec![ToolSpec { name: NAME.into(), description: format!("Before acting in a project, read and follow its AGENTS.md, CLAUDE.md and applicable ancestor/subdirectory instructions, with every referenced instruction document, using Python. {DESCRIPTION}"), schema: json!({
            "type":"object", "additionalProperties":false,
            "properties":{"code":{"type":"string","description":"Python code in the persistent kernel. The last expression is shown."}},
            "required":["code"]
        }) }].into()
    }))
}

const DESCRIPTION: &str = "Execute Python in this chat's persistent, full-access interpreter. Variables and functions persist while a1pa runs; a fresh kernel after restart or Stop is announced, and old cells are never replayed. Use standard Python for files, search, computation and subprocesses. Print only the information you need in context; large values may stay in variables. Preimported helpers: zoom(id,n=1,at=0) opens a memory line (n=1 gives the whole message and images), date(id); display_image(path) attaches an image; background(argv,cwd=None,shell=False) runs a command whose end wakes this chat, job_output(id), stop_job(id); mcp.tools(server=None,tool=None) discovers configured servers and schemas, mcp.call(server,tool,input={}); ask(questions=[],next=None) returns immediately and shows user cards (each question has question, context, options[{label,detail,recommended}], multiple, blocks); goal(objective=None,status=None,reason=None) uses this chat's goal and its reviewer, set only at the user's request, complete only with evidence, paused only at the user's request, blocked only when the user is needed; set_wake(name,every,instruction,runs=None,until=None), remove_wake(name). A wake's cadence is 10m, 2h, 1d or five-field cron; end your turn meanwhile. No subagents are preimported. Read help(helper) for details. Memory is accessible only by zoom and date, never by reading or searching its storage. Full access applies to every cell: Python can write, use the network and launch programs.";

impl Inner {
    pub(crate) fn python_state(&self, id: &str) -> &'static str {
        let slots = self.python.slots.lock();
        let alive = slots
            .get(id)
            .filter(|s| !s.halt.is_cancelled())
            .and_then(|s| s.kernel.try_lock().ok())
            .is_some_and(|s| s.as_ref().is_some_and(|k| !k.dead.load(Ordering::Acquire)));
        if alive {
            "The Python kernel remains alive from earlier cells in this running app. Inspect its variables explicitly when needed.\n\n"
        } else {
            "The next Python cell starts a fresh kernel. No variables or live tasks from earlier kernels survive and no earlier code is replayed; files already written still exist.\n\n"
        }
    }
    pub(crate) fn python_only(&self, id: &str) -> bool {
        self.convs.lock().get(id).is_some_and(|m| m.python_only)
    }

    pub(crate) async fn python_call(self: &Arc<Self>, id: &str, input: &Value) -> Say {
        let Some(code) = input["code"].as_str() else {
            return Say::text("python takes code, a Python string.");
        };
        let slot = {
            let mut slots = self.python.slots.lock();
            // One shared slot serializes first launch per conversation, never all conversations.
            let slot = slots.entry(id.to_string()).or_insert_with(|| {
                Arc::new(Slot {
                    halt: tokio_util::sync::CancellationToken::new(),
                    kernel: tokio::sync::Mutex::new(None),
                })
            });
            if slot.halt.is_cancelled() {
                // A new generation owns a fresh slot; an old call can never install into it.
                *slot = Arc::new(Slot {
                    halt: tokio_util::sync::CancellationToken::new(),
                    kernel: tokio::sync::Mutex::new(None),
                });
            }
            Arc::clone(slot)
        };
        tokio::select! {
            biased;
            _ = slot.halt.cancelled() => Say::text("The user stopped Python. The next cell uses a fresh kernel; no earlier cell is replayed."),
            said = self.python_in_slot(id, code, &slot) => said,
        }
    }

    async fn python_in_slot(self: &Arc<Self>, id: &str, code: &str, owner: &Slot) -> Say {
        let mut slot = owner.kernel.lock().await;
        let fresh = slot.as_ref().is_none_or(|k| k.dead.load(Ordering::Acquire));
        if fresh {
            let mut attempt = 0u32;
            let python = loop {
                let resolved = install::resolve_with_progress(&self.paths.data, |progress| {
                    // A transient turn state reaches all interfaces; no installation state enters the prompt.
                    let why = match progress {
                        install::Progress::Fetching { got, of } => said::downloading()
                            .replace("{got}", &got.to_string())
                            .replace("{of}", &of.to_string()),
                        install::Progress::Unpacking => said::unpacking().to_string(),
                    };
                    self.turn_state(
                        id,
                        crate::TurnState::Waiting {
                            why,
                            until: None,
                            limit: false,
                            in_call: true,
                            folder: None,
                        },
                    );
                })
                .await;
                match resolved {
                    Ok(python) => break python,
                    Err(why) => {
                        // Installation is a host concern; a transient download needs no model decision.
                        let wait = [5, 15, 60][attempt.min(2) as usize];
                        attempt = attempt.saturating_add(1);
                        let until = conversations::now_ms() + wait * 1000;
                        self.turn_state(
                            id,
                            crate::TurnState::Waiting {
                                why,
                                until: Some(until),
                                limit: false,
                                in_call: true,
                                folder: None,
                            },
                        );
                        tokio::time::sleep(std::time::Duration::from_secs(wait as u64)).await;
                    }
                }
            };
            self.turn_state(id, crate::TurnState::Running);
            if self.leaving() {
                return Say::text("The engine is closing; no Python cell was started.");
            }
            // Owned: the launch outlives the metadata borrow, using the first working folder.
            let folder = self
                .convs
                .lock()
                .get(id)
                .and_then(|m| m.folders.first().cloned());
            static NEXT: AtomicU64 = AtomicU64::new(1 << 62);
            let generation = NEXT.fetch_add(1, Ordering::Relaxed);
            match kernel::Kernel::start(
                &python,
                folder.as_deref(),
                generation,
                Arc::downgrade(self),
                id.to_string(),
            )
            .await
            {
                Ok(kernel) => *slot = Some(kernel),
                Err(e) => return Say::text(e),
            }
        }
        // Shared: the slot keeps the live kernel while this cell owns an execution lease.
        let kernel = Arc::clone(
            slot.as_ref()
                .unwrap_or_else(|| unreachable!("a successful launch installed its kernel")),
        );
        drop(slot);
        let _serial = kernel.serial.lock().await;
        let mut guard = kernel::CellGuard {
            kernel: &kernel,
            armed: true,
        };
        // A stopped tool future is dropped by either transport; the guard kills a blocking cell.
        let result = kernel.request(json!({"kind":"exec","code":code})).await;
        guard.armed = false;
        match result {
            Ok(mut said) => {
                if fresh {
                    // Owned notice is result state, never part of the fixed system/tool prefix.
                    said.text = format!(
                        "Fresh Python kernel (generation {}). Variables from earlier kernels are gone. No previous cell was replayed.\n{}",
                        kernel.generation, said.text
                    );
                }
                said
            }
            Err(error) => Say::text(error),
        }
    }
}

impl Engine {
    /// Continue with a different tool surface. An existing journal is always preserved as parent.
    pub fn continue_with_python(&self, id: &str, enabled: bool) -> Option<Meta> {
        let parent = self.inner.convs.lock().get(id).cloned()?;
        if parent.room.is_some() {
            return None;
        }
        if parent.python_only == enabled {
            return Some(parent);
        }
        // A visible conversation is already open. Never perform journal IO on the caller's UI thread.
        let count = self.inner.chats.lock().get(id)?.mem.count();
        let branch = if count == 0 && !self.inner.at_work(id) {
            None
        } else {
            // Owned branch metadata is independent; the journal and memory view reference the parent.
            Some(self.inner.convs.lock().create(
                parent.pick.clone(),
                Some(Parent {
                    id: id.to_string(),
                    at: count,
                }),
                parent.title.clone(),
                parent.folders.clone(),
            ))
        };
        let target = branch.as_ref().map_or(id, |m| m.id.as_str());
        let result = self.inner.convs.lock().update(target, |m| {
            m.python_only = enabled;
            m.prompt = if enabled {
                conversations::PYTHON
            } else {
                conversations::PROMPT
            };
            m.mode = Some(alpaa_core::Mode::Full);
            m.plan = None;
            // Python-only deliberately keeps Smart-Compact, including when continued from native mode.
            m.smart = crate::smart::Smart {
                on: Some(true),
                ..Default::default()
            };
            if branch.is_some() {
                // Cloned: the continuation keeps the chosen connector's profile independently.
                m.profile = parent.profile.clone();
                m.review = parent.review;
                m.subagents = parent.subagents;
                m.web = parent.web;
                m.unreleased = parent.unreleased;
                // Owned objective and its evidence travel with the user's continuation, not a new runner.
                m.goal = parent.goal.clone();
                if let Some(goal) = &mut m.goal {
                    goal.checking = false;
                }
            }
        });
        let result = if branch.is_some() && !parent.wakes.is_empty() {
            let mut convs = self.inner.convs.lock();
            convs.update(id, |m| m.wakes.clear());
            convs
                .update(target, |m| {
                    // Cloned: wake-ups follow the user's continuation, as with a normal branch.
                    m.wakes = parent.wakes.clone();
                    for wake in &mut m.wakes {
                        wake.waiting = false;
                    }
                })
                .or(result)
        } else {
            result
        };
        self.inner.emit_conversations();
        result
    }
}
