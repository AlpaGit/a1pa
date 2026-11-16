//! A CLI's own subagents (Claude Code's `Agent` tool), followed in their conversation
//! (docs/CONNECTORS.md §6.21, docs/STORAGE.md §8). Each one's thread is held while it runs and
//! told to the interfaces as it grows (`EngineEvent::CliAgent`, `CliAgentEntry`); once it ends, it
//! is written whole beside the conversation (`<conversation>/agents/<call>.zst`,
//! `alpaa_memory::store::agents`) and let go. One given more to do afterwards is read back and
//! held again, its file written anew when it ends. Never in the conversation's journal, never
//! read by a model: the journal keeps the call that started it and its result, as any tool call.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use alpaa_core::{Kind, Subagent};
use alpaa_memory::store::agents::{self, Ending, Head};
use alpaa_memory::text::clip_output;
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};

use crate::conversations::now_ms;
use crate::{EngineEvent, Inner};

/// One subagent, as the track shows it.
// Clone: told to every interface, a few short strings.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CliAgent {
    /// The tool call that started it: its id in its conversation.
    pub call: String,
    /// What it was asked to do, in a few words.
    pub what: String,
    /// Its kind as the CLI names it (`general-purpose`, `Explore`…).
    pub kind: String,
    /// When it started, and when it ended (None: it runs), in ms since the epoch.
    pub started: i64,
    pub ended: Option<i64>,
    /// It ended without failing.
    pub ok: bool,
    /// It runs in the background, the turn not waiting on it (never kept on disk: an ended one
    /// runs nowhere).
    #[serde(default)]
    pub background: bool,
    /// Its CLI's name, as the interfaces say it (`Claude Code`, `Codex`).
    pub cli: String,
    /// Observed requests by model; empty when the CLI did not expose usage.
    #[serde(default)]
    pub traffic: Vec<alpaa_core::ModelTraffic>,
}

/// One entry of a subagent's thread: the task it was given (`User`), a reply (`Agent`), a tool
/// call (`Tool`), a tool result (`Echo`).
// Clone: told to the interfaces as it comes, and kept in the thread held.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThreadEntry {
    pub kind: Kind,
    pub date: i64,
    pub text: String,
}

/// A subagent and its whole thread, read only.
// Clone: a front end gets its own copy of a thread still held (`Engine::cli_agent`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Thread {
    pub agent: CliAgent,
    pub entries: Vec<ThreadEntry>,
}

/// A subagent held: running, its thread growing; or ended, shared with the task that writes it,
/// and readable until it is written.
enum Held {
    Running(Thread),
    Ending(Arc<Thread>),
}

impl Held {
    fn thread(&self) -> &Thread {
        match self {
            Held::Running(t) => t,
            Held::Ending(t) => t,
        }
    }
}

/// The subagents held, by conversation.
#[derive(Default)]
pub(crate) struct Running {
    held: Mutex<HashMap<String, Vec<Held>>>,
    /// Late corrections wait in stream order while a finished thread is read once from disk.
    late: Mutex<HashMap<String, HashMap<String, Vec<traffic::Patch>>>>,
    /// One write at a time: a write that is no longer the latest state of its thread (it was given
    /// more to do since) is left out, so an older file never lands after a newer one.
    writing: Mutex<()>,
}

impl Running {
    /// Native work admitted before a limit was changed keeps its places until it finishes.
    pub(crate) fn count(&self, id: &str) -> usize {
        self.held.lock().get(id).map_or(0, |list| {
            list.iter()
                .filter(|h| matches!(h, Held::Running(_)))
                .count()
        })
    }

    /// The actionable ids in a refusal, borrowed from the held threads, without copying them.
    pub(crate) fn describe(&self, id: &str, out: &mut String) {
        use std::fmt::Write;
        if let Some(list) = self.held.lock().get(id) {
            for h in list {
                if let Held::Running(t) = h {
                    let a = &t.agent;
                    let _ = write!(
                        out,
                        "\n- {id}/{}: {} ({} native subagent)",
                        a.call, a.what, a.cli
                    );
                }
            }
        }
    }
}

/// Where a conversation keeps its subagents' threads.
fn folder(inner: &Inner, id: &str) -> PathBuf {
    inner.convs.lock().dir(id).join("agents")
}

/// A call's file: its id names a file of the folder, never a path elsewhere.
fn file_of(dir: &Path, call: &str) -> Option<PathBuf> {
    let safe = !call.is_empty()
        && call
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-');
    // Allocated: the file's name, once per read or write.
    safe.then(|| dir.join(format!("{call}.zst")))
}

/// The running thread of subagent `call` among `list`.
fn running<'a>(list: Option<&'a mut Vec<Held>>, call: &str) -> Option<&'a mut Thread> {
    list?.iter_mut().find_map(|h| match h {
        Held::Running(t) if t.agent.call == call => Some(t),
        _ => None,
    })
}

impl Inner {
    /// Conversation `id`'s CLI told what one of its subagents did (`ToolHost::subagent`).
    pub(crate) fn cli_agent_told(self: &Arc<Self>, id: &str, told: Subagent) {
        let now = now_ms();
        match told {
            Subagent::Started {
                call,
                what,
                kind,
                task,
                parent,
                background,
                cli,
            } => {
                self.started_by_the_call(id, &call, parent);
                let agent = CliAgent {
                    call,
                    // Allocated: its request as plain words, once per subagent.
                    what: crate::words::plain(&what),
                    kind,
                    started: now,
                    ended: None,
                    ok: false,
                    background,
                    // Owned: the row says it, a short name.
                    cli: cli.to_string(),
                    traffic: Vec::new(),
                };
                let thread = Thread {
                    // Copied: the event below tells the row the thread keeps.
                    agent: agent.clone(),
                    // Allocated: the thread, held while the subagent runs; its task first, when its
                    // CLI says one (Codex does not).
                    entries: match task.trim().is_empty() {
                        true => Vec::new(),
                        false => vec![ThreadEntry {
                            kind: Kind::User,
                            date: now,
                            text: task,
                        }],
                    },
                };
                // Owned: the map keeps its key.
                self.cli_agents
                    .held
                    .lock()
                    .entry(id.to_string())
                    .or_default()
                    .push(Held::Running(thread));
                self.tell_cli_agent(id, agent);
            }
            Subagent::Background { call } => {
                let agent = {
                    let mut held = self.cli_agents.held.lock();
                    running(held.get_mut(id), &call).map(|t| {
                        t.agent.background = true;
                        // Copied: the row told, which the thread keeps.
                        t.agent.clone()
                    })
                };
                if let Some(agent) = agent {
                    self.tell_cli_agent(id, agent);
                }
            }
            Subagent::Entry { call, kind, text } => {
                // A tool's call and its output, cut as a turn's output is (its head and its
                // tail): only shown, never read by a model, and what bounds a thread held while it
                // runs (a call that writes a whole file carries it). Its words stay whole.
                let text = match kind {
                    Kind::Echo | Kind::Tool => clip_output(&text),
                    _ => text,
                };
                self.cli_agent_entry(id, call, kind, text, now);
            }
            Subagent::Ended { call, ok } => self.cli_agent_ended(id, &call, ok, now),
            Subagent::Usage {
                call,
                model,
                usage,
                request,
                completed,
                ..
            } => {
                self.cli_agent_usage(id, call, model, usage, request, completed);
            }
            Subagent::Resumed {
                call,
                task,
                background,
            } => self.cli_agent_resumed(id, call, task, background, now),
        }
    }

    /// Subagent `call`, started by the running call (not a held process's, after its call): one
    /// that ends unfinished may be named to the next call (`cut_block`).
    fn started_by_the_call(&self, id: &str, call: &str, parent: Option<String>) {
        // Shared: out of the list's lock before its state's is taken.
        if let Some(chat) = self.chats.lock().get(id).map(Arc::clone) {
            let mut st = chat.st.lock();
            if st.inbox.is_some() {
                // Copied: the call, a short id per subagent of a call.
                st.agents_now.push((call.to_string(), parent));
            }
        }
    }

    fn tell_cli_agent(&self, id: &str, agent: CliAgent) {
        self.emit(EngineEvent::CliAgent {
            // Owned: the event travels to every front end.
            id: id.to_string(),
            agent,
        });
    }

    /// An entry of subagent `call`'s thread, held and told with its place in the thread (a front
    /// end that read the thread meanwhile takes only what follows).
    fn cli_agent_entry(&self, id: &str, call: String, kind: Kind, text: String, now: i64) {
        let entry = ThreadEntry {
            kind,
            date: now,
            text,
        };
        let n = {
            let mut held = self.cli_agents.held.lock();
            running(held.get_mut(id), &call).map(|t| {
                // Copied: the event below tells the entry the thread keeps.
                t.entries.push(entry.clone());
                t.entries.len() - 1
            })
        };
        if let Some(n) = n {
            self.emit(EngineEvent::CliAgentEntry {
                // Owned: the event travels to every front end.
                id: id.to_string(),
                call,
                n,
                entry,
            });
        }
    }

    /// Subagent `call` ended: it stays held, ended, until its file is written, so a front end that
    /// reads it again on the row told finds it either way.
    fn cli_agent_ended(self: &Arc<Self>, id: &str, call: &str, ok: bool, now: i64) {
        let thread = {
            let mut held = self.cli_agents.held.lock();
            let list = held.get_mut(id);
            let k = list.as_ref().and_then(|l| {
                l.iter()
                    .position(|h| matches!(h, Held::Running(t) if t.agent.call == call))
            });
            match (list, k) {
                (Some(list), Some(k)) => match list.remove(k) {
                    Held::Running(mut t) => {
                        t.agent.ended = Some(now);
                        t.agent.ok = ok;
                        t.agent.background = false;
                        // Shared: the thread held for readers and the task that writes it.
                        let shared = Arc::new(t);
                        list.push(Held::Ending(Arc::clone(&shared)));
                        Some(shared)
                    }
                    other => {
                        list.push(other);
                        None
                    }
                },
                _ => None,
            }
        };
        let Some(thread) = thread else {
            return;
        };
        if !ok {
            self.cut_by_the_call(id, call, &thread.agent);
        }
        // Copied: the row told, the thread being written below.
        self.tell_cli_agent(id, thread.agent.clone());
        self.keep_cli_agent(id, thread);
    }

    /// Subagent `call`, not finished and started by the running call: a usage limit that ends the
    /// call names it to the next one.
    fn cut_by_the_call(&self, id: &str, call: &str, agent: &CliAgent) {
        // Shared: out of the list's lock before its state's is taken.
        let Some(chat) = self.chats.lock().get(id).map(Arc::clone) else {
            return;
        };
        let mut st = chat.st.lock();
        let started = st.agents_now.iter().find(|(c, _)| c == call);
        if let Some((_, parent)) = started {
            // Copied: its ids, kind and words, a few short strings per subagent that failed, held
            // until the call ends.
            let unfinished = Unfinished {
                call: call.to_string(),
                parent: parent.clone(),
                kind: agent.kind.clone(),
                what: agent.what.clone(),
            };
            st.agents_failed.push(unfinished);
        }
    }

    /// Subagent `call` ended, then was given more to do (`task`): its thread, held still or read
    /// back from its file, runs again, in the background as its CLI says.
    fn cli_agent_resumed(
        self: &Arc<Self>,
        id: &str,
        call: String,
        task: String,
        background: bool,
        now: i64,
    ) {
        // A late usage correction can be reading the ended thread. Serialize the handoff with
        // its write, so resuming cannot restore an older file while that correction replaces it.
        let _one = self.cli_agents.writing.lock();
        let ending = {
            let mut held = self.cli_agents.held.lock();
            let list = held.get_mut(id);
            let k = list
                .as_ref()
                .and_then(|l| l.iter().position(|h| h.thread().agent.call == call));
            match (list, k) {
                (Some(list), Some(k)) => match list.remove(k) {
                    running @ Held::Running(_) => {
                        list.push(running);
                        return;
                    }
                    // A thread given more to do while its file was being written, rare: the write
                    // is left out (`writing`). Copied only if that write still holds it.
                    Held::Ending(t) => Some(Arc::try_unwrap(t).unwrap_or_else(|t| (*t).clone())),
                },
                _ => None,
            }
        };
        // Read back on this thread, before what follows of it: a file of a few kilobytes.
        let kept = || reads::read(&file_of(&folder(self, id), &call)?);
        let Some(mut thread) = ending.or_else(kept) else {
            tracing::debug!("a resumed subagent's thread was not found: it goes on unseen");
            return;
        };
        self.started_by_the_call(id, &call, None);
        thread.agent.ended = None;
        thread.agent.ok = false;
        thread.agent.background = background;
        // Copied: the row told, which the thread keeps.
        let agent = thread.agent.clone();
        {
            let mut held = self.cli_agents.held.lock();
            // Owned: the map keeps its key.
            held.entry(id.to_string())
                .or_default()
                .push(Held::Running(thread));
        }
        self.tell_cli_agent(id, agent);
        if !task.trim().is_empty() {
            self.cli_agent_entry(id, call, Kind::User, task, now);
        }
    }

    /// The engine lets the folder go: every thread still held is written now, on this thread,
    /// one still running as failed (its process goes with the engine), so none is lost.
    pub(crate) fn cli_agents_leave(&self) {
        let now = now_ms();
        let held = std::mem::take(&mut *self.cli_agents.held.lock());
        let _one = self.cli_agents.writing.lock();
        for (id, threads) in held {
            let dir = folder(self, &id);
            for h in threads {
                let thread = h.thread();
                keep(&dir, thread, thread.agent.ended.unwrap_or(now));
            }
        }
    }
}

/// A subagent of the running call that ended without finishing: its call, the subagent that
/// started it (None: the turn), its kind and what it was asked.
pub(crate) struct Unfinished {
    call: String,
    parent: Option<String>,
    kind: String,
    what: String,
}

/// Of `failed`, each kind and words but those a subagent also in `failed` started: its work holds
/// theirs, named once.
pub(crate) fn outermost(failed: &[Unfinished]) -> Vec<(String, String)> {
    let started_by_one = |u: &Unfinished| {
        u.parent
            .as_ref()
            .is_some_and(|p| failed.iter().any(|f| f.call == *p))
    };
    // Allocated: the subagents named, a few, once per call cut by a limit.
    failed
        .iter()
        .filter(|u| !started_by_one(u))
        // Copied: the names outlive the list they come from, a few short strings.
        .map(|u| (u.kind.clone(), u.what.clone()))
        .collect()
}

/// The subagents a usage limit cut (`ChatState::agents_cut`), named to the next call with the
/// turn's state (docs/CONNECTORS.md §6.21), as what they had not done: a fact for the agent to
/// weigh against the conversation, which holds what the turn did besides; never why it was cut
/// (AGENTS.md §3: nothing of its usage). None: none was cut.
pub(crate) fn cut_block(cut: &[(String, String)]) -> Option<String> {
    use std::fmt::Write as _;
    if cut.is_empty() {
        return None;
    }
    // Allocated: the block, owned by the call (a line a subagent, while some were cut).
    let mut out = String::from("The last turn was cut off before these subagents finished:\n");
    for (kind, what) in cut {
        let what = match what.lines().next() {
            Some(w) if !w.trim().is_empty() => w.trim(),
            _ => "a subagent",
        };
        // Writing into a String cannot fail.
        let _ = match kind.is_empty() {
            true => writeln!(out, "- {what}"),
            false => writeln!(out, "- {kind}: {what}"),
        };
    }
    out.push_str(
        "Their work is still to do. The rest of that turn's work is in the conversation.\n\n",
    );
    Some(out)
}

/// A subagent's thread written beside its conversation, whole (written aside, then renamed);
/// `ended`: when it ended.
fn keep(dir: &Path, thread: &Thread, ended: i64) {
    let Some(file) = file_of(dir, &thread.agent.call) else {
        tracing::warn!("a subagent's thread was not kept: its call's id names no file");
        return;
    };
    let head = Head {
        started: thread.agent.started,
        ended,
        ending: match thread.agent.ok {
            true => Ending::Done,
            false => Ending::Failed,
        },
        // Copied: the format's head owns its words, three short strings once per subagent.
        what: thread.agent.what.clone(),
        kind: thread.agent.kind.clone(),
        cli: thread.agent.cli.clone(),
        // Copied: persisted once when the thread ends, with its original model names.
        traffic: thread.agent.traffic.clone(),
    };
    let entries = thread
        .entries
        .iter()
        .map(|e| (e.kind, e.date, e.text.as_str()));
    let written = std::fs::create_dir_all(dir)
        .and_then(|()| agents::encode(&head, entries))
        .and_then(|bytes| crate::saver::write_atomic(&file, &bytes));
    if let Err(e) = written {
        tracing::warn!("a subagent's thread was not kept: {e}");
    }
}

mod reads;
mod traffic;

#[cfg(test)]
mod tests;
