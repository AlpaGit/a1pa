//! A conversation folder's git repository: its state at a glance, the one action it needs next,
//! and the quick actions (pull, commit, push, switch branch). It drives the official `git` the user has installed, so their config,
//! credentials and hooks apply as in their terminal. Nothing here can wait on a prompt: no editor
//! opens, no terminal question is asked; git's own credential helper may show its window.

mod act;
mod aside;
mod both;
mod conflicts;
mod diff;
mod found;
mod give_up;
mod grep;
mod heavy;
mod hooks;
mod input;
mod live;
mod parse;
mod quick;
mod record;
mod run;
mod runner;
mod settled;
mod snapshot;
mod stop;
mod sync;
mod uncommit;
mod unsync;
mod unusual;
pub mod worktree;

use std::path::{Path, PathBuf};
use std::time::Duration;

pub use act::{act, act_live};
pub use aside::{
    Aside, Mark, TRASH, aside_at, keep_aside, left_aside, mark_aside, move_new, return_to,
    trash_dir,
};
pub use both::keep_both;
pub use conflicts::{
    Block, ConflictFile, Conflicts, Skip, Written, blocks, conflicts, has_markers, resolved,
    write_resolved,
};
pub use diff::{Diff, DiffLine, DiffMark, DiffRow, diff_against, file_diff, first_changed_line};
pub use give_up::{from_kept, restore_held, take_back};
pub use grep::files_holding;
pub use heavy::{
    Heavies, Heavy, HeavyKind, KIND_MIN, LARGE, Untracked, expected, files_in, untracked,
};
pub use input::{CommitInput, PrInput, commit_input, pr_input};
pub use live::{Live, Phase, Progress};
pub use quick::{head_where, in_conflict, under_way};
pub use record::{Record, late_record, record, unstaged};
use run::git;
pub use run::{GitError, HookSaid, add_deep_root, blocking_command, set_env, set_program};
pub use settled::{running_long, settle};
pub use snapshot::{Snapshot, snapshot};
pub use stop::Halt;
pub use sync::{Held, KEPT, Synced, Unsure, kept_ref, sync};
pub use unsync::{stamp_now, undo, unsync};
pub use unusual::{BYTES, Carried, FILES, Unusual, unusual};

/// Local commands answer fast; network ones get room for a slow remote; a commit runs the
/// user's hooks, which may take long (tests, linters).
const LOCAL: Duration = Duration::from_secs(30);
const NETWORK: Duration = Duration::from_secs(300);
const HOOKS: Duration = Duration::from_secs(1800);

/// Where HEAD points.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Head {
    Branch(String),
    /// A commit, by its short id.
    Detached(String),
    /// A branch with no commit yet (a new repository).
    Unborn(String),
}

impl Head {
    pub fn name(&self) -> &str {
        match self {
            Head::Branch(n) | Head::Detached(n) | Head::Unborn(n) => n,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChangeKind {
    Added,
    Modified,
    Deleted,
    Renamed,
    TypeChanged,
    Untracked,
    Conflicted,
}

/// A file not committed yet.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Change {
    /// Relative to the repository's root, with `/`.
    pub path: String,
    pub kind: ChangeKind,
    /// Already in the index (`git add`): a commit takes what is staged when something is.
    pub staged: bool,
    /// Lines added and removed, staged and not (none for binary and untracked files).
    pub added: Option<u32>,
    pub removed: Option<u32>,
    /// The path it had before a rename, relative to the root too.
    pub from: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Branch {
    pub name: String,
    /// Only on this remote so far: switching to it makes the local branch.
    pub remote: Option<String>,
    pub current: bool,
}

/// A multi-step operation left halfway, usually on conflicts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Operation {
    Merge,
    Rebase,
    CherryPick,
    Revert,
}

/// A repository, as of the last look.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Status {
    pub root: PathBuf,
    pub head: Head,
    /// The commit HEAD is on, whole (None: no commit yet): a commit made since the last look
    /// moves it (`sync`). Boxed: the status travels in every look's event, kept small.
    pub oid: Option<Box<str>>,
    pub upstream: Option<String>,
    /// Commits to push, and to pull (as of the last fetch).
    pub ahead: u32,
    pub behind: u32,
    /// Boxed slices (the lists never grow once read): the status travels in every look's
    /// event, kept small.
    pub changes: Box<[Change]>,
    pub branches: Box<[Branch]>,
    /// Whether any remote is configured.
    pub remote: bool,
    /// A merge, rebase… waiting to be finished or abandoned.
    pub operation: Option<Operation>,
    /// For a working copy made for one conversation (`worktree`), the commits its branch has
    /// that its repository's branch has not, to integrate: told by whoever knows it is such a
    /// copy (git does not), 0 otherwise. A count alone: the status keeps its size (the engine's
    /// events carry statuses).
    pub integrable: u32,
}

impl Status {
    pub fn conflicts(&self) -> usize {
        self.changes
            .iter()
            .filter(|c| c.kind == ChangeKind::Conflicted)
            .count()
    }

    /// Files already staged: a commit takes only them (except to finish a merge).
    pub fn staged(&self) -> usize {
        self.changes.iter().filter(|c| c.staged).count()
    }

    /// The one action the repository needs next, if any: the main button. Work is never put at
    /// risk: with changes, a commit comes first (behind its remote, the pull follows it), and no
    /// push is proposed while the remote has commits it would refuse to overwrite.
    pub fn next(&self) -> Option<Next> {
        if self.conflicts() > 0 {
            return None;
        }
        let changes = !self.changes.is_empty();
        // A merge, rebase... left halfway: a commit finishes it, nothing else runs until then.
        if self.operation.is_some() {
            return changes.then_some(Next::Commit);
        }
        let branch = matches!(self.head, Head::Branch(_));
        // A copy's work done and committed: it goes into its repository's branch (with changes,
        // the commit comes first).
        if !changes && branch && self.integrates() {
            return Some(Next::Integrate);
        }
        if changes {
            let tracked = branch && self.remote && self.upstream.is_some();
            return Some(if tracked && self.behind == 0 {
                Next::CommitPush
            } else {
                Next::Commit
            });
        }
        if !branch || !self.remote {
            None
        } else if self.upstream.is_none() {
            Some(Next::Publish)
        } else if self.behind > 0 {
            Some(Next::Pull)
        } else if self.ahead > 0 {
            Some(Next::Push)
        } else {
            None
        }
    }

    /// Whether a copy's branch has commits its repository's branch has not.
    fn integrates(&self) -> bool {
        self.integrable > 0
    }

    /// Every action that makes sense now, the main one included, in a stable order.
    pub fn actions(&self) -> Vec<Next> {
        let changes = !self.changes.is_empty() && self.conflicts() == 0;
        let synced =
            matches!(self.head, Head::Branch(_)) && self.operation.is_none() && self.remote;
        [
            (Next::CommitPush, self.next() == Some(Next::CommitPush)),
            (Next::Commit, changes),
            (Next::Pull, synced),
            (
                Next::Push,
                synced && self.upstream.is_some() && self.ahead > 0 && self.behind == 0,
            ),
            (Next::Publish, synced && self.upstream.is_none()),
            (
                Next::Integrate,
                self.changes.is_empty()
                    && self.operation.is_none()
                    && matches!(self.head, Head::Branch(_))
                    && self.integrates(),
            ),
        ]
        .into_iter()
        .filter(|(_, ok)| *ok)
        .map(|(n, _)| n)
        .collect()
    }
}

/// What the main button proposes, from the repository's state ([`Status::next`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Next {
    Commit,
    /// A commit, then a push: on a branch that follows its remote and is not behind it.
    CommitPush,
    Push,
    /// The branch's first push: it creates the branch on the remote and follows it.
    Publish,
    Pull,
    /// A working copy's branch merged into its repository's branch ([`Status::integrable`]).
    Integrate,
}

impl Next {
    /// The action that does it; `message` goes to a commit.
    pub fn op(self, message: String) -> Op {
        match self {
            Next::Commit => Op::Commit(message),
            Next::CommitPush => Op::CommitPush(message),
            Next::Push | Next::Publish => Op::Push,
            Next::Pull => Op::Pull,
            Next::Integrate => Op::Integrate,
        }
    }

    /// Whether it commits, and so takes the message being written.
    pub fn commits(self) -> bool {
        matches!(self, Next::Commit | Next::CommitPush)
    }
}

/// What a folder is, as far as git goes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Probe {
    Repo(Status),
    NotRepo,
    /// The folder is gone.
    Missing,
    /// No `git` on this machine.
    NoGit,
    /// Git could not look, in its own words (an untrusted folder, a damaged repository…).
    Error(String),
}

/// A quick action.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Op {
    /// What the remote has, looked at now and then without being asked: it never shows a
    /// window or a prompt (credentials that need the user wait for their pull or push).
    Fetch,
    /// The same look, asked by the user (Refresh): like their pull, it goes through their own
    /// credential setup, whose window may show, and a failure is theirs to read.
    Refresh,
    Pull,
    Push,
    /// What is staged, or everything when nothing is, committed with this message (empty: the
    /// default message of the merge being finished).
    Commit(String),
    /// The same commit, then a push only if it went through.
    CommitPush(String),
    Switch(String),
    /// A new branch from HEAD, switched to.
    Create(String),
    /// Takes back a [`Op::Create`]: HEAD goes back to `back`, where the branch was made from,
    /// and the branch goes unless something was committed on it since (that work stays).
    UndoCreate {
        name: String,
        back: Head,
    },
    Init,
    /// The working copy's branch merged into the branch of its repository's main folder, from
    /// there; on conflicts the merge is taken back and git's words say where.
    Integrate,
    /// Gives up the merge, rebase… left halfway.
    Abort,
    /// Takes the last commit back if it is still this one (`unusual`): off the branch while no
    /// remote has it (its files stay, no longer added), else undone by a commit of its own.
    Uncommit(String),
    /// The Undo of `Uncommit`: this commit back where it was; the working tree's files are kept.
    Recommit(String),
    /// An entry git does not follow (`heavy`, its path from the repository's root) put aside at
    /// once into the git folder (`TRASH`), under `stamp`; and its Undo.
    SetAside {
        path: String,
        stamp: u64,
    },
    BringBack {
        path: String,
        stamp: u64,
    },
    /// Puts the repository back as it was kept (`snapshot`): the conflicts a model resolved,
    /// and the operation it went on with, taken back. Shared: the notice's Undo and the outcome
    /// that offers it hold the same state, across threads.
    Restore(std::sync::Arc<Snapshot>),
    /// Takes back what a sync did (`sync::unsync`): while nothing was pushed, the branch back
    /// where it was kept; once pushed, a commit that brings the remote's files back, pushed.
    /// Shared: the notice's Undo and the outcome that offers it hold the same, across threads.
    Unsync(std::sync::Arc<Synced>),
    /// The branch pushed over the remote's branch, which the user rewrote (an amend, a rebase):
    /// only on their gesture, and only while the remote's branch is still at this commit
    /// (`--force-with-lease`).
    PushOver(String),
}

impl Op {
    pub fn is_network(&self) -> bool {
        matches!(
            self,
            Op::Fetch
                | Op::Refresh
                | Op::Pull
                | Op::Push
                | Op::CommitPush(_)
                | Op::Unsync(_)
                | Op::PushOver(_)
        )
    }
}

/// The commit HEAD is on in `folder`'s repository (None: none, or unread).
pub async fn head_of(folder: &Path) -> Option<String> {
    snapshot::head_commit(folder).await
}

/// The commit `name` (a reference, a commit) names in `folder`'s repository (None: none).
pub async fn commit_of(folder: &Path, name: &str) -> Option<String> {
    // Allocated: the name peeled to its commit, once.
    let peeled = format!("{name}^{{commit}}");
    git(
        folder,
        &["rev-parse", "--verify", "--quiet", &peeled],
        LOCAL,
    )
    .await
    .ok()
    // Owned: the commit's id outlives git's output.
    .map(|c| c.trim().to_string())
}

/// Whether commit `old` is in the past of commit `new` (or is it), in `folder`'s repository.
pub async fn is_ancestor(folder: &Path, old: &str, new: &str) -> bool {
    git(folder, &["merge-base", "--is-ancestor", old, new], LOCAL)
        .await
        .is_ok()
}

/// The top of the repository `folder` is in; None: in none.
pub async fn top_of(folder: &Path) -> Option<PathBuf> {
    find(folder).await.ok().map(|r| r.root)
}

/// Looks at a folder: its repository's state, or what it is instead.
pub async fn probe(folder: &Path) -> Probe {
    if !folder.is_dir() {
        return Probe::Missing;
    }
    let repo = match find(folder).await {
        Ok(repo) => repo,
        Err(GitError::NotInstalled) => return Probe::NoGit,
        // Only "not a repository" proposes to make one: anything else is git's to explain.
        Err(GitError::Failed(text)) if !text.contains("not a git repository") => {
            return Probe::Error(text);
        }
        Err(_) => return Probe::NotRepo,
    };
    match status(&repo).await {
        Ok(s) => Probe::Repo(s),
        Err(GitError::NotInstalled) => Probe::NoGit,
        Err(e) => Probe::Error(e.to_string()),
    }
}

/// The repository a folder is in: its top, where every command runs, and its git folder.
pub(crate) struct Repo {
    pub root: PathBuf,
    pub git_dir: PathBuf,
}

/// Finds the repository `folder` is in: both paths from one process, or none when the answer
/// git gave before still holds (`found`).
pub(crate) async fn find(folder: &Path) -> Result<Repo, GitError> {
    if let Some(repo) = found::known(folder) {
        return Ok(repo);
    }
    let out = git(
        folder,
        &["rev-parse", "--show-toplevel", "--absolute-git-dir"],
        LOCAL,
    )
    .await?;
    let mut lines = out.lines().map(str::trim).filter(|l| !l.is_empty());
    match (lines.next(), lines.next()) {
        // Owned: both paths outlive the output they are cut from.
        (Some(root), Some(git_dir)) => {
            let repo = Repo {
                root: PathBuf::from(root),
                git_dir: PathBuf::from(git_dir),
            };
            found::keep(folder, &repo);
            Ok(repo)
        }
        // Said in git's place, once: git answered without its two paths.
        _ => Err(GitError::Failed(format!(
            "git rev-parse named no repository: {out}"
        ))),
    }
}

pub(crate) async fn status(repo: &Repo) -> Result<Status, GitError> {
    let root = repo.root.as_path();
    // Three reads that need nothing of each other, all at once: a look costs the slowest of
    // them, not their sum (a git process costs tens of milliseconds, more on Windows). None
    // writes (no optional locks, `QUIET_ENV`; the diffs keep the index, `run::KEEP_INDEX`), so
    // they never step on each other.
    let changes = async {
        let mut p = parse::status(
            &git(root, &["status", "--porcelain=v2", "--branch", "-z"], LOCAL).await?,
        );
        // Lines are counted only for what git follows and the status lists as changed: with
        // none, no diff runs. Counted as soon as the status has said so, while the other reads
        // may still run.
        if p.changes.iter().any(|c| c.kind != ChangeKind::Untracked) {
            let counts = counted(root, p.oid.is_some()).await;
            for c in &mut p.changes {
                if let Some(&(a, r)) = counts.get(&c.path) {
                    c.added = Some(a);
                    c.removed = Some(r);
                }
            }
        }
        Ok::<_, GitError>(p)
    };
    let (p, remotes, refs) = tokio::join!(
        changes,
        git(root, &["remote"], LOCAL),
        git(
            root,
            &[
                "for-each-ref",
                "--format=%(HEAD)%00%(refname)",
                "refs/heads",
                "refs/remotes",
            ],
            LOCAL,
        ),
    );
    let mut p = p?;
    // A file git does not follow yet is all added: its lines counted from the disk, within a
    // budget per look (a new folder, a file past the budget or binary, counts nothing).
    let mut budget = NEW_LINES_BUDGET;
    for c in p
        .changes
        .iter_mut()
        .filter(|c| c.kind == ChangeKind::Untracked && !c.path.ends_with('/'))
    {
        if let Some(n) = new_lines(&root.join(&c.path), &mut budget) {
            c.added = Some(n);
            c.removed = Some(0);
        }
    }
    let remotes = remotes.unwrap_or_default();
    // Owned: the names outlive the output they are cut from, in `Status`.
    let remotes: Vec<String> = remotes
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(str::to_string)
        .collect();
    Ok(Status {
        // Owned: the status outlives the repository it was read from.
        root: root.to_path_buf(),
        head: p.head.unwrap_or(Head::Unborn(String::new())),
        oid: p.oid,
        upstream: p.upstream,
        ahead: p.ahead,
        behind: p.behind,
        changes: p.changes.into_boxed_slice(),
        branches: parse::branches(&refs.unwrap_or_default(), &remotes).into_boxed_slice(),
        remote: !remotes.is_empty(),
        operation: operation(&repo.git_dir),
        integrable: 0,
    })
}

/// The lines each followed file adds and removes, staged and not: what a commit of everything
/// would carry, the tree against HEAD in one read (`born`: HEAD has a commit). Without HEAD (a
/// repository with no commit yet, or a read that failed), the index against nothing and the tree
/// against the index, summed. A binary touched but not changed counts here: only the paths the
/// status lists take counts. The index is kept as it is (`run::KEEP_INDEX`).
async fn counted(root: &Path, born: bool) -> std::collections::HashMap<String, (u32, u32)> {
    let whole = [
        "-c",
        run::KEEP_INDEX,
        "diff",
        "--numstat",
        "-z",
        "HEAD",
        "--",
    ];
    if born && let Ok(out) = git(root, &whole, LOCAL).await {
        return parse::numstat(&out);
    }
    let (unstaged, staged) = tokio::join!(
        git(
            root,
            &["-c", run::KEEP_INDEX, "diff", "--numstat", "-z"],
            LOCAL
        ),
        git(root, &["diff", "--numstat", "-z", "--cached"], LOCAL),
    );
    let mut counts = parse::numstat(&unstaged.unwrap_or_default());
    for (path, (a, r)) in parse::numstat(&staged.unwrap_or_default()) {
        let e = counts.entry(path).or_insert((0, 0));
        e.0 += a;
        e.1 += r;
    }
    counts
}

/// The bytes of new files read per look to count their lines, at most.
const NEW_LINES_BUDGET: u64 = 4 << 20;

/// The lines of a file git does not follow yet, if it is text and fits in what is `left` to read
/// this look (what it reads is taken from it).
fn new_lines(path: &Path, left: &mut u64) -> Option<u32> {
    use std::io::Read;
    let len = std::fs::metadata(path).ok()?.len();
    if len > *left {
        return None;
    }
    *left -= len;
    // Read whole (within the budget), once per look: only its line ends are counted.
    let mut bytes = Vec::with_capacity(len as usize);
    std::fs::File::open(path)
        .ok()?
        .take(len)
        .read_to_end(&mut bytes)
        .ok()?;
    // Git's own test for a binary file: a zero byte in its first 8000.
    if bytes[..bytes.len().min(8000)].contains(&0) {
        return None;
    }
    let ends = bytes.iter().filter(|b| **b == b'\n').count();
    let last = bytes.last().is_some_and(|b| *b != b'\n');
    u32::try_from(ends + usize::from(last)).ok()
}

/// The operation left halfway, from the markers git leaves in its folder.
pub(crate) fn operation(dir: &Path) -> Option<Operation> {
    [
        ("rebase-merge", Operation::Rebase),
        ("rebase-apply", Operation::Rebase),
        ("MERGE_HEAD", Operation::Merge),
        ("CHERRY_PICK_HEAD", Operation::CherryPick),
        ("REVERT_HEAD", Operation::Revert),
    ]
    .into_iter()
    .find(|(marker, _)| dir.join(marker).exists())
    .map(|(_, op)| op)
}

#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_branch;
#[cfg(test)]
mod tests_conflicts;
#[cfg(test)]
mod tests_cut;
#[cfg(test)]
mod tests_diff;
#[cfg(test)]
mod tests_heavy;
#[cfg(test)]
mod tests_live;
#[cfg(test)]
mod tests_push;
#[cfg(test)]
mod tests_sync;
#[cfg(test)]
mod tests_undo;
#[cfg(test)]
mod tests_worktree;

/// Where `root`'s branch is pushed (its remote's address: the branch's own remote, else
/// `origin`), and the branch checked out (empty on a detached HEAD, its remote `origin`); None:
/// no such remote.
pub async fn remote_of(root: &Path) -> Option<(String, String)> {
    let branch = git(root, &["symbolic-ref", "--quiet", "--short", "HEAD"], LOCAL)
        .await
        .unwrap_or_default();
    let branch = branch.trim();
    // Allocated: the config key, once per look.
    let key = format!("branch.{branch}.remote");
    let own = match branch {
        "" => None,
        _ => git(root, &["config", "--get", &key], LOCAL).await.ok(),
    };
    // Owned: the remote's name outlives git's output.
    let remote = own
        .map(|r| r.trim().to_string())
        .filter(|r| !r.is_empty() && r != ".")
        .unwrap_or_else(|| "origin".to_string());
    let url = git(root, &["remote", "get-url", &remote], LOCAL)
        .await
        .ok()?;
    // Owned: both outlive git's output.
    Some((url.trim().to_string(), branch.to_string()))
}

/// Whether `branch` follows a branch of a remote (`branch.<name>.merge`, read locally).
pub async fn follows_remote(root: &Path, branch: &str) -> bool {
    // Allocated: the config key, once per look.
    let key = format!("branch.{branch}.merge");
    git(root, &["config", "--get", &key], LOCAL)
        .await
        .is_ok_and(|m| !m.trim().is_empty())
}

/// How many commits `HEAD` has beyond the remote's default branch as last fetched
/// (`origin/HEAD`); None: not known here.
pub async fn ahead_of_default(root: &Path) -> Option<u64> {
    git(
        root,
        &[
            "rev-parse",
            "--verify",
            "--quiet",
            "refs/remotes/origin/HEAD",
        ],
        LOCAL,
    )
    .await
    .ok()?;
    let n = git(
        root,
        &["rev-list", "--count", "refs/remotes/origin/HEAD..HEAD"],
        LOCAL,
    )
    .await
    .ok()?;
    n.trim().parse().ok()
}

/// The remote's default branch as last fetched (`origin/HEAD`, `main`); None: not known here.
pub async fn default_branch(root: &Path) -> Option<String> {
    let head = git(
        root,
        &[
            "symbolic-ref",
            "--quiet",
            "--short",
            "refs/remotes/origin/HEAD",
        ],
        LOCAL,
    )
    .await
    .ok()?;
    let head = head.trim();
    // Owned: the name past git's output.
    head.split_once('/').map(|(_, b)| b.to_string())
}
