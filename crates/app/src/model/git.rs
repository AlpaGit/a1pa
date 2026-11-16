//! The repositories of the conversations' folders, as the git panel shows them.

use std::path::PathBuf;

use alpaa_engine::forge::{ForgeError, PrLook};
use alpaa_engine::git::{Draft, GitError, GitUpdate, Op, Phase, Probe, Progress};
use alpaa_engine::git_sync::{SyncEnd, Syncing};
use alpaa_engine::resolve::Resolving;
use gpui::Context;

use super::{Change, Model};

/// A folder's repository, as the git panel shows it.
#[derive(Clone, Debug, Default)]
pub struct Repo {
    /// None: not looked at yet.
    pub probe: Option<Probe>,
    /// The action running.
    pub busy: Option<Op>,
    /// What it is doing, and the last line git or a hook wrote, while it runs.
    pub phase: Option<Phase>,
    pub said: Option<String>,
    /// The last action's failure, in git's words, until the next action.
    pub error: Option<GitError>,
    /// The last action the user ran that ended (its outcome is `error`).
    pub last: Option<Op>,
    /// The commit message a model writes or wrote last, until the next one is asked, and the
    /// number of its request: what an earlier one still says is dropped.
    pub draft: Option<Draft>,
    pub draft_at: Option<u64>,
    /// How many looks came (a fresh probe, alone or after an action): a view read at one reads
    /// again at the next (a file's diff, while an agent writes it).
    pub looks: u64,
    /// The conflicts a model resolves, or how that ended (until the next action), and the number
    /// of its request: what an earlier one still says is dropped.
    pub resolve: Option<Resolving>,
    pub resolve_at: Option<u64>,
    /// How earlier resolutions here ended, whose Undo still holds (one went on and stopped
    /// again on the next commit, then another resolved that): an Undo that goes through brings
    /// the one before it back.
    pub earlier: Vec<Resolving>,
    /// When the last Undo of a resolution here was refused: the window says it when the panel
    /// is closed.
    pub refused_at: Option<std::time::Instant>,
    /// The branch's pull request, as its forge last said it (None: not asked yet), the branch
    /// it is about (drawn only while that branch is checked out), and the number of that look.
    pub pr: Option<PrLook>,
    pub pr_branch: Option<String>,
    pub pr_at: u64,
    /// The pull request being written or written last, and the number of its request.
    pub pr_draft: Option<Draft>,
    pub pr_draft_at: Option<u64>,
    /// A pull request being made, and why the last one was not.
    pub pr_creating: bool,
    pub pr_error: Option<ForgeError>,
    /// What turns left heavy in it, and its last commit when unusual, as last weighed (None:
    /// not yet).
    pub weighed: Option<alpaa_engine::heavy::Weighed>,
    /// The sync with no gesture at work (its step), and how the last one that did anything
    /// ended (until the next action of the user's, or until it is dismissed; shared with the
    /// engine's event).
    pub syncing: Option<Syncing>,
    pub synced: Option<std::sync::Arc<SyncEnd>>,
}

impl Model {
    /// The folders the conversation shown works in.
    pub fn folders(&self) -> Vec<PathBuf> {
        self.folders_in(self.current.as_deref())
    }

    /// The folders conversation `id` (a pane's) works in.
    pub fn folders_in(&self, id: Option<&str>) -> Vec<PathBuf> {
        // Copied: the caller keeps them past the borrow of the list.
        id.and_then(|id| self.meta(id))
            .map(|m| m.folders.clone())
            .unwrap_or_default()
    }

    /// The folder of the conversation shown that the git panel shows: the one picked last, as
    /// long as the conversation still has it, else its first. A copy may also inspect its main
    /// repository here, without adding that repository to the agent's working folders.
    pub fn folder(&self) -> Option<PathBuf> {
        let folders = self.folders();
        self.current
            .as_ref()
            .and_then(|id| self.git_focus.get(id))
            .filter(|f| {
                folders.contains(f)
                    || self
                        .current
                        .as_deref()
                        .and_then(|id| self.meta(id))
                        .and_then(|m| m.in_copy())
                        .is_some_and(|copy| &copy.repo == *f)
            })
            .cloned()
            .or_else(|| folders.into_iter().next())
    }

    /// Shows another folder of the conversation in the git panel (and the title bar).
    pub fn focus_folder(&mut self, folder: PathBuf, cx: &mut Context<Model>) {
        if let Some(id) = self.current.clone() {
            self.git_focus.insert(id, folder.clone());
            cx.emit(Change::Git(folder));
            cx.notify();
        }
    }

    /// The repository of the folder shown, as of the last look.
    pub fn repo(&self) -> Option<&Repo> {
        self.folder().and_then(|f| self.repos.get(&f))
    }

    /// The other view-only repository of the shown copy, and whether it is the main one.
    /// Returning uses a folder already linked to the conversation, including a subfolder.
    pub fn copy_repository_target(&self) -> Option<(&std::path::Path, bool)> {
        let meta = self.current.as_deref().and_then(|id| self.meta(id))?;
        let copy = meta.in_copy()?;
        if self.folder().as_deref() == Some(copy.repo.as_path()) {
            let own = meta
                .folders
                .iter()
                .find(|folder| folder.starts_with(&copy.path))?;
            Some((own.as_path(), false))
        } else {
            Some((copy.repo.as_path(), true))
        }
    }

    /// Runs a git action in the folder shown, shown as running at once (AGENTS.md §3: a state
    /// within 100 ms), before the engine even takes the folder's lock.
    pub fn git_run(&mut self, op: Op, cx: &mut Context<Model>) {
        let Some(folder) = self.folder() else { return };
        self.git_run_at(folder, op, cx);
    }

    /// An outcome shown in a copy's panel acts on its main repository, while the action's
    /// state and outcome remain visible in the panel that offered it.
    pub fn git_run_at(&mut self, target: PathBuf, op: Op, cx: &mut Context<Model>) {
        let Some(folder) = self.folder() else { return };
        let repo = self.repos.entry(folder.clone()).or_default();
        repo.busy = Some(op.clone());
        repo.error = None;
        // The conversation's id, copied for the engine: a commit is synced for it.
        self.engine
            .git_from(target, op, self.current.clone(), folder.clone());
        cx.emit(Change::Git(folder));
        cx.notify();
    }

    /// A quick model writes the commit message of the folder shown, shown as asked at once
    /// (AGENTS.md §3: a state within 100 ms).
    pub fn write_commit_message(&mut self, cx: &mut Context<Model>) {
        let Some(folder) = self.folder() else { return };
        // The conversation's id, copied for the engine's task (a short string).
        let at = self
            .engine
            .write_commit_message(folder.clone(), self.current.clone());
        let repo = self.repos.entry(folder.clone()).or_default();
        repo.draft = Some(Draft::Asked { model: None });
        repo.draft_at = Some(at);
        cx.emit(Change::Git(folder));
        cx.notify();
    }

    /// Stops the commit message being written in the folder shown; what streamed stays.
    pub fn stop_commit_message(&mut self, cx: &mut Context<Model>) {
        let Some(folder) = self.folder() else { return };
        self.engine.stop_commit_message(&folder);
        if let Some(repo) = self.repos.get_mut(&folder)
            && repo.draft.as_ref().is_some_and(writing)
        {
            repo.draft = Some(Draft::Stopped);
        }
        cx.emit(Change::Git(folder));
        cx.notify();
    }

    /// Asks the forge of the folder shown for its branch's pull request (the network).
    pub fn forge_look(&mut self) {
        if let Some(folder) = self.folder() {
            self.engine.forge_look(folder);
        }
    }

    /// A quick model writes the pull request of the folder shown, shown as asked at once.
    pub fn write_pr(&mut self, cx: &mut Context<Model>) {
        let Some(folder) = self.folder() else { return };
        // The conversation's id, copied for the engine's task (a short string).
        let at = self.engine.write_pr(folder.clone(), self.current.clone());
        let repo = self.repos.entry(folder.clone()).or_default();
        repo.pr_draft = Some(Draft::Asked { model: None });
        repo.pr_draft_at = Some(at);
        repo.pr_error = None;
        cx.emit(Change::Git(folder));
        cx.notify();
    }

    /// Stops the pull request being written in the folder shown; what streamed stays.
    pub fn stop_pr(&mut self, cx: &mut Context<Model>) {
        let Some(folder) = self.folder() else { return };
        self.engine.stop_pr_message(&folder);
        if let Some(repo) = self.repos.get_mut(&folder)
            && repo.pr_draft.as_ref().is_some_and(writing)
        {
            repo.pr_draft = Some(Draft::Stopped);
        }
        cx.emit(Change::Git(folder));
        cx.notify();
    }

    /// Makes the pull request of the folder shown from `text`, its first line the title.
    pub fn create_pr(&mut self, text: String, cx: &mut Context<Model>) {
        let Some(folder) = self.folder() else { return };
        self.engine.stop_pr_message(&folder);
        let repo = self.repos.entry(folder.clone()).or_default();
        repo.pr_creating = true;
        repo.pr_error = None;
        self.engine.create_pr(folder.clone(), text);
        cx.emit(Change::Git(folder));
        cx.notify();
    }

    /// The pull request's field closed: what it said and why it failed go.
    pub fn close_pr(&mut self, cx: &mut Context<Model>) {
        let Some(folder) = self.folder() else { return };
        self.engine.stop_pr_message(&folder);
        if let Some(repo) = self.repos.get_mut(&folder) {
            repo.pr_draft = None;
            repo.pr_error = None;
        }
        cx.emit(Change::Git(folder));
        cx.notify();
    }

    /// A model resolves the conflicts of the folder shown, shown as asked at once (AGENTS.md §3:
    /// a state within 100 ms); nothing goes in the conversation.
    pub fn resolve_conflicts(&mut self, cx: &mut Context<Model>) {
        let Some(folder) = self.folder() else { return };
        // The conversation's id, copied for the engine's task (a short string).
        let at = self
            .engine
            .resolve_conflicts(folder.clone(), self.current.clone());
        let repo = self.repos.entry(folder.clone()).or_default();
        // How the one before ended stays reachable while its Undo holds.
        if let Some(done @ Resolving::Done(_)) = repo.resolve.take() {
            repo.earlier.push(done);
        }
        repo.resolve = Some(Resolving::Asked);
        repo.resolve_at = Some(at);
        repo.error = None;
        cx.emit(Change::Git(folder));
        cx.notify();
    }

    /// Stops the resolution running in the folder shown: what is resolved stays.
    pub fn stop_resolving(&mut self, cx: &mut Context<Model>) {
        if let Some(folder) = self.folder() {
            self.engine.stop_resolving(&folder);
            cx.notify();
        }
    }

    /// The user read how the last resolution ended: it goes.
    pub fn clear_resolved(&mut self, cx: &mut Context<Model>) {
        if let Some(folder) = self.folder()
            && let Some(repo) = self.repos.get_mut(&folder)
            && repo.resolve.as_ref().is_some_and(|r| !resolving(r))
        {
            repo.resolve = None;
            repo.earlier.clear();
            cx.emit(Change::Git(folder));
            cx.notify();
        }
    }

    /// The user read how the last sync ended: it goes.
    pub fn clear_synced(&mut self, cx: &mut Context<Model>) {
        if let Some(folder) = self.folder()
            && let Some(repo) = self.repos.get_mut(&folder)
            && repo.synced.is_some()
        {
            repo.synced = None;
            cx.emit(Change::Git(folder));
            cx.notify();
        }
    }

    /// Whether the sync after each commit is on in the project of `folder` (on unless the user
    /// turned it off).
    pub fn sync_on(&self, folder: &std::path::Path) -> bool {
        !self.projects.state(self.projects.of(folder)).sync_off
    }

    /// Turns the sync after each commit on or off in the project of `folder`.
    pub fn set_sync(&mut self, folder: &std::path::Path, on: bool, cx: &mut Context<Model>) {
        // Owned: the engine keeps the key.
        let key = self.projects.of(folder).to_path_buf();
        let state = alpaa_engine::projects::ProjectState {
            sync_off: !on,
            ..self.projects.state(&key)
        };
        self.engine.set_project(&key, state);
        cx.notify();
    }

    /// The user read the last git failure: it goes.
    pub fn clear_git_error(&mut self, cx: &mut Context<Model>) {
        if let Some(folder) = self.folder()
            && let Some(repo) = self.repos.get_mut(&folder)
        {
            repo.error = None;
            cx.emit(Change::Git(folder));
            cx.notify();
        }
    }

    /// An entry put aside in the folder shown: its row goes at once (the next weighing says the
    /// same; an Undo brings it back with the weighing after it).
    pub fn forget_heavy(&mut self, path: &str, cx: &mut Context<Model>) {
        let Some(folder) = self.folder() else { return };
        if let Some(w) = self.repos.get_mut(&folder).and_then(|r| r.weighed.as_mut()) {
            w.rows.retain(|l| l.heavy.path != path);
        }
        cx.emit(Change::Git(folder));
        cx.notify();
    }

    /// What the engine says of a folder's repository.
    pub(super) fn git_update(&mut self, folder: PathBuf, update: GitUpdate) -> Change {
        // Only a look at the outcome's actual target can clear its copy's Halfway line. A
        // clean copy says nothing about a merge still in progress in its main repository.
        let target_clear = matches!(&update,
            GitUpdate::Probe(Probe::Repo(status))
            | GitUpdate::Done { probe: Probe::Repo(status), .. } if status.operation.is_none());
        if target_clear {
            for repo in self.repos.values_mut() {
                if repo.synced.as_ref().is_some_and(|end| {
                    end.said == alpaa_engine::git_sync::SyncSaid::Halfway
                        && end.folder.as_ref() == Some(&folder)
                }) {
                    repo.synced = None;
                }
            }
        }
        let repo = self.repos.entry(folder.clone()).or_default();
        match update {
            // A fetch runs in the background now and then: it neither clears nor
            // raises an error (offline, it just finds nothing new).
            // The user's own action stays shown while a background fetch runs ahead
            // of it.
            GitUpdate::Busy(op) => {
                if op != Op::Fetch {
                    // A new action of the user's: how the last resolution ended was read. Its own
                    // Undo keeps it until it went through: refused (a branch moved since), it
                    // is tried again from there.
                    if !matches!(op, Op::Restore(_))
                        && repo.resolve.as_ref().is_some_and(|r| !resolving(r))
                    {
                        repo.resolve = None;
                        repo.earlier.clear();
                    }
                    repo.error = None;
                    // How the last sync ended was read; its own Undo, push or pull keeps it until
                    // it went through, a look again keeps it too.
                    if !matches!(
                        op,
                        Op::Unsync(_) | Op::PushOver(_) | Op::Push | Op::Pull | Op::Refresh
                    ) {
                        repo.synced = None;
                    }
                    repo.busy = Some(op);
                    repo.phase = None;
                    repo.said = None;
                } else if repo.busy.is_none() {
                    repo.busy = Some(op);
                }
            }
            // A background fetch tells nothing of the kind: only the user's action does.
            GitUpdate::Progress(Progress::Phase(p)) => repo.phase = Some(p),
            GitUpdate::Progress(Progress::Line(line)) => repo.said = Some(line),
            GitUpdate::Probe(probe) => {
                // An integration a sync left to the user, finished or given up since: its line
                // goes.
                let over = matches!(&probe, Probe::Repo(st) if st.operation.is_none());
                if over
                    && repo.synced.as_ref().is_some_and(|e| {
                        e.said == alpaa_engine::git_sync::SyncSaid::Halfway
                            && e.folder.as_ref().is_none_or(|target| target == &folder)
                    })
                {
                    repo.synced = None;
                }
                repo.probe = Some(probe);
                repo.looks += 1;
            }
            GitUpdate::Done { op, result, probe } => {
                if repo.busy.as_ref() == Some(&op) {
                    repo.busy = None;
                    repo.phase = None;
                    repo.said = None;
                }
                if op != Op::Fetch {
                    // Taken back: how the resolution ended has nothing left to offer, and the one
                    // before it (if any) can be taken back in turn. Refused: said.
                    if matches!(op, Op::Restore(_)) {
                        if result.is_err() {
                            repo.refused_at = Some(std::time::Instant::now());
                        } else if repo.resolve.as_ref().is_some_and(|r| !resolving(r)) {
                            repo.resolve = repo.earlier.pop();
                        }
                    }
                    // A sync's Undo, push over it, or the push or pull its line offered, gone
                    // through: its outcome has nothing left to offer.
                    if matches!(op, Op::Unsync(_) | Op::PushOver(_) | Op::Push | Op::Pull)
                        && result.is_ok()
                    {
                        repo.synced = None;
                    }
                    // The copy's explicit Stop is already said by its sync outcome.
                    repo.error = result
                        .err()
                        .filter(|error| op != Op::Integrate || *error != GitError::Stopped);
                    repo.last = Some(op);
                }
                repo.probe = Some(probe);
                repo.looks += 1;
            }
            // A message stopped here stays stopped: what was on its way is dropped.
            // An earlier request's late word (its stop, once replaced) is no word on this one.
            GitUpdate::Message(at, _) if repo.draft_at.is_some_and(|now| at < now) => {}
            GitUpdate::Message(at, d) => {
                repo.draft_at = Some(at);
                if repo.draft != Some(Draft::Stopped) || matches!(d, Draft::Asked { .. }) {
                    repo.draft = Some(d);
                }
            }
            // An earlier resolution's late word is no word on this one.
            GitUpdate::Resolve(at, _) if repo.resolve_at.is_some_and(|now| at < now) => {}
            GitUpdate::Resolve(at, r) => {
                repo.resolve_at = Some(at);
                repo.resolve = Some(r);
            }
            // A look started earlier and answered later says nothing new.
            GitUpdate::Pr { at, .. } if at < repo.pr_at => {}
            GitUpdate::Pr { at, branch, look } => {
                repo.pr_at = at;
                // Offline, or the forge slow or garbled: what it said last of this branch stays
                // (only what needs the user, its CLI missing or signed out, takes its place).
                let passing = matches!(
                    look,
                    PrLook::Error(
                        _,
                        ForgeError::Failed(_) | ForgeError::TooLong | ForgeError::Unreadable
                    )
                );
                let known = matches!(repo.pr, Some(PrLook::Pr(..) | PrLook::None(_)))
                    && repo.pr_branch == branch;
                if !(passing && known) {
                    repo.pr = Some(look);
                    repo.pr_branch = branch;
                }
            }
            // As a commit message: a late word of an earlier request is no word on this one.
            GitUpdate::PrMessage(at, _) if repo.pr_draft_at.is_some_and(|now| at < now) => {}
            GitUpdate::PrMessage(at, d) => {
                repo.pr_draft_at = Some(at);
                if repo.pr_draft != Some(Draft::Stopped) || matches!(d, Draft::Asked { .. }) {
                    repo.pr_draft = Some(d);
                }
            }
            GitUpdate::Weighed(w) => repo.weighed = Some(w),
            GitUpdate::Sync(s) => match s {
                Syncing::Done(end) => {
                    // The push a commit could not make was tried again by the sync: its line
                    // says how that went now (pushed, or why not), not twice.
                    if matches!(repo.error, Some(GitError::NotPushed(_))) {
                        repo.error = None;
                    }
                    repo.syncing = None;
                    repo.synced = Some(end);
                }
                // Nothing done: what the last one said stays.
                Syncing::Idle => repo.syncing = None,
                s => repo.syncing = Some(s),
            },
            GitUpdate::PrCreated(made) => {
                repo.pr_creating = false;
                match made {
                    Ok(_) => repo.pr_draft = None,
                    Err(e) => repo.pr_error = Some(e),
                }
            }
        }
        Change::Git(folder)
    }
}

/// Whether conflicts are being resolved (not how it ended).
pub fn resolving(r: &Resolving) -> bool {
    !matches!(r, Resolving::Done(_))
}

/// Whether a commit message is being written (asked, streaming, or about to be asked again).
pub fn writing(d: &Draft) -> bool {
    matches!(d, Draft::Asked { .. } | Draft::Text(_) | Draft::Retrying)
}
