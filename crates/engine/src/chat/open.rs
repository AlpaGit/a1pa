//! A conversation's memory, opened on first use, once (docs/MEMORY.md §2.4: one owner).
//!
//! Openings of one conversation take turns: the first opens it, the others wait and find it
//! open. A branch whose memory does not exist yet is forked from its parent right there
//! (docs/MEMORY.md §8), whoever asks first: the fork of a new branch, a message sent to it, the
//! app showing it. A fork that fails sets its unfinished files aside, so the next opening forks
//! again from scratch.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use alpaa_memory::Memory;
use alpaa_memory::store::StoreError;

use super::Chat;
use crate::compactor::Compactor;
use crate::conversations::{Parent, now_ms};
use crate::rest::rest;
use crate::{EngineEvent, Failure, FailureKind, Inner};

impl Inner {
    /// The conversation's chat, its memory opened (or forked) on first use.
    pub(crate) async fn chat(self: &Arc<Self>, id: &str) -> Option<Arc<Chat>> {
        if let Some(c) = self.chats.lock().get(id) {
            return Some(c.clone());
        }
        let gate = self
            .opening
            .lock()
            .entry(id.to_string())
            .or_default()
            .clone();
        let _turn = gate.lock().await;
        if let Some(c) = self.chats.lock().get(id) {
            return Some(c.clone());
        }
        // Letting the folder go: the next engine opens it (`leave`).
        if self.leaving() {
            return None;
        }
        let parent = self.convs.lock().get(id)?.parent.clone();
        let parent = parent.filter(|p| p.id != id);
        let dir = self.paths.conversations().join(id);
        // A fork the app did not finish (a crash, a full disk) left its marker: what it wrote is
        // set aside and the branch is forked again from its parent.
        let unforked = parent.is_some()
            && (!exists(dir.join("main")).await || exists(dir.join(FORKING)).await);
        let opened = match parent {
            Some(p) if unforked => self.fork(&p, id, &dir).await,
            _ => self.open_memory(id, &dir).await,
        };
        let mem = match opened {
            Ok(m) => m,
            Err(e) => {
                // Held by another a1pa process: expected, said calmly by the app, tried again.
                let elsewhere = e == StoreError::Locked.to_string();
                self.shared.set_elsewhere(id, elsewhere);
                if elsewhere {
                    tracing::debug!("conversation {id}: open in another process");
                } else {
                    tracing::error!("opening conversation {id}: {e}");
                }
                self.emit(EngineEvent::Failure {
                    id: id.to_string(),
                    failure: Failure {
                        kind: if elsewhere {
                            FailureKind::Disk
                        } else {
                            FailureKind::Unreadable
                        },
                        text: e.to_string(),
                        connector: None,
                        folder: None,
                    },
                });
                return None;
            }
        };
        self.shared.set_elsewhere(id, false);
        // Its meta as the previous owner left it (another process may have held it), merged
        // with this process's copy before anything reads its queue or writes it.
        self.reread_meta(id).await;
        let chat = Chat::new(id, mem);
        {
            // Checked as it is inserted: `leave` sets `leaving` before it takes the chats, so a
            // chat is either taken with them or never inserted.
            let mut chats = self.chats.lock();
            if self.leaving() {
                drop(chats);
                chat.mem.close().await;
                return None;
            }
            chats.insert(id.to_string(), chat.clone());
        }
        // A change of Smart-Compact while it was closed (the setting) is kept where it falls.
        self.smart_check(id);
        // Messages an earlier engine left waiting for their answer are asked first, before the
        // messages it was logging and its queue (`waits`); what its log does not hold (cut since)
        // is not. Taken under the chat's lock: `leave` keeps them again from there, never between
        // the two. Before the messages it was logging go to their lane (it runs on its own): none
        // of them asks before these, and a Stop finds these in place.
        // A call it cut goes on instead, told so: its note then holds those messages in the view
        // before it; or the approvals it waited on are asked again, or it stays cut (`resume`).
        let count = chat.mem.count();
        let (waited, cut, asked) = {
            let mut st = chat.st.lock();
            let left = self.waits.take(id, &self.saver, || self.leaving());
            let waited: Vec<_> = if left.cut {
                Vec::new()
            } else {
                left.wait
                    .into_iter()
                    .filter(|&(a, b)| a < b && b <= count)
                    .collect()
            };
            st.wait.splice(0..0, waited.iter().copied());
            (!waited.is_empty(), left.cut, left.asked)
        };
        if cut {
            crate::resume::after_cut(self, &chat, asked);
        } else if waited {
            super::kick(self, &chat);
        }
        // Messages an earlier run was logging when it stopped: those its journal does not hold
        // go again (behind any this run sent before it opened), the others are done
        // (`Meta::sending`).
        for text in self.unsent(id, &chat.mem) {
            self.lane(id, text, Vec::new());
        }
        // Reports and messages of other conversations an earlier run had not logged go now; those
        // its journal holds are done (`Meta::mail`).
        crate::subchats::mail::recover(self, &chat);
        // Commands an earlier run had at work for clients' calls ended with it (`Meta::ran`).
        self.commands_left(id);
        // What earlier sessions left raw gets sealed once the conversation rests.
        rest(self, &chat);
        // A queue an earlier run left (it closed, or crashed, during a turn) has no turn coming
        // to end and send it: it goes now. Messages being logged start a turn whose end sends it.
        if !self.at_work(id) {
            self.release_queue(id);
        }
        // A check an earlier run was making when it stopped is not one now; a goal it left on is
        // reviewed again (unless a turn runs: its end does it), as a cut turn resumes, unless the
        // user wants none to (`resume_turns`).
        crate::goal::edit(self, id, |g| g.checking = false);
        if self.config.read().resume_turns() {
            crate::goal::review_after(self, &chat);
        }
        Some(chat)
    }

    fn host(self: &Arc<Self>, id: &str) -> Arc<Compactor> {
        Arc::new(Compactor {
            inner: Arc::downgrade(self),
            id: id.to_string(),
        })
    }

    async fn open_memory(self: &Arc<Self>, id: &str, dir: &Path) -> Result<Memory, String> {
        // An imported conversation opens and reads without a call: its import's summaries wait
        // for the first message written in it (docs/MEMORY.md §9).
        let imported = self.convs.lock().get(id).is_some_and(|m| m.src.is_some());
        // Off, it summarizes nothing from the start (docs/MEMORY.md §9 bis).
        let summaries = self.summaries_of(id);
        // Another process may hold the lock for a moment only (a read for its search index):
        // tried again for a while before the conversation counts as held elsewhere.
        let until = Instant::now() + LOCKED_WAIT;
        loop {
            let (dir, host) = (dir.to_path_buf(), self.host(id));
            let open = move || Memory::open_as(&dir, host, imported, summaries);
            match tokio::task::spawn_blocking(open).await {
                Ok(Ok(m)) => return Ok(m),
                Ok(Err(StoreError::Locked)) if Instant::now() < until => {
                    tokio::time::sleep(LOCKED_AGAIN).await;
                }
                Ok(Err(e)) => return Err(e.to_string()),
                Err(e) => return Err(e.to_string()),
            }
        }
    }

    /// A branch's memory: its parent's, forked before `at`.
    async fn fork(self: &Arc<Self>, p: &Parent, id: &str, dir: &Path) -> Result<Memory, String> {
        let parent = Box::pin(self.chat(&p.id))
            .await
            .ok_or_else(|| format!("its parent {} could not be opened", p.id))?;
        let (pmem, at, d, host) = (parent.mem.clone(), p.at, dir.to_path_buf(), self.host(id));
        let summaries = self.summaries_of(id);
        let forked = tokio::task::spawn_blocking(move || {
            // Begun: the marker stays until the fork is whole, so a fork cut short is never
            // opened as the branch.
            if d.join("main").exists() || d.join(FORKING).exists() {
                set_aside(&d);
            }
            std::fs::create_dir_all(&d).map_err(|e| e.to_string())?;
            std::fs::write(d.join(FORKING), b"").map_err(|e| e.to_string())?;
            let m = pmem
                .fork_as(at, &d, host, summaries)
                .map_err(|e| e.to_string())?;
            std::fs::remove_file(d.join(FORKING)).map_err(|e| e.to_string())?;
            Ok::<Memory, String>(m)
        })
        .await;
        let why = match forked {
            Ok(Ok(m)) => return Ok(m),
            Ok(Err(e)) => e.to_string(),
            Err(e) => e.to_string(),
        };
        let d = dir.to_path_buf();
        let _ = tokio::task::spawn_blocking(move || set_aside(&d)).await;
        Err(format!("forking it from {} failed ({why})", p.id))
    }
}

/// How long a conversation another process holds is tried again before it counts as held
/// elsewhere (a quarter of it in tests, where another engine lets go at once), and how often.
const LOCKED_WAIT: Duration = if cfg!(test) {
    Duration::from_millis(500)
} else {
    Duration::from_secs(2)
};
const LOCKED_AGAIN: Duration = Duration::from_millis(100);

/// In a branch's folder while its fork is under way.
const FORKING: &str = "forking";

async fn exists(path: PathBuf) -> bool {
    tokio::task::spawn_blocking(move || path.exists())
        .await
        .unwrap_or(true)
}

/// Moves what an unfinished fork wrote into a folder of its own, beside the conversation's meta:
/// kept, and out of the way of the next fork.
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

/// Regenerate: the last message before the branch's cut that opened a turn (the user's, or a
/// report of another conversation), answered anew.
pub(crate) async fn regenerate(inner: &Arc<Inner>, branch: &str) {
    let Some(chat) = inner.chat(branch).await else {
        return;
    };
    let mem = &chat.mem;
    let opens = |i: u64| mem.message(i).is_some_and(|r| r.kind.starts_turn());
    // `end`: past the last page of that message; `start`: its first page.
    let mut end = mem.count();
    while end > 0 && !opens(end - 1) {
        end -= 1;
    }
    if end == 0 {
        return;
    }
    let kind = mem.message(end - 1).map(|r| r.kind);
    let mut start = end - 1;
    while start > 0
        && mem
            .message(start - 1)
            .is_some_and(|r| Some(r.kind) == kind && r.more)
    {
        start -= 1;
    }
    chat.st.lock().wait.push((start, end));
    super::kick(inner, &chat);
}
