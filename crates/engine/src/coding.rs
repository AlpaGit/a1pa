//! A conversation worked in by a CLI's own coding agent, with or without project folders
//! (docs/CONNECTORS.md §6): its mode, the approvals it asks, and what a turn hands the connector
//! of it (`ToolHost::work`, `approve`, `ran_in`, `conversation`).

use std::path::PathBuf;
use std::sync::Arc;

use alpaa_core::{Approval, BoxFuture, Decision, Mode, Work};
use tokio_util::sync::CancellationToken;

use crate::approvals::Tell;
use crate::waits::Asked;
use crate::{Engine, EngineEvent, Inner};

/// Folders of a conversation prepared for an upcoming call: those that exist (including ones just
/// created), those that could neither be opened nor created (an unplugged drive, a file at that
/// path, no permission), and the pre-resolved fallback working directory when `ready` is empty.
#[derive(Default)]
pub(crate) struct PreparedFolders {
    pub ready: Vec<PathBuf>,
    pub unavailable: Vec<PathBuf>,
    pub fallback: Option<PathBuf>,
}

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

    /// Whether connector `id` accesses folders on this machine's filesystem: always true except
    /// for a remote OpenCode server running on another host.
    pub(crate) fn uses_local_folders(&self, connector: &str) -> bool {
        let cfg = self.config.read();
        let Some(c) = cfg.connector(connector) else {
            return true;
        };
        match c.agent.as_ref() {
            Some(a) if a.protocol == Some(crate::config::AgentProtocol::OpenCode) => {
                alpaa_connectors::opencode_is_local(&a.command)
            }
            _ => true,
        }
    }

    /// The fallback working directory path (pure, no filesystem I/O): the user's personal
    /// directory, or the engine's isolated data directory in scenarios and tests.
    pub(crate) fn default_work_dir_path(&self) -> PathBuf {
        // Owned working directory, never added to the conversation's project metadata.
        // Scenarios and tests use their isolated data folder instead of the user's real home.
        if self.pretend.get().is_some() || !self.paths.real_home() {
            // Cloned: the caller owns the fallback path past the borrow on `self`.
            return self.paths.data.clone();
        }
        self.paths.home().unwrap_or_else(|| {
            tracing::warn!("agent has no personal directory; using its data directory");
            // Owned by the call, as above; the data directory already exists.
            self.paths.data.clone()
        })
    }

    /// Asynchronously ensures the fallback working directory exists, falling back to `paths.data`
    /// if the personal directory cannot be opened or created. Returns `None` if `halt` cancels.
    async fn ensure_default_work_dir(&self, halt: Option<&CancellationToken>) -> Option<PathBuf> {
        let dir = self.default_work_dir_path();
        if self.pretend.get().is_some() || dir == self.paths.data {
            return Some(dir);
        }
        if ensure_dir("fallback", &dir, halt).await? {
            Some(dir)
        } else {
            tracing::warn!(
                "personal directory {} is unavailable; using data directory",
                dir.display()
            );
            // Cloned: owned fallback path, managed by a1pa.
            Some(self.paths.data.clone())
        }
    }

    /// Prepares conversation `id`'s folders before a call starts: waits for any startup worktree
    /// restoration first (`copy_ready`), creates missing folders when possible, and puts any that
    /// still cannot be opened or created in `unavailable` so the turn keeps going instead of
    /// blocking. Returns `None` if `halt` is cancelled during the check.
    pub(crate) async fn prepare_folders(
        &self,
        id: &str,
        halt: &CancellationToken,
    ) -> Option<PreparedFolders> {
        // A missing git working copy is restored by `copies_at_start` under its lock: never create
        // an empty non-git folder at `copy.path` before that restoration finishes.
        tokio::select! {
            () = self.copy_ready(id) => {}
            () = halt.cancelled() => return None,
        }
        let folders = self
            .convs
            .lock()
            .get(id)
            .filter(|m| m.room.is_none())
            // Cloned: the conversation's few linked paths outlive the conversations lock.
            .map(|m| m.folders.clone())
            .unwrap_or_default();
        if self.pretend.get().is_some() {
            return Some(PreparedFolders {
                ready: folders,
                unavailable: Vec::new(),
                fallback: None,
            });
        }
        if folders.is_empty() {
            let fallback = self.ensure_default_work_dir(Some(halt)).await?;
            return Some(PreparedFolders {
                ready: Vec::new(),
                unavailable: Vec::new(),
                fallback: Some(fallback),
            });
        }
        // Allocated: the conversation's few linked folders, partitioned by availability.
        let mut ready = Vec::with_capacity(folders.len());
        let mut unavailable = Vec::new();
        for folder in folders {
            if ensure_dir(id, &folder, Some(halt)).await? {
                ready.push(folder);
            } else {
                unavailable.push(folder);
            }
        }
        let fallback = if ready.is_empty() {
            Some(self.ensure_default_work_dir(Some(halt)).await?)
        } else {
            None
        };
        Some(PreparedFolders {
            ready,
            unavailable,
            fallback,
        })
    }

    /// Resolves a usable working directory for conversation `id` (Python kernel, commands): waits
    /// for startup worktree restoration (`copy_ready`), uses the first linked folder that exists
    /// or can be created, else falls back to the default working directory.
    pub(crate) async fn resolve_working_dir(&self, id: &str) -> Option<PathBuf> {
        self.copy_ready(id).await;
        let folders = self.folders_of(id);
        if self.pretend.get().is_some() {
            // Cloned: demo scenarios keep their data folder without touching the real filesystem.
            return folders
                .into_iter()
                .next()
                .or_else(|| Some(self.paths.data.clone()));
        }
        for folder in folders {
            if ensure_dir(id, &folder, None).await == Some(true) {
                return Some(folder);
            }
        }
        let fallback = self.ensure_default_work_dir(None).await?;
        if fallback != self.paths.data || ensure_dir(id, &fallback, None).await == Some(true) {
            Some(fallback)
        } else {
            None
        }
    }

    /// Where the agent works, independently of whether the conversation is linked to a project.
    pub(crate) fn work_of(&self, id: &str) -> Option<Work> {
        self.work_with(id, None)
    }

    /// Uses the call's chosen connector even if the user changes models during its preparation.
    /// None resolves the current choice only when no project folder supplies a working directory.
    pub(crate) fn work_with(&self, id: &str, pick: Option<&alpaa_core::Pick>) -> Option<Work> {
        self.work_with_prepared(id, pick, None)
    }

    /// Like `work_with`, using `prepared` folders when the turn already created or filtered them.
    pub(crate) fn work_with_prepared(
        &self,
        id: &str,
        pick: Option<&alpaa_core::Pick>,
        prepared: Option<&PreparedFolders>,
    ) -> Option<Work> {
        // Copied out of the list's lock: only what depends on the conversation's metadata (never
        // cloning `prepared.ready` while holding `self.convs`).
        let (linked_empty, raw_folders, stranger) = self
            .convs
            .lock()
            .get(id)
            .filter(|m| m.room.is_none())
            .map(|m| {
                let held = m.in_copy().is_some_and(|c| c.held);
                // Cloned only when `prepared` was not already provided by the turn.
                let raw = match prepared {
                    Some(_) => Vec::new(),
                    None => m.folders.clone(),
                };
                (m.folders.is_empty(), raw, held)
            })?;
        // Cloned: `Work` owns its folder list; `prepared` stays borrowed by the caller for
        // `unavailable` reporting.
        let mut folders = match prepared {
            Some(p) => p.ready.clone(),
            None => raw_folders,
        };
        if folders.is_empty() {
            let fallback = || {
                prepared
                    .and_then(|p| p.fallback.as_ref())
                    // Cloned: `Work` owns its fallback path.
                    .cloned()
                    .unwrap_or_else(|| self.default_work_dir_path())
            };
            // Python keeps its own working directory when no project folder is linked; when
            // linked folders were all unavailable, it falls back so the agent still has a cwd.
            if self.python_only(id) {
                if linked_empty {
                    return None;
                }
                folders.push(fallback());
            } else {
                // Only an agent without usable project folders needs the current pick resolved here.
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
                folders.push(fallback());
            }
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
        prepared: Option<&PreparedFolders>,
    ) -> Coding {
        let mut work = inner.work_with_prepared(id, Some(pick), prepared);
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

/// The turn's state, after the view: the time, for a coding agent its folders and mode, any
/// linked folders that could not be opened or created, and with Smart-Compact on (`smart`) that
/// the call is a turn.
pub(crate) fn state(work: Option<&alpaa_core::Work>, smart: bool) -> String {
    state_with(work, &[], smart)
}

/// Like `state`, noting any linked folders that could neither be opened nor created.
pub(crate) fn state_with(
    work: Option<&alpaa_core::Work>,
    unavailable: &[PathBuf],
    smart: bool,
) -> String {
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
        if !unavailable.is_empty() {
            out.push_str("Unavailable folders (not found and could not be created): ");
            for (n, f) in unavailable.iter().enumerate() {
                if n > 0 {
                    out.push_str(", ");
                }
                let _ = write!(out, "{}", f.display());
            }
            out.push('\n');
        }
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

/// Checks whether `folder` is a directory, creating it only when `metadata` reports `NotFound`
/// (avoiding a second timeout on offline network shares and avoiding `create_dir_all` on an
/// existing regular file). Returns `None` if `halt` is cancelled while checking.
pub(crate) async fn ensure_dir(
    scope: &str,
    folder: &std::path::Path,
    halt: Option<&CancellationToken>,
) -> Option<bool> {
    let meta = match halt {
        Some(stop) => tokio::select! {
            meta = tokio::fs::metadata(folder) => meta,
            () = stop.cancelled() => return None,
        },
        None => tokio::fs::metadata(folder).await,
    };
    match meta {
        Ok(m) if m.is_dir() => Some(true),
        Ok(_) => {
            tracing::warn!(
                "{scope}: folder {} is not a directory; continuing without it",
                folder.display()
            );
            Some(false)
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            let created = match halt {
                Some(stop) => tokio::select! {
                    res = tokio::fs::create_dir_all(folder) => res,
                    () = stop.cancelled() => return None,
                },
                None => tokio::fs::create_dir_all(folder).await,
            };
            match created {
                Ok(()) => {
                    tracing::info!("{scope}: created missing folder {}", folder.display());
                    Some(true)
                }
                Err(e) => {
                    tracing::warn!(
                        "{scope}: could not create folder {} ({e}); continuing without it",
                        folder.display()
                    );
                    Some(false)
                }
            }
        }
        Err(e) => {
            tracing::warn!(
                "{scope}: could not access folder {} ({e}); continuing without it",
                folder.display()
            );
            Some(false)
        }
    }
}

#[cfg(test)]
mod tests;
