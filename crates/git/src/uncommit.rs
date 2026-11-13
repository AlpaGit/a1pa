//! The ways back from an unusual commit (`unusual`): taken off its branch while no remote has it
//! (its files stay, no longer added, and whatever else is staged stays staged), else undone by a
//! commit of its own, never a rewrite of what was pushed; and the Undo of each. Only a branch's
//! own commit (never at a detached HEAD), only while the branch still holds what was read (a
//! commit made meanwhile is never touched: each move of the branch is refused by git when it
//! moved), and nothing is left halfway (a step that fails puts the branch back).

use std::path::Path;

use crate::run::{Mode, clean, command, git};
use crate::unusual::on_remote;
use crate::{GitError, HOOKS, LOCAL, Repo};

/// Takes commit `oid` back, if it is still the last one of the branch HEAD is on: off the branch
/// while no remote has it (the first commit leaves the branch unborn), else undone by a new
/// commit. Anything else at HEAD, a detached HEAD, or an operation under way: nothing is done.
pub(crate) async fn uncommit(repo: &Repo, oid: &str) -> Result<(), GitError> {
    if crate::operation(&repo.git_dir).is_some() {
        return Err(GitError::MidOperation);
    }
    let root = repo.root.as_path();
    let Some(branch) = branch(root).await else {
        return Err(GitError::Moved);
    };
    let Some((head, parents)) = with_parents(root, "HEAD").await.filter(|(h, _)| h == oid) else {
        return Err(GitError::Moved);
    };
    if on_remote(root, &head).await {
        return git(root, &["revert", "--no-edit", oid], HOOKS)
            .await
            .map(drop);
    }
    let parent = parents.first().map(String::as_str);
    let (raw, since) = tokio::join!(changes(root, parent, oid), staged_since(root, oid));
    let (raw, since) = (raw?, since?);
    move_branch(root, &branch, parent, Some(oid)).await?;
    if let Err(e) = restage(root, &raw, Side::Before, &since).await {
        let _ = move_branch(root, &branch, Some(oid), parent).await;
        return Err(e);
    }
    Ok(())
}

/// The Undo of `uncommit`: commit `oid` back where it was, from what `uncommit` left (its undoing
/// commit on top of it, or its parent, or an unborn branch for a first commit); the files of the
/// working tree are kept, and what else is staged stays staged. Anything else at HEAD (a commit
/// made since, a detached HEAD), or an operation under way: nothing is done.
pub(crate) async fn recommit(repo: &Repo, oid: &str) -> Result<(), GitError> {
    if crate::operation(&repo.git_dir).is_some() {
        return Err(GitError::MidOperation);
    }
    let root = repo.root.as_path();
    let Some(branch) = branch(root).await else {
        return Err(GitError::Moved);
    };
    let head = with_parents(root, "HEAD").await;
    if head.as_ref().is_some_and(|(h, _)| h == oid) {
        return Ok(());
    }
    // Its undoing commit on top of it: that commit goes, unless a remote has it already (it is
    // the remote's then). The files it changed come back as `oid` has them, as a checkout brings
    // them: local changes and what else is staged kept, or git refuses in its words.
    if let Some((h, p)) = head.as_ref()
        && p.first().map(String::as_str) == Some(oid)
    {
        if on_remote(root, h).await {
            return Err(GitError::Moved);
        }
        // Stat data read again: a file merely touched is no local change to git.
        let _ = git(root, &["update-index", "-q", "--refresh"], LOCAL).await;
        git(root, &["read-tree", "-m", "-u", h, oid], LOCAL).await?;
        if let Err(e) = move_branch(root, &branch, Some(oid), Some(h)).await {
            let _ = git(root, &["read-tree", "-m", "-u", oid, h], LOCAL).await;
            return Err(e);
        }
        return Ok(());
    }
    let Some((_, parents)) = with_parents(root, oid).await else {
        return Err(GitError::Moved);
    };
    let parent = parents.first().map(String::as_str);
    if head.as_ref().map(|(h, _)| h.as_str()) != parent {
        return Err(GitError::Moved);
    }
    let raw = changes(root, parent, oid).await?;
    // What was staged since it was taken off keeps its version (after a first commit taken off,
    // whatever the index holds was staged since).
    let since = match parent {
        Some(parent) => staged_since(root, parent).await?,
        None => git(root, &["ls-files", "-z"], LOCAL).await?,
    };
    move_branch(root, &branch, Some(oid), parent).await?;
    if let Err(e) = restage(root, &raw, Side::After, &since).await {
        let _ = move_branch(root, &branch, parent, Some(oid)).await;
        return Err(e);
    }
    Ok(())
}

/// The branch HEAD is on, by its whole name (`refs/heads/main`); None at a detached HEAD.
async fn branch(root: &Path) -> Option<String> {
    let out = git(root, &["symbolic-ref", "--quiet", "HEAD"], LOCAL)
        .await
        .ok()?;
    let name = out.trim();
    // Owned: the name past git's output.
    (!name.is_empty()).then(|| name.to_string())
}

/// Commit `rev` and its parents, by their ids, whole (one git process); None when `rev` names
/// no commit (an unborn branch's HEAD).
async fn with_parents(root: &Path, rev: &str) -> Option<(String, Vec<String>)> {
    let out = git(
        root,
        &[
            "log",
            "-1",
            "--no-show-signature",
            "--format=%H %P",
            rev,
            "--",
        ],
        LOCAL,
    )
    .await
    .ok()?;
    // Owned: the ids past git's output, a handful.
    let mut ids = out.split_whitespace().map(str::to_string);
    Some((ids.next()?, ids.collect()))
}

/// What commit `oid` changes against `parent` (None: a first commit, against nothing), in the
/// raw form of `diff-tree -r -z`: each path with its mode and id on both sides.
async fn changes(root: &Path, parent: Option<&str>, oid: &str) -> Result<String, GitError> {
    let base = ["diff-tree", "-r", "-z", "--no-renames", "--no-commit-id"];
    // Allocated: the arguments, a handful, once per action.
    match parent {
        Some(parent) => git(root, &[&base[..], &[parent, oid]].concat(), LOCAL).await,
        None => git(root, &[&base[..], &["--root", oid]].concat(), LOCAL).await,
    }
}

/// The paths the index holds otherwise than commit `oid` (`diff-index --cached`, names ended by
/// a NUL): staged since, their staged version is kept.
async fn staged_since(root: &Path, oid: &str) -> Result<String, GitError> {
    let args = [
        "diff-index",
        "--cached",
        "-z",
        "--no-renames",
        "--name-only",
        oid,
    ];
    git(root, &args, LOCAL).await
}

/// Sets `branch` to `to` (None: deletes it, the branch unborn) only if it still is `from` (None:
/// only if it does not exist): a branch moved meanwhile is left as it is.
async fn move_branch(
    root: &Path,
    branch: &str,
    to: Option<&str>,
    from: Option<&str>,
) -> Result<(), GitError> {
    let from = from.unwrap_or("");
    let done = match to {
        Some(to) => {
            let args = ["update-ref", "-m", "a1pa: unusual commit", branch, to, from];
            git(root, &args, LOCAL).await
        }
        None => git(root, &["update-ref", "-d", branch, from], LOCAL).await,
    };
    match done {
        Ok(_) => Ok(()),
        // Refused: the branch moved since when it no longer holds its old value (read again, in
        // whatever language git speaks), else git's own words.
        Err(e) => {
            let now = git(root, &["rev-parse", "--verify", "--quiet", branch], LOCAL).await;
            match now.as_deref().map(str::trim).unwrap_or("") == from {
                true => Err(e),
                false => Err(GitError::Moved),
            }
        }
    }
}

/// Which side of a commit's changes the index takes.
// Copy: a tag.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Side {
    /// As its parent had them: the commit taken off.
    Before,
    /// As the commit has them: the commit put back.
    After,
}

/// The index entries of the paths in `raw` (`changes`) set to `side`: a path with no file on that
/// side leaves the index; what else is staged stays staged, as do the paths in `since` (names
/// ended by a NUL: staged again since, their version is the user's). One `update-index
/// --index-info` fed on its input: a commit of a hundred thousand paths costs as much as their
/// list.
async fn restage(root: &Path, raw: &str, side: Side, since: &str) -> Result<(), GitError> {
    // Borrowed: the paths staged since, a few, looked up per path of the commit.
    let since: std::collections::HashSet<&str> =
        since.split('\0').filter(|p| !p.is_empty()).collect();
    // Allocated: the records git reads, about as long as git's own list, built once.
    let mut input = Vec::with_capacity(raw.len());
    let mut parts = raw.split('\0');
    while let Some(head) = parts.next() {
        let Some(head) = head.strip_prefix(':') else {
            continue;
        };
        let Some(path) = parts.next() else {
            break;
        };
        if since.contains(path) {
            continue;
        }
        // `<old mode> <new mode> <old id> <new id> <status>`.
        let mut f = head.split(' ');
        let (Some(was_mode), Some(mode), Some(was), Some(id)) =
            (f.next(), f.next(), f.next(), f.next())
        else {
            continue;
        };
        let (mode, id) = match side {
            Side::Before => (was_mode, was),
            Side::After => (mode, id),
        };
        // No file on that side: mode 0 takes the path out of the index (its id is git's zeros,
        // of the repository's own length).
        let mode = match mode.bytes().all(|b| b == b'0') {
            true => "0",
            false => mode,
        };
        for part in [mode, " ", id, "\t", path] {
            input.extend_from_slice(part.as_bytes());
        }
        input.push(0);
    }
    if input.is_empty() {
        return Ok(());
    }
    feed(root, &["update-index", "-z", "--index-info"], input).await
}

/// Runs `git args…` with `input` on its standard input, as it reads it.
pub(crate) async fn feed(root: &Path, args: &[&str], input: Vec<u8>) -> Result<(), GitError> {
    use tokio::io::AsyncWriteExt;
    let failed = |e: std::io::Error| GitError::Failed(e.to_string());
    let mut child = command(root, args, Mode::Asked)
        .stdin(std::process::Stdio::piped())
        .spawn()
        .map_err(failed)?;
    let Some(mut stdin) = child.stdin.take() else {
        return Err(GitError::Failed("git started without its input".into()));
    };
    let write = async move {
        let _ = stdin.write_all(&input).await;
        // Dropped: git sees the end of its input.
    };
    let work = async { tokio::join!(write, child.wait_with_output()).1 };
    let out = tokio::time::timeout(LOCAL, work)
        .await
        .map_err(|_| GitError::Timeout)?
        .map_err(failed)?;
    match out.status.success() {
        true => Ok(()),
        false => Err(GitError::Failed(clean(&String::from_utf8_lossy(
            &out.stderr,
        )))),
    }
}
