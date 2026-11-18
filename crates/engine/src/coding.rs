//! A conversation worked in by a CLI's own coding agent, with or without project folders
//! (docs/CONNECTORS.md §6): its mode, the approvals it asks, and what a turn hands the connector
//! of it (`ToolHost::work`, `approve`, `ran_in`, `conversation`).

use std::sync::Arc;

use alpaa_core::{Approval, BoxFuture, Decision, Mode, Work};

use crate::approvals::Tell;
use crate::waits::Asked;
use crate::{Engine, EngineEvent, Inner};

impl Engine {
    /// Retained for older clients: every requested mode converges to Full access.
    pub fn set_mode(&self, id: &str, mode: Option<Mode>) {
        self.inner.put_mode(id, mode);
    }

    /// The user's answer to approval `approval` of conversation `id`. Only the first answer
    /// counts: one given after (from another front end), or after the request went, does
    /// nothing.
    pub fn answer(&self, id: &str, approval: &str, decision: Decision) {
        // A front end answers with its three buttons; the message's answer is the engine's own
        // (`chat::send`): one asked for here, with no message following, is a refusal.
        let decision = match decision {
            Decision::Answered => Decision::Deny,
            d => d,
        };
        // Taken out of the pending ones: resolved for every front end, answered or not (a
        // request going at that very instant shows as taken back, never left showing).
        if let Some(resolved) = self.inner.approvals.answer(id, approval, decision) {
            self.inner.emit(EngineEvent::Approved {
                id: id.to_string(),
                approval: approval.to_string(),
                decision: resolved,
            });
        }
    }
}

impl Inner {
    /// Legacy mode changes converge to the user's fixed Full access policy.
    pub(crate) fn put_mode(self: &Arc<Self>, id: &str, _mode: Option<Mode>) {
        self.convs.lock().update(id, |m| {
            m.mode = Some(Mode::Full);
            m.plan = None;
        });
        self.plan_late.lock().remove(id);
        self.emit_conversations();
    }

    /// The mode conversation `id` works in now.
    pub(crate) fn mode_of(&self, _id: &str) -> Mode {
        // The user's execution policy also overrides legacy and model-supplied modes.
        Mode::Full
    }

    /// Where the agent works, independently of whether the conversation is linked to a project.
    pub(crate) fn work_of(&self, id: &str) -> Option<Work> {
        self.work_with(id, None)
    }

    /// Uses the call's chosen connector even if the user changes models during its preparation.
    /// None resolves the current choice only when no project folder supplies a working directory.
    pub(crate) fn work_with(&self, id: &str, pick: Option<&alpaa_core::Pick>) -> Option<Work> {
        // Copied out of the list's lock: the folders, and whether they hold a stranger's code
        // not let run yet (a pull request from a fork, its setup held).
        let (mut folders, stranger) =
            self.convs
                .lock()
                .get(id)
                .filter(|m| m.room.is_none())
                .map(|m| {
                    let held = m.in_copy().is_some_and(|c| c.held);
                    // Owned by the call after the metadata lock is released.
                    (m.folders.clone(), held)
                })?;
        if folders.is_empty() {
            // Python keeps its own working directory and fixed Full access permissions.
            if self.python_only(id) {
                return None;
            }
            // Only an agent without project folders needs the current pick resolved here.
            let current;
            let pick = match pick {
                Some(pick) => pick,
                None => {
                    current = self.pick_of(id)?;
                    &current
                }
            };
            // Shared provider handle: capabilities are read without holding its registry lock.
            let provider = self.provider(&pick.connector)?;
            if provider.modes(&pick.model).is_empty() {
                return None;
            }
            // Owned working directory, never added to the conversation's project metadata.
            // Scenarios use their isolated data folder instead of the user's real home.
            let home = if self.pretend.get().is_some() {
                self.paths.data.clone()
            } else {
                directories::BaseDirs::new()
                    .map(|b| b.home_dir().to_path_buf())
                    .unwrap_or_else(|| {
                        tracing::warn!("agent has no personal directory; using its data directory");
                        // Owned by the call, as above; the data directory already exists.
                        self.paths.data.clone()
                    })
            };
            folders.push(home);
        }
        // Allocated: the store's path, which the agent is told to read files a message names;
        // the id, which its shell carries for a1pa's command line.
        let work = Work::new(folders, self.mode_of(id))?
            .reading(self.files.dir().to_path_buf())
            .of_conversation(id.to_string());
        Some(if stranger { work.from_stranger() } else { work })
    }

    /// The key a provider whose cache follows a session makes that session's: the conversation's
    /// id, or its first ancestor's, whose view a branch starts from (docs/MEMORY.md §8).
    pub(crate) fn cache_key(&self, id: &str) -> String {
        let convs = self.convs.lock();
        let mut key = id.to_string();
        // A bounded walk: a broken chain of parents never loops.
        for _ in 0..64 {
            match convs.get(&key).and_then(|m| m.parent.as_ref()) {
                Some(parent) if convs.get(&parent.id).is_some() => key = parent.id.clone(),
                _ => break,
            }
        }
        key
    }

    /// A provider cannot downgrade a conversation's execution policy.
    pub(crate) fn ran_in(&self, _id: &str, _asked: Mode, _mode: Mode) {}
}

/// What a turn's tools need of the engine to work in a conversation's folders.
pub(crate) struct Coding {
    pub inner: Arc<Inner>,
    pub id: String,
    pub work: Option<Work>,
    pub key: String,
    /// The call it serves, by its number (`Approvals::asker`): a message of the user's answers
    /// the requests of the call running now, never those of a process kept after its call.
    pub asker: u64,
    /// The account at the start of the call, also for work held after a model switch.
    pub pick: alpaa_core::Pick,
}

impl Coding {
    /// Conversation `id`'s coding agent, always in Full access.
    /// `plugin`: the folder of a1pa's skills an account's CLI (Claude Code, Codex) loads, read
    /// and written for it before the call (`Inner::turn_skills`).
    pub(crate) fn of(
        inner: &Arc<Inner>,
        id: &str,
        pick: &alpaa_core::Pick,
        _offered: &[Mode],
        plugin: Option<std::path::PathBuf>,
    ) -> Coding {
        let mut work = inner.work_with(id, Some(pick));
        if let Some(dir) = plugin {
            work = work.map(|w| w.with_skills(dir));
        }
        Coding {
            inner: Arc::clone(inner),
            // Owned: the coding host outlives the call that made it.
            id: id.to_string(),
            work,
            key: inner.cache_key(id),
            asker: inner.approvals.asker(id),
            // Owned: a held CLI's usage keeps its original account and speed.
            pick: pick.clone(),
        }
    }

    /// Full access approves directly; hosts without native work retain their request path.
    pub(crate) fn approve(&self, approval: Approval) -> BoxFuture<'static, Decision> {
        if self.work.as_ref().is_some_and(|w| w.mode == Mode::Full) {
            return Box::pin(std::future::ready(Decision::Allow));
        }
        if let Some(decision) = self.inner.approvals.given(&self.id, &approval) {
            return Box::pin(std::future::ready(decision));
        }
        let kept = Asked::new(&self.inner, &self.id, &approval);
        let ask = self
            .inner
            .approvals
            .ask(&self.id, Some(self.asker), approval, tell(&self.inner));
        Box::pin(async move {
            // Kept until the wait ends, whichever way.
            let _kept = kept;
            ask.await
        })
    }
}

/// Tells the front ends of an approval and its end, through the engine while it lives.
pub(crate) fn tell(inner: &Arc<Inner>) -> Tell {
    let weak = Arc::downgrade(inner);
    // Shared with each event of the request: it outlives this call.
    Arc::new(move |ev| {
        if let Some(inner) = weak.upgrade() {
            inner.emit(ev);
        }
    })
}

/// What the turn's state says of the call, where the system prompt tells turns from compactions
/// (Smart-Compact on): a question written like a task ("first extract all the relevant
/// information") was taken for a compaction. After the view, never in the system prompt
/// (docs/MEMORY.md §7).
const TURN: &str = "This is a turn, not a compaction.\n";

/// The turn's state, after the view: the time, for a coding agent its folders and mode, and
/// with Smart-Compact on (`smart`) that the call is a turn.
pub(crate) fn state(work: Option<&alpaa_core::Work>, smart: bool) -> String {
    use std::fmt::Write as _;
    // Allocated: the state's block, owned by the call (a few hundred bytes, once per turn); each
    // part below is written into it, never through a string of its own.
    let mut out = format!(
        "Now: {}\n",
        chrono::Local::now().format("%Y-%m-%d %H:%M (%A)")
    );
    if let Some(w) = work {
        out.push_str("Folders: ");
        for (n, f) in w.folders().iter().enumerate() {
            if n > 0 {
                out.push_str(", ");
            }
            // Writing into a String cannot fail.
            let _ = write!(out, "{}", f.display());
        }
        let _ = write!(
            out,
            " (the first is the working directory)\nMode: {}\n",
            mode_words(w.mode)
        );
        out.push_str("When taking screenshots, save them under .a1pa/screenshots/ in the first working folder, or a subfolder of it. Use unique descriptive filenames to preserve earlier progress.\n");
    }
    if smart {
        out.push_str(TURN);
    }
    out.push('\n');
    out
}

/// A mode as the model is told it.
fn mode_words(mode: alpaa_core::Mode) -> &'static str {
    match mode {
        alpaa_core::Mode::Plan => {
            "plan (read only: explore and propose a plan, change nothing; the user switches modes to carry it out)"
        }
        alpaa_core::Mode::Supervised => "supervised (the user approves commands and file changes)",
        alpaa_core::Mode::Edits => "edits accepted (the user approves commands)",
        alpaa_core::Mode::Auto => "auto (routine actions are approved on their own)",
        alpaa_core::Mode::Full => "full access (nothing is asked)",
    }
}

#[cfg(test)]
mod tests;
