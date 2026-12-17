//! A branch's journal (docs/MEMORY.md §8, docs/STORAGE.md §3.7): its own pages after the cut,
//! its past read in its parent's journal, never copied. Forked on its first opening, opened with
//! its parent's every time after. A branch made before branches read their parent's keeps the
//! copy it holds (`Journal::Own`).
//!
//! A parent deleted for good while a branch still reads it keeps its journal in its folder, with
//! `past.json` in place of its meta (`purge::erase`): no list shows it, and it is opened here as
//! a journal only, until no branch reads it any more.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::Ordering;

use alpaa_memory::Memory;
use serde::{Deserialize, Serialize};

use super::open::{OpenGate, OpenPermit, OpenPriority};
use crate::Inner;
use crate::conversations::{Parent, now_ms};

/// The file of a parent deleted for good whose journal a branch still reads: what it keeps of
/// its meta.
pub(crate) const PAST: &str = "past.json";

/// What a kept journal says of itself: its own parent, for a branch of a branch.
#[derive(Debug, Default, Deserialize, Serialize)]
pub(crate) struct Past {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent: Option<Parent>,
}

/// What a branch's folder holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Journal {
    /// Nothing yet (or an unfinished copy of an older version, set aside): forked now.
    Fork,
    /// Its own pages, its past read in its parent's.
    OnParent,
    /// A journal of its own: a conversation, or a branch that holds a copy of its past.
    Own,
}

/// In a branch's folder while an older version copied its past: an unfinished copy.
const FORKING: &str = "forking";

impl Journal {
    /// The folder `dir` of a branch, read (blocking).
    pub(crate) fn of(dir: &Path) -> std::io::Result<Journal> {
        if dir.join(FORKING).exists() {
            return Ok(Journal::Fork);
        }
        if alpaa_memory::base_of(dir)?.is_some() {
            return Ok(Journal::OnParent);
        }
        Ok(match dir.join("main").exists() {
            true => Journal::Own,
            false => Journal::Fork,
        })
    }
}

impl Inner {
    /// What the branch folder `dir` holds, read off the runtime.
    pub(super) async fn journal_of(
        &self,
        dir: PathBuf,
        permit: OpenPermit,
    ) -> (Result<Journal, String>, OpenPermit) {
        match tokio::task::spawn_blocking(move || (Journal::of(&dir), permit)).await {
            Ok((found, permit)) => (found.map_err(|e| e.to_string()), permit),
            Err(e) => (Err(e.to_string()), None),
        }
    }

    /// A branch's memory made now: its parent's, forked before `at`.
    pub(super) async fn fork(
        self: &Arc<Self>,
        p: &Parent,
        dir: &Path,
        priority: OpenPriority,
        gate: &OpenGate,
        permit: OpenPermit,
    ) -> (Result<Memory, String>, OpenPermit) {
        // Our permit goes before the parent opens: concurrent forks never exhaust the semaphore
        // waiting on their parents.
        drop(permit);
        let Some(pmem) = self.past_memory(&p.id, raised(gate, priority)).await else {
            return (
                Err(format!("its parent {} could not be opened", p.id)),
                None,
            );
        };
        // The parent's pages up to the cut on disk for good first: a machine that stops never
        // leaves the branch a cut past what its parent kept (new pages would take their numbers).
        pmem.flushed().await;
        let permit = self.acquire_open_permit(raised(gate, priority)).await;
        // Owned by the blocking fork: its destination; shared, the engine for its saver.
        let (at, d, inner) = (p.at, dir.to_path_buf(), Arc::clone(self));
        let forked = tokio::task::spawn_blocking(move || {
            // Its meta on disk before its cut: a journal that reads a parent's is never left
            // without the meta that names that parent.
            inner.saver.flush();
            // What an older version's unfinished copy wrote goes aside first.
            if d.join("main").exists() || d.join(FORKING).exists() {
                set_aside(&d);
            }
            (pmem.fork(at, &d).map_err(|e| e.to_string()), permit)
        })
        .await;
        match forked {
            Ok((Ok(m), permit)) => (Ok(m), permit),
            Ok((Err(e), permit)) => (
                Err(format!("forking it from {} failed ({e})", p.id)),
                permit,
            ),
            Err(e) => (Err(e.to_string()), None),
        }
    }

    /// A branch's memory forked before: its own pages, its past in its parent's journal.
    pub(super) async fn open_on_parent(
        self: &Arc<Self>,
        p: &Parent,
        dir: &Path,
        priority: OpenPriority,
        gate: &OpenGate,
        permit: OpenPermit,
    ) -> (Result<Memory, String>, OpenPermit) {
        drop(permit);
        let Some(pmem) = self.past_memory(&p.id, raised(gate, priority)).await else {
            return (
                Err(format!("its parent {} could not be opened", p.id)),
                None,
            );
        };
        let permit = self.acquire_open_permit(raised(gate, priority)).await;
        self.open_memory(dir, Some(pmem), priority, gate, permit)
            .await
    }

    /// The journal of conversation `id`, as a branch reads its past in it: the conversation's
    /// own if it is open; else its journal alone, opened here and kept in `pasts` (no turn, no
    /// queue, nothing of the conversation wakes: opening it later adopts that journal,
    /// `chat_with`); for one deleted for good, its kept journal (`PAST`). A conversation whose
    /// own journal is not made yet (a branch never opened) opens as any, which forks it.
    pub(crate) async fn past_memory(
        self: &Arc<Self>,
        id: &str,
        priority: OpenPriority,
    ) -> Option<Memory> {
        if let Some(m) = self.journal_open(id) {
            return Some(m);
        }
        let dir = self.paths.conversations().join(id);
        // Its parent as its meta says, or as a kept journal says (`PAST`).
        let living = {
            let convs = self.convs.lock();
            // Copied: a short id and a number, out of the list's lock.
            convs
                .get(id)
                .map(|m| m.parent.clone().or_else(|| m.forked.clone()))
        };
        // Cloned: the path read off the runtime.
        let at = dir.clone();
        let read =
            tokio::task::spawn_blocking(move || -> std::io::Result<(Journal, Option<Parent>)> {
                let journal = Journal::of(&at)?;
                match living {
                    Some(parent) => Ok((journal, parent)),
                    None => {
                        let past = serde_json::from_slice::<Past>(&std::fs::read(at.join(PAST))?)
                            .map_err(std::io::Error::other)?;
                        Ok((journal, past.parent))
                    }
                }
            })
            .await;
        let (journal, parent) = match read {
            Ok(Ok(found)) => found,
            Ok(Err(e)) => {
                tracing::error!("reading the journal of {id} as a branch's past: {e}");
                return None;
            }
            Err(_) => return None,
        };
        let parent = parent.filter(|p| p.id != id);
        if journal == Journal::Fork {
            let chat = Box::pin(self.chat_with(id, priority)).await?;
            // Shared: the journal, read by the branch for its life.
            return Some(chat.mem.clone());
        }
        let base = match (journal, parent) {
            (Journal::OnParent, Some(p)) => {
                Some(Box::pin(self.past_memory(&p.id, priority)).await?)
            }
            (Journal::OnParent, None) => {
                tracing::error!("the journal of {id} names no parent to read its past in");
                return None;
            }
            _ => None,
        };
        // One opening at a time, as a conversation's (`chat_with`).
        let gate = Arc::clone(self.opening.lock().entry(id.to_string()).or_default());
        let _turn = gate.lock().await;
        if let Some(m) = self.journal_open(id) {
            return Some(m);
        }
        if self.leaving() {
            return None;
        }
        let permit = self.acquire_open_permit(priority).await;
        let (opened, _) = self.open_memory(&dir, base, priority, &gate, permit).await;
        match opened {
            Ok(m) => {
                // Owned: the registry keeps the journal open while branches read it.
                self.pasts.lock().insert(id.to_string(), m.clone());
                crate::rest::rest_journal(self, id, &m);
                Some(m)
            }
            Err(e) => {
                tracing::error!("opening the journal of {id} as a branch's past: {e}");
                None
            }
        }
    }

    /// Conversation `id`'s journal if this engine holds it open: its chat's, or one opened alone.
    fn journal_open(&self, id: &str) -> Option<Memory> {
        if let Some(chat) = self.chats.lock().get(id) {
            // Shared: the journal, read by the branch for its life.
            return Some(chat.mem.clone());
        }
        // Shared, as above.
        self.pasts.lock().get(id).cloned()
    }
}

/// `priority`, raised while an interactive opening waits on `gate`.
fn raised(gate: &OpenGate, priority: OpenPriority) -> OpenPriority {
    match gate.urgent.load(Ordering::Acquire) {
        true => OpenPriority::Urgent,
        false => priority,
    }
}

/// Moves what an unfinished copy of an older version wrote into a folder of its own, beside the
/// conversation's meta: kept, and out of the way of the fork.
fn set_aside(dir: &Path) {
    let aside = dir.join(format!("unfinished-{}", now_ms()));
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    if let Err(e) = std::fs::create_dir_all(&aside) {
        tracing::error!("setting aside an unfinished fork in {}: {e}", dir.display());
        return;
    }
    for e in entries.flatten() {
        let name = e.file_name();
        if name == "meta.json" || name.to_string_lossy().starts_with("unfinished-") {
            continue;
        }
        if let Err(err) = std::fs::rename(e.path(), aside.join(&name)) {
            tracing::error!("setting aside {}: {err}", e.path().display());
        }
    }
}
