//! A copy's life with its conversations: it goes when the last one working in it goes to the
//! trash, once nothing runs in it (a turn, a background job such as a dev server, its setup: a
//! process working there would hold its files, and the removal would stop halfway) and its branch
//! keeps all it holds; one with work in it stays and is named in the palette (`Kept::left`).
//! Undo makes it again where it went, and makes whole one whose removal was cut short.

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use super::{BUSY, WorkCopy, setup};
use crate::Inner;

/// How often a copy waiting to go looks whether what ran in it has ended.
pub(super) const LOOK: Duration = Duration::from_secs(2);

impl Inner {
    /// Conversations `ids` went to the trash: each copy no conversation alive works in any more
    /// gets its cleanup, then goes, once nothing runs in it and its branch keeps all it holds
    /// (else it stays, the user's work in it, named in the palette, and Undo finds it there).
    pub(crate) fn copies_trashed(self: &Arc<Self>, ids: &[&str]) {
        for copy in self.copies_of(ids) {
            // Shared with the task, which outlives this call.
            let inner = Arc::clone(self);
            self.rt.spawn(async move {
                // Given back meanwhile, or taken by another conversation: it stays.
                if !inner.idle_unused(&copy.path).await {
                    return;
                }
                let _busy = BUSY.lock().await;
                if inner.copy_in_use(&copy.path) || inner.copy_busy(&copy.path) {
                    return;
                }
                if !alpaa_git::worktree::kept_by_branch(&copy.path).await {
                    tracing::info!("a copy that went with its conversation holds work: kept");
                    let mut left = inner.copies.left.lock();
                    if !left.contains(&copy.path) {
                        // Owned: the palette names it until it is given back.
                        left.push(copy.path.clone());
                    }
                    return;
                }
                // Torn down from here on: a copy given back meanwhile is prepared again.
                inner.on_copy(&copy.path, |c| c.unprepared = true);
                setup::clean_up(&inner, &copy).await;
                // Looked at again past the cleanup, which may run for a while: a turn begun or a
                // conversation given back meanwhile keeps its copy.
                if inner.copy_in_use(&copy.path)
                    || inner.copy_busy(&copy.path)
                    || !alpaa_git::worktree::kept_by_branch(&copy.path).await
                {
                    return;
                }
                if let Err(e) = alpaa_git::worktree::remove(&copy.repo, &copy.path).await {
                    tracing::warn!("a copy that went with its conversation stays: {e}");
                    if copy.path.exists() && removal_began(&copy.path).await {
                        // Kept in its record: Undo makes it whole again, the start finishes the
                        // removal, a restart between them too.
                        inner.on_copy(&copy.path, |c| c.cut = true);
                    } else if copy.path.exists() {
                        // Refused before anything went (work written meanwhile, a lock of
                        // git's): kept whole, named in the palette.
                        let mut left = inner.copies.left.lock();
                        if !left.contains(&copy.path) {
                            // Owned: as above.
                            left.push(copy.path.clone());
                        }
                    }
                }
            });
        }
    }

    /// Conversations `ids` came back from the trash: each copy whose folder went is made again
    /// on its branch, and prepared again; one whose removal was cut short gets back what the
    /// removal took.
    pub(crate) fn copies_restored(self: &Arc<Self>, ids: &[&str]) {
        for copy in self.copies_of(ids) {
            self.copies.left.lock().retain(|p| *p != copy.path);
            // Shared with the task, which outlives this call.
            let inner = Arc::clone(self);
            self.rt.spawn(async move {
                let _busy = BUSY.lock().await;
                // Read again under the lock: a removal cut short, or a cleanup run, meanwhile
                // marks the record.
                let (cut, unprepared) = inner
                    .convs
                    .lock()
                    .iter()
                    .filter_map(|m| m.copy.as_ref())
                    .find(|c| c.path == copy.path)
                    .map_or((false, false), |c| (c.cut, c.unprepared));
                let made = match (copy.path.exists(), cut) {
                    (true, false) if !unprepared => return,
                    // Torn down, or its setup cut short by a1pa closing: prepared again.
                    (true, false) => Ok(()),
                    (true, true) => make_whole(&copy).await,
                    (false, _) => {
                        alpaa_git::worktree::make_on(&copy.repo, &copy.path, &copy.branch).await
                    }
                };
                match &made {
                    Ok(()) if cut => inner.on_copy(&copy.path, |c| c.cut = false),
                    Ok(()) => {}
                    // Still marked, the next start tries again; said under the composer now:
                    // its conversation works in a copy that lacks files.
                    Err(e) => {
                        tracing::warn!("a copy given back could not be made again: {e}");
                        if copy.path.exists() {
                            inner.on_copy(&copy.path, |c| c.cut = true);
                        }
                        // Allocated: git's words, once.
                        let words = e.to_string();
                        setup::said_aside(&inner, &copy, super::Aside::NotMadeAgain(words));
                    }
                }
                // The setup may run for minutes: other copies do not wait on it.
                drop(_busy);
                // A held setup stays held: still the user's word to give.
                if made.is_ok() && !copy.held {
                    let failed = setup::prepare(&inner, &copy).await;
                    setup::said_aside(&inner, &copy, super::Aside::of(failed));
                }
            });
        }
    }

    /// Waits until nothing runs in the copy in `path`; false when a conversation alive works in
    /// it again meanwhile (given back by Undo).
    async fn idle_unused(&self, path: &Path) -> bool {
        loop {
            if self.copy_in_use(path) {
                return false;
            }
            if !self.copy_busy(path) {
                return true;
            }
            tokio::time::sleep(LOOK).await;
        }
    }

    /// Waits until nothing runs in the copy in `path`, for as long as it takes (a dev server may
    /// run for hours).
    pub(super) async fn idle(&self, path: &Path) {
        while self.copy_busy(path) {
            tokio::time::sleep(LOOK).await;
        }
    }

    /// Whether something runs in the copy in `path`: its setup, one of its scripts (a dev
    /// server keeps its files open), or a turn or a background job of any conversation working
    /// in it (a branch, a conversation it started), in the trash too (stopped a moment ago, its
    /// process may not have ended yet).
    pub(super) fn copy_busy(&self, path: &Path) -> bool {
        if self.copies.preparing.lock().contains(path) || self.scripts_run_in(path) {
            return true;
        }
        // Owned: the ids, looked at once the list's lock is let go (the turns take their locks
        // in another order).
        let ids: Vec<String> = self
            .convs
            .lock()
            .iter()
            .filter(|m| m.works_in(path))
            .map(|m| m.id.clone())
            .collect();
        ids.iter().any(|id| self.at_work(id) || self.jobs.runs(id))
    }

    /// The copies of conversations `ids` (each once).
    fn copies_of(&self, ids: &[&str]) -> Vec<WorkCopy> {
        let convs = self.convs.lock();
        // Owned: the copies outlive the list's lock (a few).
        let mut out: Vec<WorkCopy> = Vec::new();
        for id in ids {
            let Some(copy) = convs.get(id).and_then(|m| m.in_copy()) else {
                continue;
            };
            if !out.iter().any(|c| c.path == copy.path) {
                // Copied: as above.
                out.push(copy.clone());
            }
        }
        out
    }

    /// Whether a conversation alive works in the copy in `path` (a branch of its conversation
    /// works there too).
    pub(super) fn copy_in_use(&self, path: &Path) -> bool {
        self.convs
            .lock()
            .iter()
            .any(|m| m.trashed.is_none() && m.works_in(path))
    }
}

/// A copy whose removal was cut short, made whole: still a copy, it gets back the files the
/// removal deleted; no longer one (its link to the repository went first), what is left is
/// cleared (a few tries: the file that held it may be let go a moment later) and it is made again.
/// Only for a removal that began on a copy its branch kept whole: nothing of the user's is in it.
pub(super) async fn make_whole(copy: &WorkCopy) -> Result<(), alpaa_git::GitError> {
    // Its link read on the disk, never by git, which would look further up without it.
    if copy.path.join(".git").exists() {
        return alpaa_git::worktree::bring_back(&copy.path).await;
    }
    clear(&copy.path).await;
    alpaa_git::worktree::make_on(&copy.repo, &copy.path, &copy.branch).await
}

/// Whether a removal that stopped had begun deleting the copy in `path`: its link to its
/// repository gone, or nothing but tracked files missing. One refused before anything went (work
/// written meanwhile, a lock of git's) is the user's, kept whole.
pub(super) async fn removal_began(path: &Path) -> bool {
    !path.join(".git").exists() || alpaa_git::worktree::only_deleted(path).await
}

/// A removal cut short, finished (at the start, its conversations still in the trash): what is
/// left of the copy is cleared and its repository forgets it, once seen again to have begun.
/// False: something still holds a file, or it holds work after all, and it stays.
pub(super) async fn finish_removal(copy: &WorkCopy) -> bool {
    removal_began(&copy.path).await
        && clear(&copy.path).await
        && alpaa_git::worktree::remove(&copy.repo, &copy.path)
            .await
            .is_ok()
}

/// The folder in `path` cleared, a few tries (the file that held it may be let go a moment
/// later); whether it is gone.
async fn clear(path: &Path) -> bool {
    for k in 0..5 {
        // Owned for the blocking task: the folder's path, once per try.
        let owned = path.to_path_buf();
        let cleared = tokio::task::spawn_blocking(move || std::fs::remove_dir_all(owned)).await;
        if matches!(cleared, Ok(Ok(()))) || !path.exists() {
            return true;
        }
        if k < 4 {
            tokio::time::sleep(Duration::from_millis(500)).await;
        }
    }
    false
}
