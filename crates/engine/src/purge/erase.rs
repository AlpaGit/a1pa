//! A conversation deleted for good: out of the list for every interface, its folder off the disk
//! (its journal, its index, its sub-agents' threads, its side questions), its import's source
//! left out of the next imports, and its agent's session handed to the eraser.
//!
//! Crash-safe: the folder is first moved whole out of `conversations/` into `purging/` (one
//! rename: a start never lists it again), then deleted; what a crash or a file held open leaves
//! in `purging/` goes at the next pass.

use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::Arc;

use crate::Inner;

/// Where folders wait to be deleted, in the data folder.
const PURGING: &str = "purging";

/// What a deletion did: how many went, and their agents' sessions by connector (none still
/// named by a conversation that stays).
#[derive(Debug, Default)]
pub(crate) struct Gone {
    pub deleted: usize,
    pub sessions: HashMap<String, Vec<String>>,
}

impl Inner {
    /// Deletes conversations `ids` for good: those in the trash and at rest; the others stay.
    /// On a blocking thread: it moves folders.
    pub(crate) fn delete_for_good(self: &Arc<Self>, ids: &[String]) -> Gone {
        let purging = self.paths.data.join(PURGING);
        clear(&purging);
        let mut gone = Gone::default();
        // The import sources left out from now on: their conversations went for good.
        let mut left = Vec::new();
        let mut sessions: Vec<(String, String)> = Vec::new();
        let before = self.convs.lock().iter().count();
        // Those that go now: in the trash and at rest.
        let ready: Vec<&String> = ids
            .iter()
            .filter(|id| {
                self.convs
                    .lock()
                    .get(id)
                    .is_some_and(|m| m.trashed.is_some())
                    && !self.at_work(id)
            })
            // The commands they left running must end, whatever stops a1pa from here on.
            .filter(|id| self.runs_condemned(id))
            .collect();
        // A journal a branch that stays reads its past in is kept for it (`pasts`).
        let leaving: HashSet<&str> = ready.iter().map(|id| id.as_str()).collect();
        let needed = self.pasts_needed(&leaving);
        for id in ready {
            if needed.contains(id) {
                let Some(meta) = self.convs.lock().remove(id) else {
                    continue;
                };
                // Nothing queued for its meta is written after it went.
                self.saver
                    .forget_under(&self.paths.conversations().join(id));
                self.runs_deleted(&meta);
                self.keep_past(id, meta.parent.or(meta.forked));
                self.approvals.forget(id);
                gone.deleted += 1;
                if let Some(src) = meta.src {
                    left.push(src.key);
                }
                if let Some(s) = meta.sessions.session {
                    sessions.push((s.connector, s.id));
                }
                continue;
            }
            // Its memory closed: its files are let go before the folder moves.
            let chat = self.chats.lock().remove(id);
            if let Some(chat) = chat {
                chat.mem.close();
            }
            // Its journal opened alone as a branch's past, which no branch reads any more.
            if let Some(mem) = self.pasts.lock().remove(id.as_str()) {
                mem.close();
            }
            let Some(meta) = self.convs.lock().remove(id) else {
                continue;
            };
            let dir = self.paths.conversations().join(id);
            // Nothing queued for its folder is written after it moved (it would come back).
            self.saver.forget_under(&dir);
            let moved = {
                let _no_write = self.saver.hold();
                move_out(&dir, &purging.join(id))
            };
            if let Err(e) = moved {
                // Still on disk, still in the trash: listed again at the next start, and
                // deleted by a later pass.
                tracing::warn!("conversation {id}: its folder stays for now: {e}");
            }
            self.runs_deleted(&meta);
            self.approvals.forget(id);
            gone.deleted += 1;
            if let Some(src) = meta.src {
                left.push(src.key);
            }
            if let Some(s) = meta.sessions.session {
                sessions.push((s.connector, s.id));
            }
        }
        if gone.deleted == 0 {
            return gone;
        }
        self.emit_conversations();
        // The kept journals whose last branch just went, with them.
        // What stays needs the same journals as before: those deleted now that a branch reads
        // were kept, and nothing that stays reads one more.
        self.release_pasts(&purging, &needed);
        clear(&purging);
        crate::import::left_out(self, left);
        // A session another conversation still names (it carries it on) stays.
        let named: HashSet<String> = self
            .convs
            .lock()
            .iter()
            .filter_map(|m| m.sessions.session.as_ref())
            // Owned: the ids outlive the list's lock.
            .map(|s| s.id.clone())
            .collect();
        for (connector, id) in sessions {
            if !named.contains(&id) {
                gone.sessions.entry(connector).or_default().push(id);
            }
        }
        // Their messages' words leave the search index once a quarter of the list went at once
        // (the index is made anew from the journals that stay); fewer, their rows wait, never
        // shown (a hit names a conversation that is no more).
        if gone.deleted * 4 >= before {
            self.search.remake_soon();
        }
        gone
    }
}

/// Moves folder `dir` to `to`; a folder already gone is no error.
pub(super) fn move_out(dir: &Path, to: &Path) -> std::io::Result<()> {
    if !dir.exists() {
        return Ok(());
    }
    if let Some(parent) = to.parent() {
        std::fs::create_dir_all(parent)?;
    }
    // A folder of the same name left there by an earlier pass goes first.
    if to.exists() {
        std::fs::remove_dir_all(to)?;
    }
    std::fs::rename(dir, to)
}

/// Deletes what waits in `purging`: what a file held open kept there waits for the next pass.
fn clear(purging: &Path) {
    let Ok(entries) = std::fs::read_dir(purging) else {
        return;
    };
    for e in entries.flatten() {
        if let Err(err) = std::fs::remove_dir_all(e.path()) {
            tracing::debug!("{}: stays for now: {err}", e.path().display());
        }
    }
    let _ = std::fs::remove_dir(purging);
}
