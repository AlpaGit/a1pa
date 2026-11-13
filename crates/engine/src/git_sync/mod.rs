//! Git with no gesture (docs/GIT.md §8): after each commit seen in a conversation's repository
//! (the git panel's, or HEAD gone ahead at a look, an agent's), what the remote has is fetched,
//! integrated as the repository says, its conflicts resolved, and the branch pushed
//! (`alpaa_git::sync`). On by default, per repository (`ProjectState::sync_off`). Never while an
//! agent works in the repository (after its turn), never in a working copy of a1pa's (its work
//! goes by Integrate), never in a repository that is the home folder.
//!
//! Conflicts go to the resolver of the panel (`resolve`), and what no model settles is kept
//! both ways; a model that needs the user, a file left or the user's Stop takes the integration
//! back without losing anything written since (`alpaa_git::take_back`), or, where that would
//! lose something (a conflict resolved by hand) or git refuses, leaves it as it is, said, until
//! the user finishes it or gives it up. A hook of the user's that says no goes back to the agent
//! of the conversation, as the user's message, to fix and commit again. What came of it is one
//! line in every interface (`said`), and Undo takes it back (`alpaa_git::unsync`).

mod ends;
mod note;
mod resume;
mod run;
pub mod said;

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use alpaa_core::Pick;
use alpaa_git::{Head, Op, Probe, Status, Synced};
use tokio_util::sync::CancellationToken;

use crate::Inner;

pub use said::SyncSaid;

/// How long a sync the network stopped waits before it is tried again at a look.
const AGAIN_AFTER: Duration = Duration::from_secs(5 * 60);

/// Where a sync is, for the git panel (`GitUpdate::Sync`). Cloned with the git events that
/// carry it (an `Arc` for its end).
#[derive(Clone, Debug, PartialEq)]
pub enum Syncing {
    /// At work: fetching and integrating, or pushing.
    Phase(alpaa_git::Phase),
    /// A file of its conflicts being resolved: its place among them (from 1), their count.
    Resolving { at: usize, of: usize, path: String },
    /// It ended. Shared: the panel and the Undo it offers hold the same.
    Done(Arc<SyncEnd>),
    /// It ended with nothing done: what the panel said before stays.
    Idle,
}

/// How a sync ended. Shared (`Syncing::Done`), never copied.
#[derive(Debug, PartialEq)]
pub struct SyncEnd {
    /// What every interface says of it.
    pub said: SyncSaid,
    /// The files a model resolved, and the model that resolved the most.
    pub resolved: Vec<String>,
    pub pick: Option<Pick>,
    /// The files kept both ways, and the remote's version beside each.
    pub both: Vec<(String, Option<String>)>,
    /// What git or a hook wrote, when it said no.
    pub words: Option<String>,
    /// HEAD before it: what a resolved file is shown against.
    pub before: Option<String>,
    /// What takes it back (None: nothing to take back).
    pub undo: Option<Op>,
    /// Held as rewritten: where the remote's branch is, which a push over it expects.
    pub over: Option<String>,
    /// Stopped by what only delays it (the network, the models down or at their limit): tried
    /// again a while later.
    pub again: bool,
    /// The branch and the commit it left HEAD on: its own commits (a merge, an undoing commit)
    /// are no commit of anyone's to sync again.
    pub(crate) left: Option<(String, Box<str>)>,
    /// Its integration stays under way (`SyncSaid::Halfway`): nothing tries again until a look
    /// sees the operation gone.
    pub(crate) parked: bool,
}

impl SyncEnd {
    /// A sync taken back by the user (its Undo went through).
    pub(crate) fn undone() -> SyncEnd {
        SyncEnd {
            said: SyncSaid::Undone,
            resolved: Vec::new(),
            pick: None,
            both: Vec::new(),
            words: None,
            before: None,
            undo: None,
            over: None,
            again: false,
            left: None,
            parked: false,
        }
    }
}

/// The sync of one repository, by its top.
#[derive(Debug, Default)]
pub(crate) struct State {
    /// The branch and commit HEAD was on at the last look (None: not looked at yet).
    head: Option<(String, Box<str>)>,
    /// A commit was seen that is not on the remote yet: a sync runs as soon as nothing holds
    /// it.
    wanted: bool,
    running: bool,
    /// The conversation whose commit it follows: a hook that says no goes back to its agent.
    pub(crate) by: Option<String>,
    /// Each conversation at work in the repository, and the commit HEAD was on when its turn
    /// began: one whose turn ends on another made the commit (`by`).
    starts: Vec<(String, Option<Box<str>>)>,
    /// The integration of the last sync stays under way, left to the user: nothing tries again
    /// until a look sees the operation gone.
    parked: bool,
    /// What stops the sync at work, at any step (the user's Stop).
    stop: Option<CancellationToken>,
    /// Not before this (the network was down).
    after: Option<Instant>,
    /// Held by changes to followed files: not before a look sees the tree without them.
    clean_first: bool,
    /// The words of the last hook's no sent back to an agent, and how many were sent since the
    /// last push: the same no is not sent twice, nor more than `HOOK_SENDS` in a row (a hook that
    /// always says no would keep the agent going round on its own).
    hook_said: Option<String>,
    hooks_sent: u8,
}

/// The hook's noes sent back to an agent in a row at most, with no push between them.
const HOOK_SENDS: u8 = 3;

/// One of the sync's tasks at work, counted from before it is spawned until it ends
/// (`GitLocks::sync_tasks`); it holds the engine the task works with.
struct Task(Arc<Inner>);

impl Task {
    fn start(inner: &Arc<Inner>) -> Task {
        inner.git.sync_tasks.fetch_add(1, Ordering::AcqRel);
        // Shared: the task's engine, moved into it.
        Task(Arc::clone(inner))
    }
}

impl Drop for Task {
    fn drop(&mut self) {
        self.0.git.sync_tasks.fetch_sub(1, Ordering::AcqRel);
    }
}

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
            let Some(record) = note::read_note(&note).and_then(|n| n.record) else {
                return;
            };
            if record.holds(&folder).await {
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
                let Probe::Repo(s) = inner.probe_git(&folder).await else {
                    return;
                };
                let (Head::Branch(branch), Some(oid)) = (s.head, s.oid) else {
                    return;
                };
                inner.git.root_of(&folder, &s.root);
                let mut syncs = inner.git.syncs.lock();
                let st = syncs.entry(s.root).or_default();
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

    /// Starts the sync of the repository at `root` unless it is off there, one runs, an agent
    /// works in it, or it is no repository to sync by itself (a copy of a1pa's, the home
    /// folder): it then waits for the next look or the end of that turn.
    fn start_sync(self: &Arc<Self>, folder: &Path, root: &Path) {
        // One cut short is finished even once turned off: nothing is left halfway.
        let off = self.sync_off(folder) && !self.cut_short(root);
        if self.copy_at(root).is_some() || is_home(root) || off {
            return;
        }
        if self.at_work_in(root) || self.git.resolving_in(folder) {
            return;
        }
        let by = {
            let mut syncs = self.git.syncs.lock();
            let Some(st) = syncs.get_mut(root).filter(|st| st.wanted && !st.running) else {
                return;
            };
            st.running = true;
            st.wanted = false;
            // Taken: the run's own; the next commit says whose it is.
            st.by.take()
        };
        let task = Task::start(self);
        // Owned: the task keeps them.
        let (folder, root) = (folder.to_path_buf(), root.to_path_buf());
        self.rt.spawn(async move {
            let inner = &task.0;
            let end = run::run(inner, &folder, &root, by.as_deref()).await;
            // Where the repository is now (its counts, its changes), with how the sync ended:
            // not at the next look only.
            let probe = inner.probe_git(&folder).await;
            let _ = inner.events.send(crate::EngineEvent::Git {
                // Owned: the event's own, the task keeps its folder for what follows.
                folder: folder.clone(),
                update: crate::git::GitUpdate::Probe(probe),
            });
            inner.synced(&folder, &root, end);
        });
    }

    /// Where the sync of the repository at `root` notes it is under way (`<data>/syncing/<its
    /// print>`, the reference HEAD was kept under inside, once kept): a sync cut short by
    /// a1pa's closing, its integration perhaps halfway, is taken up at the next look. Absent at
    /// rest.
    pub(crate) fn sync_note(&self, root: &Path) -> PathBuf {
        // FNV-1a over the path's bytes: the same folder prints the same in any run and any build
        // (the standard hasher may change with the toolchain).
        let print = root
            .as_os_str()
            .as_encoded_bytes()
            .iter()
            .fold(0xcbf2_9ce4_8422_2325u64, |h, b| {
                (h ^ u64::from(*b)).wrapping_mul(0x0000_0100_0000_01b3)
            });
        // Allocated: the note's path, once a sync.
        self.paths
            .data
            .join("syncing")
            .join(format!("{print:016x}"))
    }

    /// Whether a sync of the repository at `root` was cut short (its note is there).
    pub(crate) fn cut_short(&self, root: &Path) -> bool {
        self.sync_note(root).exists()
    }

    /// The Stop of the sync at work in the repository at `root` (None: it ended).
    pub(super) fn sync_stop(&self, root: &Path, stop: Option<CancellationToken>) {
        // Owned: the map keys the repository.
        self.git
            .syncs
            .lock()
            .entry(root.to_path_buf())
            .or_default()
            .stop = stop;
    }

    /// Stops the sync at work in `folder`'s repository, at whatever step: what it integrated is
    /// taken back.
    pub(crate) fn stop_sync(&self, folder: &Path) {
        let root = self.git.root(folder);
        if let Some(stop) = self
            .git
            .syncs
            .lock()
            .get(&root)
            .and_then(|st| st.stop.as_ref())
        {
            stop.cancel();
        }
    }

    /// The integration left to the user in the repository at `root` is over: the line under the
    /// composers that said so goes (a sync that did nothing says no line).
    fn lifted(&self, root: &Path) {
        let ids = self.in_repo(root);
        if !ids.is_empty() {
            self.emit(crate::EngineEvent::Synced {
                ids,
                said: said_of(&Synced::default(), 0, &[]),
            });
        }
    }

    /// The conversations that work in the repository at `root`, out of the trash.
    fn in_repo(&self, root: &Path) -> Vec<String> {
        // Copied out of the list's lock: the conversations in the repository, a few.
        self.convs
            .lock()
            .iter()
            .filter(|m| m.trashed.is_none() && m.folders.iter().any(|f| near(f, root)))
            .map(|m| m.id.clone())
            .collect()
    }

    /// Tells the git panel of each folder of the repository at `root` where its sync is.
    pub(super) fn tell_syncing(&self, root: &Path, syncing: Syncing) {
        self.tell_repo(root, &crate::git::GitUpdate::Sync(syncing));
    }

    /// Tells the git panel of each folder of the repository at `root` what changed.
    pub(super) fn tell_repo(&self, root: &Path, update: &crate::git::GitUpdate) {
        for folder in self.git.folders_in(root) {
            let _ = self.events.send(crate::EngineEvent::Git {
                folder,
                // Cloned: each folder's event owns it (a step, a look, or a shared end).
                update: update.clone(),
            });
        }
    }

    /// Whether a hook's no in the repository at `root`, `words`, may go back to an agent: not
    /// the same no again, nor past `HOOK_SENDS` in a row.
    pub(crate) fn hook_goes(&self, root: &Path, words: &str) -> bool {
        self.git
            .syncs
            .lock()
            .get(root)
            .is_none_or(|st| st.hook_said.as_deref() != Some(words) && st.hooks_sent < HOOK_SENDS)
    }

    /// A hook's no in the repository at `root` went back to an agent: counted.
    pub(crate) fn hook_sent(&self, root: &Path, words: &str) {
        let mut syncs = self.git.syncs.lock();
        // Owned: the map keys the repository.
        let st = syncs.entry(root.to_path_buf()).or_default();
        // Owned: the state keeps the words past the sync, to know the same no again.
        st.hook_said = Some(words.to_string());
        st.hooks_sent += 1;
    }

    /// The last sync of the repository at `root` was taken back: nothing planned brings it back
    /// (a try after the network, a sync held by changes); the next commit does.
    pub(crate) fn sync_undone(&self, root: &Path) {
        if let Some(st) = self.git.syncs.lock().get_mut(root) {
            st.wanted = false;
            st.after = None;
            st.clean_first = false;
        }
    }

    /// Whether the user turned the sync off in the project of the conversation's folder
    /// `folder`, under the key the interfaces write it under (`Projects::of`).
    pub(super) fn sync_off(&self, folder: &Path) -> bool {
        let projects = self.projects.get();
        projects.state(projects.of(folder)).sync_off
    }

    /// Whether a conversation that works in the repository at `root` is at work.
    fn at_work_in(&self, root: &Path) -> bool {
        // Copied out of the list's lock: the ids of the conversations in it, a few.
        let ids: Vec<String> = self
            .convs
            .lock()
            .iter()
            .filter(|m| m.trashed.is_none() && m.folders.iter().any(|f| near(f, root)))
            .map(|m| m.id.clone())
            .collect();
        ids.iter().any(|id| self.at_work(id))
    }

    /// A sync of the repository at `root` ended: what it came to is told (the panel, the line in
    /// every interface), and its state settled: tried again later when the network stopped it,
    /// at once when a commit came meanwhile.
    fn synced(self: &Arc<Self>, folder: &Path, root: &Path, end: SyncEnd) {
        // Shared: the panel's event and the interfaces' line hold the same end.
        let end = Arc::new(end);
        let again = {
            let mut syncs = self.git.syncs.lock();
            // Owned: the map keys the repository.
            let st = syncs.entry(root.to_path_buf()).or_default();
            st.running = false;
            st.parked = end.parked;
            if let Some(left) = &end.left {
                // Cloned: the state keeps where HEAD was left, the outcome its own.
                st.head = Some(left.clone());
            }
            st.clean_first = end.said == SyncSaid::Changes;
            // Pushed: the hook let it through, its next no goes back to the agent again.
            if matches!(end.said, SyncSaid::Synced { pushed: true, .. }) {
                st.hook_said = None;
                st.hooks_sent = 0;
            }
            if end.again {
                st.wanted = true;
                st.after = Some(Instant::now() + AGAIN_AFTER);
            } else if st.clean_first {
                st.wanted = true;
            }
            st.wanted && st.after.is_none() && !matches!(end.said, SyncSaid::Changes)
        };
        if end.said.did_nothing() {
            self.tell_syncing(root, Syncing::Idle);
        } else {
            self.tell_synced(root, &end);
        }
        if again {
            self.start_sync(folder, root);
        }
    }

    /// Tells the panel how the sync ended, and every interface the line, under the composer of
    /// each conversation that works in the repository (a plain push says nothing there: at rest,
    /// nothing shows).
    pub(crate) fn tell_synced(&self, root: &Path, end: &Arc<SyncEnd>) {
        self.tell_syncing(root, Syncing::Done(Arc::clone(end)));
        // Every end is told, a plain push too: the interfaces take the line said before away for
        // it.
        let ids = self.in_repo(root);
        if !ids.is_empty() {
            self.emit(crate::EngineEvent::Synced {
                ids,
                // Cloned: the event's own (a few words and paths).
                said: end.said.clone(),
            });
        }
    }
}

/// Whether `root` is the user's home folder (their dotfiles kept in git): never pushed by
/// itself. Compared part by part: git writes `C:/x` where Windows writes `C:\x`.
pub fn is_home(root: &Path) -> bool {
    directories::BaseDirs::new().is_some_and(|b| crate::copies::same_place(root, b.home_dir()))
}

/// Whether `folder` lies in a repository that may sync by itself, as far as its files say with
/// no git run (the terminal, which looks at no repository): a `.git` in it or above it, short of
/// the home folder.
pub fn in_own_repo(folder: &Path) -> bool {
    folder
        .ancestors()
        .take_while(|d| !is_home(d))
        .any(|d| d.join(".git").exists())
}

/// Whether a conversation's folder `f` works in the repository at `root`: inside it, or holding
/// it.
fn near(f: &Path, root: &Path) -> bool {
    crate::copies::within(f, root).is_some() || crate::copies::within(root, f).is_some()
}

impl State {
    /// The turn of conversation `id` began with HEAD on `head`.
    fn began(&mut self, id: &str, head: Option<Box<str>>) {
        self.starts.retain(|(c, _)| c != id);
        // Owned: the state keeps it until the turn ends.
        self.starts.push((id.to_string(), head));
    }
}

/// What a sync that ended in `done` came to, said.
fn said_of(done: &Synced, resolved: usize, both: &[(String, Option<String>)]) -> SyncSaid {
    match done.held {
        Some(alpaa_git::Held::Changes) => return SyncSaid::Changes,
        Some(alpaa_git::Held::Rewritten) => return SyncSaid::Rewritten,
        Some(alpaa_git::Held::Signs) => return SyncSaid::Signs,
        Some(alpaa_git::Held::Unusual) => return SyncSaid::Unusual,
        Some(alpaa_git::Held::Markers) => return SyncSaid::Markers,
        None => {}
    }
    SyncSaid::Synced {
        integrated: done.integrated,
        pushed: done.pushed,
        published: done.published,
        resolved,
        // Owned: the line names them, past the outcome's borrow; kept both ways, or kept as the
        // side that did not delete them had them.
        both: both
            .iter()
            .filter(|(_, beside)| beside.is_some())
            .map(|(p, _)| p.clone())
            .collect(),
        kept: both
            .iter()
            .filter(|(_, beside)| beside.is_none())
            .map(|(p, _)| p.clone())
            .collect(),
    }
}

#[cfg(test)]
mod tests;
