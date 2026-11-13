//! The three ways a copy is made (`CopyFrom`): a new branch from the base, a branch that exists,
//! a pull request's head.

use std::path::{Path, PathBuf};

use super::{CopyFailed, WorkCopy};

/// What git said, as a copy's failure.
fn git_failed(e: alpaa_git::GitError) -> CopyFailed {
    // Allocated: git's words, once.
    CopyFailed::Git(e.to_string())
}

/// A copy on a new branch `a1pa/<name>` from the base: the remote's default branch, fetched
/// first, quietly, 15 s at most; else the branch checked out.
pub(super) async fn new_branch(
    repo: &Path,
    path: PathBuf,
    name: &str,
) -> Result<WorkCopy, CopyFailed> {
    alpaa_git::worktree::fetch_base(repo).await;
    let base = alpaa_git::worktree::base_of(repo).await;
    let at = alpaa_git::worktree::commit_of(repo, &base)
        .await
        .ok_or(CopyFailed::NoCommit)?;
    // Allocated: the branch's name, once.
    let branch = format!("a1pa/{name}");
    alpaa_git::worktree::make(repo, &path, &branch, &at)
        .await
        .map_err(git_failed)?;
    Ok(WorkCopy {
        // Owned: the meta keeps it.
        repo: repo.to_path_buf(),
        path,
        branch,
        base,
        at,
        ..WorkCopy::default()
    })
}

/// A copy on branch `branch`, which exists: a local one; else the remote's, fetched first and
/// followed by a new local branch of its name. Git refuses a branch checked out elsewhere, in
/// its words.
pub(super) async fn on_branch(
    repo: &Path,
    path: PathBuf,
    branch: &str,
) -> Result<WorkCopy, CopyFailed> {
    let branch = branch.trim();
    // `origin/feature` names the remote's branch: the local one goes by `feature`.
    let branch = branch.strip_prefix("origin/").unwrap_or(branch);
    if alpaa_git::worktree::has_branch(repo, branch).await {
        alpaa_git::worktree::make_on(repo, &path, branch)
            .await
            .map_err(git_failed)?;
    } else {
        alpaa_git::worktree::fetch_branch(repo, branch).await;
        // Allocated: the remote branch's name, once.
        let remote = format!("origin/{branch}");
        if !alpaa_git::worktree::exists(repo, &remote).await {
            // Owned: the failure names it.
            return Err(CopyFailed::NoBranch(branch.to_string()));
        }
        alpaa_git::worktree::make_tracking(repo, &path, branch, &remote)
            .await
            .map_err(git_failed)?;
    }
    given(repo, path, branch).await
}

/// A copy on pull request `number`'s head, as its forge's CLI names it (`on_head`).
pub(super) async fn on_pr(repo: &Path, path: PathBuf, number: u64) -> Result<WorkCopy, CopyFailed> {
    let (kind, head) = crate::forge::head(repo, number)
        .await
        .map_err(CopyFailed::Forge)?;
    on_head(repo, path, number, kind, head).await
}

/// A copy on pull request `number`'s head `head`. One of this repository is followed as a branch
/// that exists is, fetched first, and a local branch of its name that only lags it is brought to
/// it (the pull request as it is now, not as it was when the user last fetched it); one from a
/// fork is fetched by the ref its forge publishes into branch `pr-<number>`, and its setup held
/// (a stranger's code).
pub(super) async fn on_head(
    repo: &Path,
    path: PathBuf,
    number: u64,
    kind: crate::forge::ForgeKind,
    head: crate::forge::PrHead,
) -> Result<WorkCopy, CopyFailed> {
    let mut copy = if head.fork {
        // Allocated: the local branch's name, once.
        let local = format!("pr-{number}");
        let src = crate::forge::head_ref(kind, number);
        // Never a commit fetched before (a force-push since) or a branch of the user's: a fetch
        // git refuses is said in its words.
        alpaa_git::worktree::fetch_into(repo, &src, &local)
            .await
            .map_err(git_failed)?;
        alpaa_git::worktree::make_on(repo, &path, &local)
            .await
            .map_err(git_failed)?;
        let mut copy = given(repo, path, &local).await?;
        copy.held = true;
        copy
    } else {
        let branch = head.branch.trim();
        if alpaa_git::worktree::has_branch(repo, branch).await
            && alpaa_git::worktree::fetch_branch(repo, branch).await
        {
            // Allocated: the remote branch's name, once.
            let remote = format!("origin/{branch}");
            alpaa_git::worktree::fast_forward(repo, branch, &remote).await;
        }
        on_branch(repo, path, branch).await?
    };
    copy.pr = head.open.then_some(number);
    Ok(copy)
}

/// A copy made on a branch that existed: never renamed, never integrated.
async fn given(repo: &Path, path: PathBuf, branch: &str) -> Result<WorkCopy, CopyFailed> {
    let at = alpaa_git::worktree::commit_of(repo, branch)
        .await
        .ok_or(CopyFailed::NoCommit)?;
    Ok(WorkCopy {
        // Owned: the meta keeps them.
        repo: repo.to_path_buf(),
        path,
        branch: branch.to_string(),
        base: branch.to_string(),
        at,
        named: true,
        given: true,
        ..WorkCopy::default()
    })
}
