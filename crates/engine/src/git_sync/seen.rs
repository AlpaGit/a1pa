//! What a look sees of a repository's sync: HEAD gone ahead on its branch (a commit, an agent's
//! at the end of its turn), a sync left to the user that is over, a sync cut short to take up.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

use alpaa_git::{Head, Probe, Status};

use super::{Task, in_own_repo, note};
use crate::Inner;

/// Whether a repository has something of its own for the remote: a branch with commits the
/// remote has not, or never pushed; with a remote, no operation under way.
fn has_to_send(s: &Status) -> bool {
    matches!(s.head, Head::Branch(_))
        && s.remote
        && s.operation.is_none()
        && s.conflicts() == 0
        && (s.ahead > 0 || s.upstream.is_none())
}

impl Inner {
    /// A look at `folder`'s repository came (`probe`): HEAD gone ahead on its branch since the
    /// last look (a commit, an agent's or the user's in a terminal) wants a sync; a sync wanted
    /// starts when nothing holds it.
    pub(crate) fn sync_seen(self: &Arc<Self>, folder: &Path, probe: &Probe) {
        let Probe::Repo(s) = probe else { return };
        // The folder's repository, for the lock its actions and its sync share.
        self.git.root_of(folder, &s.root);
        // A conversation may have only its copy open after a crash. Its look must also wake
        // the explicitly requested merge in the main repository, whose folder no panel polls.
        if let Some(copy) = self.copy_at(&s.root)
            && self.cut_short(&copy.repo)
        {
            let free = self
                .git
                .syncs
                .lock()
                .get(&copy.repo)
                .is_none_or(|state| !state.running && !state.parked);
            if free {
                self.want_sync(&copy.repo, &copy.repo);
            }
        }
        let (running, parked) = self
            .git
            .syncs
            .lock()
            .get(&s.root)
            .map_or((false, false), |st| (st.running, st.parked));
        if parked {
            // Left to the user: theirs while it is under way, unless it is another of theirs now
            // (given up and started again), which ends the pause as a finished one does.
            if s.operation.is_some() {
                self.parked_still(folder, &s.root);
                return;
            }
            // Finished or given up by the user: nothing is halfway any more, and a commit it
            // made goes as any other (HEAD gone ahead). The line that said it was left goes.
            note::forget(&self.sync_note(&s.root));
            if let Some(st) = self.git.syncs.lock().get_mut(&s.root) {
                st.parked = false;
            }
            self.lifted(&s.root);
        } else if !running && self.cut_short(&s.root) {
            // A sync a1pa's closing cut short (its integration may be halfway): taken up again.
            self.want_sync(folder, &s.root);
            return;
        }
        let (Head::Branch(branch), Some(oid)) = (&s.head, &s.oid) else {
            return;
        };
        let before = {
            let mut syncs = self.git.syncs.lock();
            // Owned: the map keys the repository past the look.
            let st = syncs.entry(s.root.clone()).or_default();
            let before = st.head.replace((branch.clone(), oid.clone()));
            match &before {
                Some((b, o)) if b == branch && o != oid && has_to_send(s) => before,
                _ => None,
            }
        };
        let Some((_, from)) = before else {
            self.sync_if_wanted(folder, s);
            return;
        };
        // Moved on its branch: a commit only when the commit before is in its past (a reset, an
        // amend or a rebase is the user's rewrite, never pushed by itself).
        let task = Task::start(self);
        // Owned: the task keeps them.
        let (folder, root, oid) = (folder.to_path_buf(), s.root.clone(), oid.clone());
        self.rt.spawn(async move {
            if alpaa_git::is_ancestor(&root, &from, &oid).await {
                task.0.want_sync(&folder, &root);
            }
        });
    }

    /// The integration left to the user in the repository at `root` is still under way: when it
    /// is no longer the sync's own (its mark), the pause ends, its line goes. No git runs for it.
    fn parked_still(self: &Arc<Self>, folder: &Path, root: &Path) {
        let task = Task::start(self);
        // Owned: the task keeps them.
        let (folder, root) = (folder.to_path_buf(), root.to_path_buf());
        self.rt.spawn(async move {
            let inner = &task.0;
            let note = inner.sync_note(&root);
            let Some(cut) = note::read_note(&note) else {
                return;
            };
            // Without its record, the sync's while it started where HEAD was kept and bears its
            // mark (a rebase the user started again from the same commit has none).
            let ours = match &cut.record {
                Some(record) => record.holds(&folder).await,
                None => alpaa_git::from_kept(&folder, &cut.kept).await,
            };
            if ours {
                return;
            }
            note::forget(&note);
            if let Some(st) = inner.git.syncs.lock().get_mut(&root) {
                st.parked = false;
            }
            inner.lifted(&root);
        });
    }

    /// A sync wanted in the repository of `s`, still to run: started when nothing holds it (one
    /// held by changes, once they are committed or gone).
    fn sync_if_wanted(self: &Arc<Self>, folder: &Path, s: &Status) {
        let clean = s
            .changes
            .iter()
            .all(|c| c.kind == alpaa_git::ChangeKind::Untracked);
        let wanted = self.git.syncs.lock().get(&s.root).is_some_and(|st| {
            st.wanted
                && !st.running
                && st.after.is_none_or(|t| Instant::now() >= t)
                && (clean || !st.clean_first)
        });
        if wanted {
            self.start_sync(folder, &s.root);
        }
    }

    /// A commit in the repository at `root` (from `folder`) wants a sync: it starts when
    /// nothing holds it.
    pub(crate) fn want_sync(self: &Arc<Self>, folder: &Path, root: &Path) {
        {
            let mut syncs = self.git.syncs.lock();
            // Owned: the map keys the repository.
            let st = syncs.entry(root.to_path_buf()).or_default();
            st.wanted = true;
            st.after = None;
            st.clean_first = false;
        }
        self.start_sync(folder, root);
    }

    /// A turn of conversation `id` starts: where HEAD is in its folders' repositories is noted
    /// when no look noted it yet, so a commit its agent makes is seen at the turn's end even
    /// with no git panel looking (the terminal). A folder in no repository of its own costs no
    /// git at all.
    pub(crate) fn sync_before_turn(self: &Arc<Self>, id: &str) {
        for folder in self.folders_of(id) {
            if self.git.knows(&folder) {
                let root = self.git.root(&folder);
                if let Some(st) = self.git.syncs.lock().get_mut(&root) {
                    let head = st.head.as_ref().map(|(_, oid)| oid.clone());
                    st.began(id, head);
                }
                continue;
            }
            let task = Task::start(self);
            // Owned: the task keeps it.
            let id = id.to_string();
            self.rt.spawn(async move {
                let inner = &task.0;
                if !in_own_repo(&folder) {
                    return;
                }
                // HEAD only, shown to nobody: one git process where a look runs more.
                let Some((root, Head::Branch(branch), Some(oid))) =
                    alpaa_git::head_where(&folder).await
                else {
                    return;
                };
                inner.git.root_of(&folder, &root);
                let mut syncs = inner.git.syncs.lock();
                let st = syncs.entry(root).or_default();
                // Cloned: the turn's start and the last look each keep the commit (a short id).
                st.began(&id, Some(oid.clone()));
                if st.head.is_none() {
                    st.head = Some((branch, oid));
                }
            });
        }
    }

    /// The turn of conversation `id` ended: its folders' repositories are looked at (a commit
    /// of its agent's wants a sync), and one that waited on it goes on. A folder in no
    /// repository of its own (an agent may have made one: then its next turn's end sees it)
    /// costs no git at all.
    pub(crate) fn sync_after_turn(self: &Arc<Self>, id: &str, folders: &[PathBuf]) {
        for folder in folders {
            let task = Task::start(self);
            // Owned: the task keeps them.
            let (folder, id) = (folder.clone(), id.to_string());
            self.rt.spawn(async move {
                let inner = &task.0;
                if !in_own_repo(&folder) {
                    return;
                }
                let probe = inner.probe_git(&folder).await;
                // A turn that ends on another commit than it began on made it: a hook's no goes
                // back to its agent.
                if let Probe::Repo(s) = &probe
                    && let Some(st) = inner.git.syncs.lock().get_mut(&s.root)
                    && let Some(at) = st.starts.iter().position(|(c, _)| *c == id)
                {
                    let (_, began) = st.starts.swap_remove(at);
                    if began != s.oid {
                        st.by = Some(id);
                    }
                }
                inner.sync_seen(&folder, &probe);
            });
        }
    }
}
