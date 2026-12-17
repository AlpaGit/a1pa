//! The git repository of a conversation's folder: looks and quick actions run here, off the UI
//! thread, one at a time per folder; their outcome comes back as `EngineEvent::Git`.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use tokio_util::sync::CancellationToken;

pub use alpaa_git::{
    Branch, Change, ChangeKind, Diff, DiffLine, DiffMark, DiffRow, GitError, Head, Next, Op,
    Operation, Phase, Probe, Progress, Status,
};

pub use crate::commit_msg::{Draft, Failure};
use crate::{Engine, EngineEvent};

/// What changed about a folder's repository.
#[derive(Clone, Debug, PartialEq)]
pub enum GitUpdate {
    /// An action started: its outcome follows.
    Busy(Op),
    /// What the action running is doing: its phase, a line git or a hook wrote.
    Progress(Progress),
    /// A fresh look.
    Probe(Probe),
    /// An action ended, and the look after it.
    Done {
        op: Op,
        result: Result<(), GitError>,
        probe: Probe,
    },
    /// The commit message being written (`commit_msg`), with the number of the request it
    /// answers (`Engine::write_commit_message`): a later request's are higher.
    Message(u64, Draft),
    /// The conflicts being resolved (`resolve`), with the number of the request it answers
    /// (`Engine::resolve_conflicts`).
    Resolve(u64, crate::resolve::Resolving),
    /// The pull request of `branch` (None: no branch checked out), as its forge says it
    /// (`forge`), with the number of the look: a later one wins over an earlier answer.
    Pr {
        at: u64,
        branch: Option<String>,
        look: crate::forge::PrLook,
    },
    /// The pull request being written (`forge::write`), with the number of the request it
    /// answers (`Engine::write_pr`).
    PrMessage(u64, Draft),
    /// A pull request made (its look follows as `Pr`), or why not.
    PrCreated(Result<(), crate::forge::ForgeError>),
    /// What turns left heavy, and the last commit when unusual (`heavy`), when it changed.
    Weighed(crate::heavy::Weighed),
    /// A sync with no gesture at work, or how it ended (`sync`).
    Sync(crate::git_sync::Syncing),
}

/// One lock per folder: two actions on a repository never overlap. And the commit message being
/// written, and the conflicts being resolved, in each folder, to stop them.
#[derive(Default)]
pub(crate) struct GitLocks {
    locks: parking_lot::Mutex<HashMap<PathBuf, Arc<tokio::sync::Mutex<()>>>>,
    drafts: parking_lot::Mutex<HashMap<PathBuf, (u64, CancellationToken)>>,
    /// The pull request being written in each folder (`forge::write`), to stop it.
    pub(crate) pr_drafts: parking_lot::Mutex<HashMap<PathBuf, (u64, CancellationToken)>>,
    /// The conflicts being resolved, by repository (`root`): one resolution at a time in a
    /// repository, whichever of its folders asked.
    resolving: parking_lot::Mutex<HashMap<PathBuf, (u64, CancellationToken)>>,
    /// Each repository's sync with no gesture, by its top (`sync`).
    pub(crate) syncs: parking_lot::Mutex<HashMap<PathBuf, crate::git_sync::State>>,
    /// Each folder's repository top, as a look found it: a folder's actions and its
    /// repository's sync take the same lock, whichever folder of the repository asks.
    roots: parking_lot::Mutex<HashMap<PathBuf, PathBuf>>,
    /// The sync's tasks at work (a look after a turn, a sync and its look): a test waits for none
    /// before its folders go (`Engine::tests_settled`).
    pub(crate) sync_tasks: std::sync::atomic::AtomicUsize,
    /// A sync's step that a1pa closing must let end (`critical`): an integration until it is
    /// recorded, its giving up.
    critical: std::sync::atomic::AtomicUsize,
    next: AtomicU64,
}

/// A sync's step at work that a1pa closing waits for (`Inner::leave`), a few seconds at most:
/// counted while it lives.
pub(crate) struct Critical<'a>(&'a std::sync::atomic::AtomicUsize);

impl Drop for Critical<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::AcqRel);
    }
}

impl GitLocks {
    /// A sync's step that a1pa closing lets end starts: it ends with the guard.
    pub(crate) fn critical(&self) -> Critical<'_> {
        self.critical.fetch_add(1, Ordering::AcqRel);
        Critical(&self.critical)
    }

    /// Whether such a step is at work.
    pub(crate) fn in_critical(&self) -> bool {
        self.critical.load(Ordering::Acquire) > 0
    }

    /// The repository `folder` is in, as a look found it (the folder itself, until one did).
    pub(crate) fn root(&self, folder: &Path) -> PathBuf {
        // Owned: the maps key the repository past the call.
        self.roots
            .lock()
            .get(folder)
            .cloned()
            .unwrap_or_else(|| folder.to_path_buf())
    }

    /// The folders a look found in the repository at `root` (`root` itself among them when a
    /// look found none): what the git panel of each shows of the repository's sync.
    pub(crate) fn folders_in(&self, root: &Path) -> Vec<PathBuf> {
        // Copied out of the lock: a few folders, once an update.
        let mut folders: Vec<PathBuf> = self
            .roots
            .lock()
            .iter()
            .filter(|(_, r)| r.as_path() == root)
            .map(|(f, _)| f.clone())
            .collect();
        if folders.is_empty() {
            folders.push(root.to_path_buf());
        }
        folders
    }

    pub(crate) fn of(&self, folder: &Path) -> Arc<tokio::sync::Mutex<()>> {
        let key = self.root(folder);
        // Shared: whoever takes the lock holds the same one.
        Arc::clone(self.locks.lock().entry(key).or_default())
    }

    /// `folder` is in the repository at `root`.
    pub(crate) fn root_of(&self, folder: &Path, root: &Path) {
        let mut roots = self.roots.lock();
        if roots.get(folder).is_none_or(|r| r != root) {
            // Owned: the map keeps both.
            roots.insert(folder.to_path_buf(), root.to_path_buf());
        }
    }

    /// Whether a look found `folder`'s repository already.
    pub(crate) fn knows(&self, folder: &Path) -> bool {
        self.roots.lock().contains_key(folder)
    }

    /// A commit message starts being written in `folder`: the one before stops. Answers its
    /// number, for `end_draft`.
    pub(crate) fn start_draft(&self, folder: &Path, stop: CancellationToken) -> u64 {
        let at = self.next.fetch_add(1, Ordering::Relaxed);
        if let Some((_, old)) = self.drafts.lock().insert(folder.to_path_buf(), (at, stop)) {
            old.cancel();
        }
        at
    }

    /// A pull request starts being written in `folder`: the one before stops. Answers its
    /// number.
    pub(crate) fn start_pr(&self, folder: &Path, stop: CancellationToken) -> u64 {
        let at = self.next.fetch_add(1, Ordering::Relaxed);
        // Owned: the map keys the folder past this call.
        if let Some((_, old)) = self
            .pr_drafts
            .lock()
            .insert(folder.to_path_buf(), (at, stop))
        {
            old.cancel();
        }
        at
    }

    /// Stops the pull request being written in `folder`.
    pub(crate) fn stop_pr(&self, folder: &Path) {
        if let Some((_, old)) = self.pr_drafts.lock().remove(folder) {
            old.cancel();
        }
    }

    /// Pull request `at` written: forgotten, unless another one took its place.
    pub(crate) fn end_pr(&self, folder: &Path, at: u64) {
        let mut drafts = self.pr_drafts.lock();
        if drafts.get(folder).is_some_and(|(n, _)| *n == at) {
            drafts.remove(folder);
        }
    }

    /// Stops the commit message being written in `folder`.
    pub(crate) fn stop_draft(&self, folder: &Path) {
        if let Some((_, old)) = self.drafts.lock().remove(folder) {
            old.cancel();
        }
    }

    /// Draft `at` ended: forgotten, unless another one took its place.
    pub(crate) fn end_draft(&self, folder: &Path, at: u64) {
        let mut drafts = self.drafts.lock();
        if drafts.get(folder).is_some_and(|(n, _)| *n == at) {
            drafts.remove(folder);
        }
    }

    /// Conflicts start being resolved in `folder`'s repository: the resolution before stops.
    /// Answers it, for `end_resolving`: its number, and the repository it is keyed under now (a
    /// look may find the folder in another repository meanwhile, one made inside it).
    pub(crate) fn start_resolving(&self, folder: &Path, stop: CancellationToken) -> Resolution {
        let at = self.next.fetch_add(1, Ordering::Relaxed);
        let key = self.root(folder);
        // Cloned: the map and the resolution each keep the repository's path.
        if let Some((_, old)) = self.resolving.lock().insert(key.clone(), (at, stop)) {
            old.cancel();
        }
        Resolution { key, at }
    }

    /// Whether conflicts are being resolved in `folder`'s repository (the panel's resolution,
    /// from any of its folders, or a sync's).
    pub(crate) fn resolving_in(&self, folder: &Path) -> bool {
        let key = self.root(folder);
        self.resolving.lock().contains_key(&key)
    }

    /// Stops the resolution running in `folder`'s repository.
    pub(crate) fn stop_resolving(&self, folder: &Path) {
        let key = self.root(folder);
        if let Some((_, old)) = self.resolving.lock().remove(&key) {
            old.cancel();
        }
    }

    /// Resolution `r` ended: forgotten under the key it started with, unless another one took
    /// its place.
    pub(crate) fn end_resolving(&self, r: &Resolution) {
        let mut resolving = self.resolving.lock();
        if resolving.get(&r.key).is_some_and(|(n, _)| *n == r.at) {
            resolving.remove(&r.key);
        }
    }
}

/// A resolution at work: the repository it is keyed under, and its number.
pub(crate) struct Resolution {
    key: PathBuf,
    pub(crate) at: u64,
}

impl Engine {
    /// Looks at a folder's repository (`op` None), or runs a quick action and looks after it. A
    /// look asked while an action runs is skipped: the action's own look follows.
    pub fn git(&self, folder: PathBuf, op: Option<Op>) {
        self.git_by(folder, op, None);
    }

    /// The same, for conversation `by` (the git panel's): a commit it makes is synced for it,
    /// and a hook that then says no goes back to its agent.
    pub fn git_by(&self, folder: PathBuf, op: Option<Op>, by: Option<String>) {
        self.git_in(folder, op, by, None);
    }

    /// Runs an outcome's action in `folder`, reporting it also to the panel that offered it.
    /// A copy's integration outcome belongs to its main repository, including Undo and Push.
    pub fn git_from(&self, folder: PathBuf, op: Op, by: Option<String>, panel: PathBuf) {
        self.git_in(folder, Some(op), by, Some(panel));
    }

    fn git_in(&self, folder: PathBuf, op: Option<Op>, by: Option<String>, panel: Option<PathBuf>) {
        // Shared with the task that runs git off the calling interface's thread.
        let inner = Arc::clone(&self.inner);
        self.inner.rt.spawn(async move {
            let lock = inner.git.of(&folder);
            let send = |update: GitUpdate| {
                if let Some(panel) = panel.as_ref().filter(|p| *p != &folder)
                    && matches!(update, GitUpdate::Busy(_) | GitUpdate::Progress(_))
                {
                    let _ = inner.events.send(EngineEvent::Git {
                        // Owned: the second panel's event outlives this callback.
                        folder: panel.clone(),
                        // Copied: both panels show the same action and its progress.
                        update: update.clone(),
                    });
                }
                let _ = inner.events.send(EngineEvent::Git {
                    folder: folder.clone(),
                    update,
                });
            };
            match op {
                None => {
                    let Ok(guard) = lock.try_lock() else { return };
                    let probe = inner.probe_git(&folder).await;
                    // Cloned: the panel keeps one, the sync reads the other.
                    send(GitUpdate::Probe(probe.clone()));
                    drop(guard);
                    // A commit seen since the last look: synced (`sync`).
                    inner.sync_seen(&folder, &probe);
                    // What lies about in it, now and then (`heavy::EVERY`).
                    inner.weigh(&folder, false);
                }
                Some(op) => {
                    let mut guard = Some(lock.lock().await);
                    send(GitUpdate::Busy(op.clone()));
                    let live = |p: Progress| send(GitUpdate::Progress(p));
                    let mut integrated = None;
                    // A copy's work goes into its base branch only, never into another one the
                    // user moved its repository to since.
                    let result = match (&op, inner.copy_at_folder(&folder)) {
                        (Op::Integrate, Some(copy)) => {
                            // The main repository has its own lock. Its resolver releases that
                            // lock while asking a model, so the copy's lock goes too.
                            drop(guard.take());
                            inner
                                .integrate_copy(&folder, &copy, by.as_deref())
                                .await
                                .map(|requested| integrated = requested)
                        }
                        // Noted under way as a sync is, should it integrate again.
                        (Op::Unsync(done), _) => inner.undo_sync(&folder, done, &live).await,
                        _ => alpaa_git::act_live(&folder, &op, &live).await,
                    };
                    if let Err(e) = &result {
                        tracing::debug!("git {op:?} in {}: {e}", folder.display());
                    }
                    let probe = inner.probe_git(&folder).await;
                    // A copy integrated: tidied if the setting says so (it follows nothing, so
                    // it is in step with nothing to pull or push).
                    if op == Op::Integrate
                        && result.is_ok()
                        && let Probe::Repo(s) = &probe
                        && let Some(copy) = inner.copy_at(&s.root)
                        && let Some(requested) = integrated
                    {
                        inner.tidy_copy(copy.path, true, Some(requested));
                    }
                    // Put aside: once its Undo has had its time, it goes on to the system's
                    // trash. Any action of the user's: the repository weighed again.
                    if let (Op::SetAside { path, stamp }, Ok(())) = (&op, &result) {
                        // Owned: the wait keeps the path.
                        inner.trash_later(&folder, path.clone(), *stamp);
                    }
                    let asked = op != Op::Fetch;
                    // A commit of the panel's is synced for its conversation; an Undo of a sync
                    // that went through is said like its sync.
                    let undone = matches!(op, Op::Unsync(_)) && result.is_ok();
                    if let (Some(by), Probe::Repo(s), Op::Commit(_) | Op::CommitPush(_)) =
                        (by, &probe, &op)
                    {
                        // Owned: the map keys the repository.
                        let mut syncs = inner.git.syncs.lock();
                        syncs.entry(s.root.clone()).or_default().by = Some(by);
                    }
                    // Cloned: the panel keeps one, the sync reads the other.
                    let seen = probe.clone();
                    if let Some(panel) = panel.as_ref().filter(|p| *p != &folder) {
                        let probe = inner.probe_git(panel).await;
                        let _ = inner.events.send(EngineEvent::Git {
                            // Owned: the second panel's result outlives this task.
                            folder: panel.clone(),
                            update: GitUpdate::Done {
                                // Copied: both panels own their action's outcome.
                                op: op.clone(),
                                result: result.clone(),
                                probe,
                            },
                        });
                    }
                    send(GitUpdate::Done { op, result, probe });
                    drop(guard);
                    if undone {
                        let root = inner.git.root(&folder);
                        inner.sync_undone(&root);
                        let end = std::sync::Arc::new(crate::git_sync::SyncEnd::undone());
                        inner.tell_synced(&root, &end);
                        if let Some(panel) = panel.as_ref().filter(|p| *p != &folder) {
                            inner.tell_synced(&inner.git.root(panel), &end);
                        }
                    }
                    inner.sync_seen(&folder, &seen);
                    if asked {
                        inner.weigh(&folder, true);
                    }
                }
            }
        });
    }

    /// The lines a changed file adds and removes, as `git diff` shows them
    /// (`alpaa_git::file_diff`), read off the UI thread and made ready to draw: a tab is four
    /// columns, a line past `DIFF_LINE_MOST` characters cut. `root` is the repository's top.
    pub fn git_diff(
        &self,
        root: PathBuf,
        change: Change,
    ) -> impl std::future::Future<Output = Result<Diff, GitError>> + Send + 'static {
        let (mut tx, rx) = tokio::sync::oneshot::channel();
        self.inner.rt.spawn(async move {
            // Nobody waits any more (another file shown, the page left): git stops with it.
            let mut diff = tokio::select! {
                d = alpaa_git::file_diff(&root, &change) => d,
                _ = tx.closed() => return,
            };
            if let Ok(diff) = &mut diff {
                drawable(diff);
            }
            let _ = tx.send(diff);
        });
        // An engine that stops meanwhile reads nothing more: the window closes with it, and
        // nothing is said.
        async move {
            rx.await
                .unwrap_or_else(|_| Err(GitError::Failed(String::new())))
        }
    }

    /// The lines of `path` as it stands against the commit `rev` (a file a model resolved,
    /// against the side it was resolved from), read and made ready as `git_diff` does.
    pub fn git_diff_against(
        &self,
        root: PathBuf,
        rev: String,
        path: String,
    ) -> impl std::future::Future<Output = Result<Diff, GitError>> + Send + 'static {
        let (mut tx, rx) = tokio::sync::oneshot::channel();
        self.inner.rt.spawn(async move {
            // Nobody waits any more: git stops with it.
            let mut diff = tokio::select! {
                d = alpaa_git::diff_against(&root, &rev, &path) => d,
                _ = tx.closed() => return,
            };
            if let Ok(diff) = &mut diff {
                drawable(diff);
            }
            let _ = tx.send(diff);
        });
        // An engine that stops meanwhile reads nothing more: the window closes with it, and
        // nothing is said.
        async move {
            rx.await
                .unwrap_or_else(|_| Err(GitError::Failed(String::new())))
        }
    }

    /// Ties a conversation to one more folder, after the others (a folder it has already stays
    /// where it is).
    pub fn add_folder(&self, id: &str, folder: PathBuf) {
        // Its long form, as git names it (`long_path`).
        let folder = crate::long_path::long(&folder);
        self.inner.convs.lock().update(id, |m| {
            if !m.folders.contains(&folder) {
                m.folders.push(folder);
            }
        });
        self.inner.emit_conversations();
        // Its TEMP markers, for every front end (`unfinished`).
        self.look_unfinished(id);
    }

    /// Unties a conversation from a folder; the folder itself is left as it is.
    pub fn remove_folder(&self, id: &str, folder: &Path) {
        // Named as it was kept (`add_folder`).
        let folder = crate::long_path::long(folder);
        let folder = folder.as_path();
        self.inner
            .convs
            .lock()
            .update(id, |m| m.folders.retain(|f| f != folder));
        self.inner.emit_conversations();
    }

    /// A conversation's folders, all at once and in this order (an undo puts them back); a
    /// folder given twice is kept once.
    pub fn set_folders(&self, id: &str, folders: Vec<PathBuf>) {
        let mut unique: Vec<PathBuf> = Vec::with_capacity(folders.len());
        for f in folders {
            // Its long form, as git names it (`long_path`).
            let f = crate::long_path::long(&f);
            if !unique.contains(&f) {
                unique.push(f);
            }
        }
        self.inner.convs.lock().update(id, |m| m.folders = unique);
        self.inner.emit_conversations();
        // A folder new to it: its TEMP markers, for every front end (`unfinished`).
        self.look_unfinished(id);
    }
}

/// The characters of a diff's line drawn at most: a real line of code is far shorter, and a
/// minified file's single line is not laid out whole (it scrolls sideways up to here).
pub const DIFF_LINE_MOST: usize = 2000;

/// A diff's lines made ready to draw, in place: a tab is four columns, as an editor draws it (a
/// font draws none), a line too long is cut.
fn drawable(diff: &mut Diff) {
    for row in &mut diff.rows {
        let DiffRow::Line(line) = row else { continue };
        // A new string only for a line that has a tab.
        if line.text.contains('\t') {
            line.text = line.text.replace('\t', "    ");
        }
        // Cut in place, marked: no copy of a line kept whole.
        if let Some((at, _)) = line.text.char_indices().nth(DIFF_LINE_MOST) {
            line.text.truncate(at);
            line.text.push('\u{2026}');
        }
    }
}

impl From<DiffMark> for crate::changes::Mark {
    fn from(mark: DiffMark) -> Self {
        match mark {
            DiffMark::Added => crate::changes::Mark::Added,
            DiffMark::Removed => crate::changes::Mark::Removed,
            DiffMark::Kept => crate::changes::Mark::Kept,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Options;

    /// A diff drawn: a tab is four columns, a very long line is cut and says so; the rest is as
    /// git wrote it.
    #[test]
    fn a_diff_is_made_ready_to_draw() {
        let line = |text: &str| {
            DiffRow::Line(DiffLine {
                mark: DiffMark::Added,
                old: None,
                new: Some(1),
                text: text.into(),
            })
        };
        let long = "y".repeat(DIFF_LINE_MOST + 10);
        let mut diff = Diff {
            rows: vec![
                DiffRow::Hunk("@@ -0,0 +1,3 @@".into()),
                line("\tfn a() {}"),
                line(&long),
                line("plain"),
            ],
            ..Diff::default()
        };
        drawable(&mut diff);
        let texts: Vec<&str> = diff
            .rows
            .iter()
            .filter_map(|r| match r {
                DiffRow::Line(l) => Some(l.text.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(texts[0], "    fn a() {}");
        assert_eq!(texts[1].chars().count(), DIFF_LINE_MOST + 1);
        assert!(texts[1].ends_with('\u{2026}'));
        assert_eq!(texts[2], "plain");
    }
    use crate::config::Paths;

    /// A resolution ends under the repository it started in, even when a look found its folder
    /// in another meanwhile (one made inside it): the first repository is never left resolving,
    /// which would hold its sync for good.
    #[test]
    fn a_resolution_ends_where_it_started() {
        let locks = GitLocks::default();
        let (folder, first, inner) = (
            Path::new("D:/r/app"),
            Path::new("D:/r"),
            Path::new("D:/r/app"),
        );
        locks.root_of(folder, first);
        let r = locks.start_resolving(folder, CancellationToken::new());
        assert!(locks.resolving_in(first));
        locks.root_of(folder, inner);
        locks.end_resolving(&r);
        assert!(!locks.resolving_in(first));
    }

    #[test]
    fn folders_are_added_once_removed_and_carried_over() {
        let dir = tempfile::tempdir().expect("tempdir");
        let (engine, _events) = Engine::start(Options {
            paths: Paths::in_dir(dir.path()),
            factory: Arc::new(|_: &crate::config::ConnectorConfig, _: &crate::Build| None),
            pricer: Arc::new(|_: &alpaa_core::Pick, _: &alpaa_core::Usage| 0),
        })
        .expect("engine");
        let folders = |id: &str| -> Vec<PathBuf> {
            engine
                .conversations()
                .into_iter()
                .find(|m| m.id == id)
                .map(|m| m.folders)
                .unwrap_or_default()
        };
        let paths = |v: &[&str]| v.iter().map(PathBuf::from).collect::<Vec<_>>();

        let a = engine.create();
        assert!(a.folders.is_empty());
        engine.add_folder(&a.id, "D:/one".into());
        engine.add_folder(&a.id, "D:/two".into());
        engine.add_folder(&a.id, "D:/one".into());
        assert_eq!(folders(&a.id), paths(&["D:/one", "D:/two"]));

        // A new conversation started from this one works in the same folders.
        let b = engine.create_in(folders(&a.id));
        assert_eq!(folders(&b.id), paths(&["D:/one", "D:/two"]));

        engine.remove_folder(&a.id, Path::new("D:/one"));
        assert_eq!(folders(&a.id), paths(&["D:/two"]));
        assert_eq!(folders(&b.id), paths(&["D:/one", "D:/two"]));

        // An undo puts the list back as it was, in its order.
        engine.set_folders(&a.id, paths(&["D:/one", "D:/two", "D:/one"]));
        assert_eq!(folders(&a.id), paths(&["D:/one", "D:/two"]));
    }
}
