//! The repository's state as an action or a sync needs it, in one git process: its branch, HEAD,
//! where it stands against what it follows, what changed (with no line counts) and the operation
//! under way. A look for the panel (`status`) reads more (the remotes, the branches, the line counts
//! of what changed): a git process each, tens of milliseconds under Windows.

use std::path::{Path, PathBuf};

use crate::run::git;
use crate::{Change, ChangeKind, GitError, Head, LOCAL, Operation, Repo, find, operation};

/// What `quick` reads.
pub(crate) struct Quick {
    pub(crate) head: Head,
    pub(crate) oid: Option<Box<str>>,
    pub(crate) upstream: Option<String>,
    pub(crate) ahead: u32,
    pub(crate) behind: u32,
    pub(crate) changes: Vec<Change>,
    pub(crate) operation: Option<Operation>,
}

impl Quick {
    /// Files still in conflict.
    pub(crate) fn conflicts(&self) -> usize {
        self.changes
            .iter()
            .filter(|c| c.kind == ChangeKind::Conflicted)
            .count()
    }

    /// Files already staged.
    pub(crate) fn staged(&self) -> usize {
        self.changes.iter().filter(|c| c.staged).count()
    }
}

/// The state of `repo`, read by one git process.
pub(crate) async fn quick(repo: &Repo) -> Result<Quick, GitError> {
    read(repo, &["status", "--porcelain=v2", "--branch", "-z"]).await
}

/// The same with only the files git follows among the changes: no walk of the tree for the
/// others, for an action that minds followed files only.
pub(crate) async fn quick_followed(repo: &Repo) -> Result<Quick, GitError> {
    let args = [
        "status",
        "--porcelain=v2",
        "--branch",
        "-z",
        "--untracked-files=no",
    ];
    read(repo, &args).await
}

/// The state `git <args>` says, a `status --porcelain=v2 --branch -z`.
async fn read(repo: &Repo, args: &[&str]) -> Result<Quick, GitError> {
    let out = git(&repo.root, args, LOCAL).await?;
    let p = crate::parse::status(&out);
    Ok(Quick {
        head: p.head.unwrap_or(Head::Unborn(String::new())),
        oid: p.oid,
        upstream: p.upstream,
        ahead: p.ahead,
        behind: p.behind,
        changes: p.changes,
        operation: operation(&repo.git_dir),
    })
}

/// Where HEAD is in `folder`'s repository, as a look says it: the repository's top, the branch
/// HEAD is on (or why it is on none) and its commit, by one git process where a look runs more.
/// None: no repository there, or unread.
pub async fn head_where(folder: &Path) -> Option<(PathBuf, Head, Option<Box<str>>)> {
    let repo = find(folder).await.ok()?;
    let q = quick_followed(&repo).await.ok()?;
    Some((repo.root, q.head, q.oid))
}

/// Whether files of `folder`'s repository are in conflict (a rebase stopped again on its next
/// commit). Unread: none.
pub async fn in_conflict(folder: &Path) -> bool {
    let Ok(repo) = find(folder).await else {
        return false;
    };
    // A file in conflict is in the index: the files git does not follow are not looked for.
    quick_followed(&repo).await.is_ok_and(|q| q.conflicts() > 0)
}

/// Whether an operation is under way in `folder`'s repository (a merge, a rebase...), as its git
/// folder says: no git runs once the repository is known.
pub async fn under_way(folder: &Path) -> bool {
    find(folder)
        .await
        .is_ok_and(|repo| operation(&repo.git_dir).is_some())
}
