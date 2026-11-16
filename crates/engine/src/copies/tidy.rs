//! A copy tidied once its work is merged, and copies left behind put right at the start.
//!
//! Tidied (the setting `tidy_copies`, off by default): a copy whose pull request was seen open and
//! is merged, or which was just integrated, and that is clean (nothing its branch does not keep)
//! and, for a pull request, neither ahead of nor behind its remote, once nothing runs in it. Its conversations go back to
//! the repository (the same subfolder) and to the settled ones; its cleanup runs; it goes; its
//! branch goes only if git says it is merged (`branch -d`). Nothing of the user's is lost.
//!
//! At the start: a copy of a conversation alive whose folder went (deleted by hand, a removal or
//! a making cut short) is made again on its branch, and prepared; one whose setup a1pa's closing
//! cut short is prepared again (`WorkCopy::unprepared`); one of a conversation in the trash whose
//! removal was cut short before the restart (`WorkCopy::cut`) is finished; one of a conversation
//! in the trash, or one no meta names (a making cut before its meta was written), goes if its
//! branch keeps all it holds, else stays and is told (`Engine::left_copies`): never removed with
//! work in it. A setup run here says its failures under the composer (`setup::said_aside`).

use std::path::{Path, PathBuf};
use std::sync::Arc;

use super::{BUSY, WorkCopy, setup, within};
use crate::{Engine, Inner};

/// A pull request's cleanup has no pinned integration. A copy merged locally is tidied only
/// while it still holds that exact commit, including after cleanup scripts have run.
async fn integrated_still_at(path: &Path, integrated: Option<&str>) -> bool {
    match integrated {
        Some(expected) => alpaa_git::head_of(path).await.as_deref() == Some(expected),
        None => true,
    }
}

impl Engine {
    /// The copies left behind with work in them that no conversation alive works in (found at
    /// the start, or kept when their conversation went to the trash): the user's to look at.
    pub fn left_copies(&self) -> Vec<PathBuf> {
        // Copied: a few paths, read out of the lock.
        self.inner.copies.left.lock().clone()
    }
}

impl Inner {
    /// The copy in `path` was integrated, or its pull request merged: tidied if the setting says
    /// so and nothing of the user's would be lost, once nothing runs in it (a turn, a background
    /// job). `in_sync`: neither ahead nor behind its remote (always so for a copy just
    /// integrated, which follows nothing). `integrated`: the exact HEAD merged before any
    /// remote rebase; newer committed work keeps the copy and its conversations where they are.
    pub(crate) fn tidy_copy(
        self: &Arc<Self>,
        path: PathBuf,
        in_sync: bool,
        integrated: Option<String>,
    ) {
        if !self.config.read().tidy_copies() || !in_sync {
            return;
        }
        // Shared with the task, which outlives this call.
        let inner = Arc::clone(self);
        // A sync's cleanup is settled before its test's folders can go, just like its git.
        let task = crate::git_sync::Task::start(self);
        self.rt.spawn(async move {
            let _task = task;
            inner.idle(&path).await;
            let _busy = BUSY.lock().await;
            if inner.copy_busy(&path) {
                return;
            }
            // Copied: read out of the list's lock.
            let copy = inner
                .convs
                .lock()
                .iter()
                .filter(|m| m.trashed.is_none())
                .find_map(|m| m.in_copy().filter(|c| c.path == path).cloned());
            let Some(copy) = copy else { return };
            if !alpaa_git::worktree::kept_by_branch(&copy.path).await
                || !integrated_still_at(&copy.path, integrated.as_deref()).await
            {
                return;
            }
            // Torn down from here on: a copy kept after all is prepared again.
            inner.on_copy(&copy.path, |c| c.unprepared = true);
            setup::clean_up(&inner, &copy).await;
            // Looked at again past the cleanup, which may run for a while: a turn begun meanwhile
            // keeps its copy, prepared again.
            if inner.copy_busy(&path)
                || !alpaa_git::worktree::kept_by_branch(&copy.path).await
                || !integrated_still_at(&copy.path, integrated.as_deref()).await
            {
                drop(_busy);
                let failed = setup::prepare(&inner, &copy).await;
                setup::said_aside(&inner, &copy, super::Aside::of(failed));
                return;
            }
            // Moved back once the copy is gone: a removal that fails (a file held open) leaves the
            // conversations where they work, in a copy made whole again.
            match alpaa_git::worktree::remove(&copy.repo, &copy.path).await {
                Ok(()) => {
                    inner.back_to_repository(&copy, true);
                    // A branch a1pa made goes once merged; one that was the user's stays.
                    if !copy.given {
                        alpaa_git::worktree::drop_if_merged(&copy.repo, &copy.branch).await;
                    }
                }
                Err(e) => {
                    tracing::warn!("a tidied copy stays: {e}");
                    match super::life::make_whole(&copy).await {
                        Ok(()) => {
                            drop(_busy);
                            let failed = setup::prepare(&inner, &copy).await;
                            setup::said_aside(&inner, &copy, super::Aside::of(failed));
                        }
                        // Marked: its turns wait, and the next start makes it whole.
                        Err(e) => {
                            tracing::warn!("a copy cut short could not be made whole: {e}");
                            inner.on_copy(&copy.path, |c| c.cut = true);
                            // Allocated: git's words, once.
                            let words = e.to_string();
                            setup::said_aside(&inner, &copy, super::Aside::NotMadeAgain(words));
                        }
                    }
                }
            }
        });
    }

    /// The conversations alive that work in `copy` work in its repository again (each folder in
    /// the copy becomes the same subfolder of the repository); `settle`: their work is merged,
    /// they go to the settled ones.
    fn back_to_repository(&self, copy: &WorkCopy, settle: bool) {
        // Owned: the ids outlive the list's lock (a few).
        let ids: Vec<String> = self
            .convs
            .lock()
            .iter()
            .filter(|m| m.trashed.is_none() && m.works_in(&copy.path))
            .map(|m| m.id.clone())
            .collect();
        for id in &ids {
            self.convs.lock().update(id, |m| {
                for f in m.folders.iter_mut() {
                    if let Some(rel) = within(f, &copy.path) {
                        // Owned: the folder the meta keeps.
                        *f = match rel.as_os_str().is_empty() {
                            true => copy.repo.clone(),
                            false => copy.repo.join(rel),
                        };
                    }
                }
                if m.copy.as_ref().is_some_and(|c| c.path == copy.path) {
                    m.copy = None;
                }
                if settle {
                    m.settled = true;
                    m.back = None;
                }
            });
        }
        self.emit_conversations();
    }

    /// Copies left behind put right, off the start's path (`tidy`'s module text).
    pub(crate) fn copies_at_start(self: &Arc<Self>) {
        // Taken here, before any turn resumes: a turn of a conversation whose copy went waits for
        // it (`copy_ready`). Nothing else holds it this early; should something, the pass waits.
        let early = BUSY.try_lock().ok();
        // Shared with the task, which outlives this call.
        let inner = Arc::clone(self);
        self.rt.spawn(async move {
            let busy = match early {
                Some(busy) => busy,
                None => BUSY.lock().await,
            };
            // Copied out of the list's lock: the copies conversations work in, and whether one
            // alive works in each (one a branch and its trashed parent share counts as alive, so
            // does one a conversation alive works in without its record: a child, a fresh start).
            let (alive, trashed): (Vec<WorkCopy>, Vec<WorkCopy>) = {
                let convs = inner.convs.lock();
                let mut all: Vec<WorkCopy> = Vec::new();
                for c in convs.iter().filter_map(|m| m.in_copy()) {
                    if !all.iter().any(|k| k.path == c.path) {
                        // Copied: as above.
                        all.push(c.clone());
                    }
                }
                all.into_iter().partition(|c| {
                    convs
                        .iter()
                        .any(|m| m.trashed.is_none() && m.works_in(&c.path))
                })
            };
            // Allocated: the copies made again whose setup runs once the lock is let go.
            let mut to_prepare = Vec::new();
            for copy in &alive {
                if !copy.repo.exists() {
                    continue;
                }
                let made = match (copy.path.exists(), copy.cut) {
                    // Its setup cut short by a1pa closing: run again.
                    (true, false) => {
                        if copy.unprepared && !copy.held {
                            to_prepare.push(copy);
                        }
                        continue;
                    }
                    // Given back with its removal cut short: whole again.
                    (true, true) => super::life::make_whole(copy).await,
                    (false, _) => {
                        alpaa_git::worktree::make_on(&copy.repo, &copy.path, &copy.branch).await
                    }
                };
                match made {
                    Ok(()) => {
                        if copy.cut {
                            inner.on_copy(&copy.path, |c| c.cut = false);
                        }
                        if !copy.held {
                            to_prepare.push(copy);
                        }
                    }
                    // Its branch went, or is checked out elsewhere: its conversations work in the
                    // repository again rather than in a folder that is not there.
                    Err(e) => {
                        tracing::warn!("a copy that went could not be made again: {e}");
                        inner.back_to_repository(copy, false);
                    }
                }
            }
            // Allocated: the copies told to the user (most often none).
            let mut left = Vec::new();
            for copy in &trashed {
                if !copy.path.exists() {
                    // Gone since its removal was cut short: its mark goes, and its repository
                    // forgets it.
                    if copy.cut {
                        let _ = alpaa_git::worktree::remove(&copy.repo, &copy.path).await;
                        inner.on_copy(&copy.path, |c| c.cut = false);
                    }
                    continue;
                }
                // Its removal cut short before a restart: finished once seen again to have
                // begun, else still marked for Undo and the next start; one that holds work
                // after all is kept like any other.
                if copy.cut {
                    if super::life::removal_began(&copy.path).await {
                        if super::life::finish_removal(copy).await {
                            inner.on_copy(&copy.path, |c| c.cut = false);
                        }
                        continue;
                    }
                    inner.on_copy(&copy.path, |c| c.cut = false);
                }
                if alpaa_git::worktree::kept_by_branch(&copy.path).await {
                    setup::clean_up(&inner, copy).await;
                    if alpaa_git::worktree::remove(&copy.repo, &copy.path)
                        .await
                        .is_ok()
                    {
                        continue;
                    }
                }
                // Owned: told past this pass.
                left.push(copy.path.clone());
            }
            let named = |p: &Path| alive.iter().chain(&trashed).any(|c| c.path == p);
            for folder in unnamed(&inner.paths.data, &named) {
                if !remove_unnamed(&folder).await {
                    left.push(folder);
                }
            }
            // Added to those a trash kept meanwhile.
            {
                let mut kept = inner.copies.left.lock();
                for path in left {
                    if !kept.contains(&path) {
                        kept.push(path);
                    }
                }
            }
            // The setups may run for minutes: turns and other copies do not wait on them.
            drop(busy);
            for copy in to_prepare {
                let failed = setup::prepare(&inner, copy).await;
                setup::said_aside(&inner, copy, super::Aside::of(failed));
            }
        });
    }
}

/// The folders under `copies/` that `named` does not name: each repository's group, then its
/// copies.
fn unnamed(data: &Path, named: &dyn Fn(&Path) -> bool) -> Vec<PathBuf> {
    let root = crate::own_git::place(data).join("copies");
    let Ok(groups) = std::fs::read_dir(&root) else {
        return Vec::new();
    };
    // Allocated: the folders found (most often none).
    let mut out = Vec::new();
    for group in groups.flatten().filter(|e| e.path().is_dir()) {
        let Ok(copies) = std::fs::read_dir(group.path()) else {
            continue;
        };
        for copy in copies.flatten() {
            let path = copy.path();
            if path.is_dir() && !named(&path) {
                out.push(path);
            }
        }
    }
    out
}

/// A copy no conversation names goes, if git knows it as a copy of a repository and its branch
/// keeps all it holds (a making cut short); its branch too, only if merged. False: it stays.
async fn remove_unnamed(folder: &Path) -> bool {
    let Some((repo, _)) = alpaa_git::worktree::main_of(folder).await else {
        return false;
    };
    if !alpaa_git::worktree::kept_by_branch(folder).await {
        return false;
    }
    // Read before it goes: the branch to drop if merged.
    let own = branch_of(folder).await;
    if alpaa_git::worktree::remove(&repo, folder).await.is_err() {
        return false;
    }
    // Only a branch a1pa names goes, and only merged: any other is the user's.
    if let Some(own) = own.filter(|b| b.starts_with("a1pa/")) {
        alpaa_git::worktree::drop_if_merged(&repo, &own).await;
    }
    true
}

/// The branch checked out in `folder`.
async fn branch_of(folder: &Path) -> Option<String> {
    match alpaa_git::probe(folder).await {
        alpaa_git::Probe::Repo(s) => match s.head {
            alpaa_git::Head::Branch(b) => Some(b),
            _ => None,
        },
        _ => None,
    }
}
