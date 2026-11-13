//! The repository's state as an action or a sync needs it, in one git process: its branch, HEAD,
//! where it stands against what it follows, what changed (with no line counts) and the operation
//! under way. A look for the panel (`status`) reads four things more (the line counts, the
//! remotes, the branches): a git process each, tens of milliseconds under Windows.

use std::path::Path;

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
    let out = git(
        &repo.root,
        &["status", "--porcelain=v2", "--branch", "-z"],
        LOCAL,
    )
    .await?;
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

/// Whether files of `folder`'s repository are in conflict (a rebase stopped again on its next
/// commit). Unread: none.
pub async fn in_conflict(folder: &Path) -> bool {
    let Ok(repo) = find(folder).await else {
        return false;
    };
    quick(&repo).await.is_ok_and(|q| q.conflicts() > 0)
}

/// Whether an operation is under way in `folder`'s repository (a merge, a rebase...), as its git
/// folder says: no git runs once the repository is known.
pub async fn under_way(folder: &Path) -> bool {
    find(folder)
        .await
        .is_ok_and(|repo| operation(&repo.git_dir).is_some())
}
