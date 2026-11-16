//! A requested copy integration joins the main repository's sync, including its resolver,
//! recovery note, Stop and Undo. Only its first merge is requested; its remote steps respect
//! the repository's automatic sync setting.

use std::path::Path;
use std::sync::Arc;

use alpaa_git::GitError;
use tokio_util::sync::CancellationToken;

use super::note::CopyRequest;
use super::{Task, run};
use crate::Inner;
use crate::copies::WorkCopy;

/// A queued request always releases its resolution; a run cut before `synced` also releases
/// its slot. Its recovery note stays for the next look to finish or safely give up.
struct Claim<'a> {
    inner: &'a Inner,
    root: &'a Path,
    resolution: crate::git::Resolution,
    running: bool,
}

impl Drop for Claim<'_> {
    fn drop(&mut self) {
        self.inner.git.end_resolving(&self.resolution);
        if self.running
            && let Some(state) = self.inner.git.syncs.lock().get_mut(self.root)
        {
            state.running = false;
            if let Some(stop) = state.stop.take() {
                stop.cancel();
            }
            state.idle.notify_one();
        }
    }
}

impl Inner {
    /// Merges a copy into its main repository and syncs that repository. A sync already at
    /// work finishes first, including the time it spends outside the git lock with a model.
    pub(crate) async fn integrate_copy(
        self: &Arc<Self>,
        folder: &Path,
        copy: &WorkCopy,
        by: Option<&str>,
    ) -> Result<Option<String>, GitError> {
        let _task = Task::start(self);
        let stop = CancellationToken::new();
        // A handle to the same Stop while queued and during both repositories' steps.
        let resolution = self.git.start_resolving(folder, stop.clone());
        let root = &copy.repo;
        let mut claim = Claim {
            inner: self,
            root,
            resolution,
            running: false,
        };
        // Capture before waiting for another sync: later commits need another user gesture.
        // Stop is registered before this first read, including if the panel stops it at once.
        let head = tokio::select! {
            head = alpaa_git::head_of(&copy.path) => head.ok_or(GitError::NotACopy)?,
            _ = stop.cancelled() => return Err(GitError::Stopped),
        };
        // Owned for the queued task and its recovery note; live metadata cannot pin a request.
        let request = CopyRequest {
            copy: copy.clone(),
            head,
            by: by.map(str::to_owned),
        };
        let lock = self.git.of(root);
        loop {
            let waiting = {
                let _guard = lock.lock().await;
                let mut syncs = self.git.syncs.lock();
                // Owned: the map keeps the repository after the action ends.
                let state = syncs.entry(root.to_path_buf()).or_default();
                if state.running {
                    // Shared across the sync task and this waiting request.
                    Some(Arc::clone(&state.idle))
                } else {
                    state.running = true;
                    claim.running = true;
                    None
                }
            };
            match waiting {
                Some(idle) => tokio::select! {
                    _ = idle.notified() => {},
                    _ = stop.cancelled() => return Err(GitError::Stopped),
                },
                None => break,
            }
        }
        // A handle to the same Stop in both panels, including when they name subfolders.
        self.sync_stop(root, Some(stop.clone()));
        let (end, outcome) = run::copy(self, request, &stop).await;
        self.sync_stop(root, None);
        let stopped = end.said == super::SyncSaid::Stopped;
        // A rebase may rewrite the integrated commits. The completed merge is remembered;
        // the caller separately checks the requested revision before tidying the copy.
        let merged = outcome.merged;
        // A main-repository turn holds only the remote steps; its end sends this merge too.
        if merged && !self.sync_off(root) && self.at_work_in(root) {
            let mut syncs = self.git.syncs.lock();
            if let Some(state) = syncs.get_mut(root) {
                state.wanted = true;
                // Owned: a later hook refusal must reach the conversation that requested it.
                state.by = by.map(str::to_owned);
            }
        }
        let probe = self.probe_git(root).await;
        self.tell_repo(root, &crate::git::GitUpdate::Probe(probe));
        // `synced` releases this run and may start the next one: the guard no longer owns it.
        claim.running = false;
        let end = self.synced(root, root, end);
        // The copy's panel offers the main repository's result and its same Undo.
        self.tell_syncing(&copy.path, super::Syncing::Done(Arc::clone(&end)));
        let ids = self.in_repo(&copy.path);
        if !ids.is_empty() {
            self.emit(crate::EngineEvent::Synced {
                ids,
                // Copied: the terminal's line owns its words, the panel keeps its result.
                said: end.said.clone(),
            });
        }
        match outcome.failure {
            Some(error) => Err(error),
            None if stopped => Err(GitError::Stopped),
            None if merged => Ok(outcome.requested),
            None => Err(GitError::Conflicts),
        }
    }
}
