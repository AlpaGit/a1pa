//! A working copy of a repository for one conversation (`git worktree`): made on a new branch from
//! a base (following nothing: its first push publishes it under its own name) or on a branch that
//! exists, its branch renamed once the work has a name, and removed once nothing is left in it
//! that its branch does not keep. Long paths are allowed on Windows: a copy lies deep in the data
//! folder (each run of git in it takes them, `run::add_deep_root`; those that make, remove or
//! repair one from its repository take them here).

use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::run::{Mode, git, run};
use crate::{GitError, HOOKS, LOCAL};

mod integrate;
pub use integrate::{completed_integration, integrate_synced};

/// Git told to take paths past 260 characters on Windows (a copy nests the repository's own
/// tree under the data folder); nothing elsewhere.
const LONG: [&str; 2] = ["-c", "core.longpaths=true"];

/// How long the quiet fetch of the base may hold a copy back: it only freshens the base, the
/// last fetched one serves as well.
const FETCH: Duration = Duration::from_secs(15);

/// `git -c core.longpaths=true args…` in `dir`, for as long as hooks may take (a checkout runs the
/// user's `post-checkout` hooks and filters over the whole tree).
async fn long(dir: &Path, args: &[&str]) -> Result<String, GitError> {
    // Allocated: the few arguments, once per command.
    let mut all = LONG.to_vec();
    all.extend_from_slice(args);
    git(dir, &all, HOOKS).await
}

/// A new copy of `repo` in `path`, on a new branch `branch` made from `base`, following nothing
/// (git would make it follow `origin/main`, and the panel's push would aim there). A copy that
/// fails halfway is taken back, its branch too.
pub async fn make(repo: &Path, path: &Path, branch: &str, base: &str) -> Result<(), GitError> {
    let at = path.to_string_lossy();
    // A branch of that name already there is someone's: refused, and never touched.
    if has_branch(repo, branch).await {
        // Allocated: the words, once.
        return Err(GitError::Failed(format!("a branch named {branch} exists")));
    }
    let made = long(
        repo,
        &["worktree", "add", "--no-track", "-b", branch, &at, base],
    )
    .await;
    if made.is_err() {
        let _ = long(repo, &["worktree", "remove", "--force", &at]).await;
        let _ = git(repo, &["worktree", "prune"], LOCAL).await;
        let _ = git(repo, &["branch", "-D", branch], LOCAL).await;
    }
    made.map(drop)
}

/// A copy of `repo` in `path` on branch `branch`, which exists (a copy made again); a copy left
/// registered whose folder went is forgotten first.
pub async fn make_on(repo: &Path, path: &Path, branch: &str) -> Result<(), GitError> {
    let _ = git(repo, &["worktree", "prune"], LOCAL).await;
    let at = path.to_string_lossy();
    long(repo, &["worktree", "add", &at, branch])
        .await
        .map(drop)
}

/// Whether branch `branch` exists in `repo`.
pub async fn has_branch(repo: &Path, branch: &str) -> bool {
    // Allocated: the ref's full name, once per look.
    let full = format!("refs/heads/{branch}");
    git(repo, &["rev-parse", "--verify", "--quiet", &full], LOCAL)
        .await
        .is_ok()
}

/// Whether branch `branch` of `repo` was ever published: it follows a remote branch, or a remote
/// has one of its name (renaming it then would break a pull request's link).
pub async fn published(repo: &Path, branch: &str) -> bool {
    // Allocated: the config key and the ref patterns, once per look.
    let key = format!("branch.{branch}.merge");
    if git(repo, &["config", "--get", &key], LOCAL).await.is_ok() {
        return true;
    }
    let pattern = format!("refs/remotes/*/{branch}");
    git(
        repo,
        &["for-each-ref", "--count=1", "--format=x", &pattern],
        LOCAL,
    )
    .await
    .is_ok_and(|out| !out.trim().is_empty())
}

/// The copy in `copy` on branch `from` goes by `to` from now on.
pub async fn rename_branch(copy: &Path, from: &str, to: &str) -> Result<(), GitError> {
    git(copy, &["branch", "-m", from, to], LOCAL)
        .await
        .map(drop)
}

/// Whether the copy in `copy` holds nothing its branch does not keep: no change, no untracked
/// file, its HEAD on a branch. A copy that does is never removed: that work is the user's.
pub async fn kept_by_branch(copy: &Path) -> bool {
    let on_branch = git(copy, &["symbolic-ref", "--quiet", "HEAD"], LOCAL)
        .await
        .is_ok();
    let clean = git(
        copy,
        &["status", "--porcelain", "--untracked-files=all"],
        LOCAL,
    )
    .await
    .is_ok_and(|out| out.trim().is_empty());
    on_branch && clean
}

/// Whether the copy in `copy` lacks only files its branch keeps, as a removal cut short leaves it:
/// every change git sees is a tracked file deleted (at least one), none added, changed or
/// untracked. Asked only of a copy whose link to its repository (`.git`) is still there: git
/// would look further up otherwise.
pub async fn only_deleted(copy: &Path) -> bool {
    git(
        copy,
        &["status", "--porcelain", "--untracked-files=all"],
        LOCAL,
    )
    .await
    .is_ok_and(|out| {
        let mut lines = out.lines().filter(|l| !l.is_empty()).peekable();
        lines.peek().is_some() && lines.all(|l| l.starts_with(" D"))
    })
}

/// The copy in `path` goes (its branch stays, with what was committed on it); a copy whose folder
/// is gone already is forgotten by `repo`. Git itself refuses a copy with changes or untracked
/// files (what it ignores, a build's output, goes with it); forced only past what blocks a clean
/// copy too (its submodules), once its branch is seen to keep all it holds.
pub async fn remove(repo: &Path, path: &Path) -> Result<(), GitError> {
    if path.exists() {
        let at = path.to_string_lossy();
        if let Err(e) = long(repo, &["worktree", "remove", &at]).await {
            if !kept_by_branch(path).await {
                return Err(e);
            }
            long(repo, &["worktree", "remove", "--force", &at]).await?;
        }
    }
    git(repo, &["worktree", "prune"], LOCAL).await.map(drop)
}

/// Where a new copy of `repo` starts: the remote's default branch as last fetched
/// (`origin/main`), which the local branch often lags; else the branch checked out; else `HEAD`.
pub async fn base_of(repo: &Path) -> String {
    if let Some(default) = crate::default_branch(repo).await {
        // Allocated: the base's name, once per copy.
        return format!("origin/{default}");
    }
    match git(repo, &["symbolic-ref", "--quiet", "--short", "HEAD"], LOCAL).await {
        // Owned: the name past git's output.
        Ok(b) if !b.trim().is_empty() => b.trim().to_string(),
        // Owned: the same, as no branch is checked out.
        _ => "HEAD".to_string(),
    }
}

/// The commit `rev` names in `repo`; None: none (a repository with no commit yet).
pub async fn commit_of(repo: &Path, rev: &str) -> Option<String> {
    // Allocated: git's `rev^{commit}`, once.
    let spec = format!("{rev}^{{commit}}");
    let out = git(repo, &["rev-parse", "--verify", "--quiet", &spec], LOCAL)
        .await
        .ok()?;
    // Owned: the id past git's output.
    Some(out.trim().to_string())
}

/// The remote's default branch fetched now, quietly (nothing may ask anything: nobody asked for
/// it), `FETCH` at most: a copy starts from what the remote has. False when it could not be
/// fetched (no remote, offline, too slow): the copy starts from the base as last fetched.
pub async fn fetch_base(repo: &Path) -> bool {
    let Some(default) = crate::default_branch(repo).await else {
        return false;
    };
    let mode = crate::act::fetch_mode(false, crate::act::own_ssh(repo).await);
    run(
        repo,
        &["fetch", "--quiet", "--no-auto-gc", "origin", &default],
        FETCH,
        mode,
    )
    .await
    .is_ok()
}

/// File `file` (a path from the repository's root) as committed at `rev`; None: not there.
pub async fn committed(repo: &Path, rev: &str, file: &str) -> Option<String> {
    // Allocated: git's `rev:path`, once.
    let spec = format!("{rev}:{file}");
    run(repo, &["show", &spec], LOCAL, Mode::Asked).await.ok()
}

/// The files of `repo` that git does not track (ignored ones included) and that the patterns of
/// `include` (gitignore syntax, a file of the repository) name: what a copy gets before its
/// setup (`.env`). Paths from the repository's root.
pub async fn included(repo: &Path, include: &Path) -> Vec<PathBuf> {
    // Allocated: git's option, once.
    let from = format!("--exclude-from={}", include.to_string_lossy());
    let Ok(out) = git(
        repo,
        &["ls-files", "--others", "--ignored", "-z", &from],
        LOCAL,
    )
    .await
    else {
        return Vec::new();
    };
    // Allocated: the paths, handed to the copying that follows.
    out.split('\0')
        .filter(|p| !p.is_empty())
        .map(PathBuf::from)
        .collect()
}

/// A copy of `repo` in `path` on a new branch `branch` that follows `remote_ref` (a branch only
/// the remote has, `origin/feature`): its pull and push go there.
pub async fn make_tracking(
    repo: &Path,
    path: &Path,
    branch: &str,
    remote_ref: &str,
) -> Result<(), GitError> {
    let at = path.to_string_lossy();
    long(
        repo,
        &["worktree", "add", "--track", "-b", branch, &at, remote_ref],
    )
    .await
    .map(drop)
}

/// Whether `rev` names something in `repo` (a remote branch `origin/feature`).
pub async fn exists(repo: &Path, rev: &str) -> bool {
    commit_of(repo, rev).await.is_some()
}

/// What the remote's `src` holds (a pull request's head: `pull/12/head`), fetched into branch
/// `branch` of `repo`, for the user who asked (their credentials, as their pull's), the branch
/// made or moved there only when nothing checked out stands on it.
pub async fn fetch_into(repo: &Path, src: &str, branch: &str) -> Result<(), GitError> {
    // Allocated: git's refspec, once.
    let spec = format!("{src}:refs/heads/{branch}");
    run(
        repo,
        &["fetch", "--quiet", "--no-auto-gc", "origin", &spec],
        crate::NETWORK,
        Mode::Asked,
    )
    .await
    .map(drop)
}

/// The main folder of the repository the copy in `copy` belongs to, and the branch checked out
/// there (None: a detached HEAD); None when `copy` is no linked copy (it is the main folder, or
/// no repository).
pub async fn main_of(copy: &Path) -> Option<(PathBuf, Option<String>)> {
    let out = git(copy, &["worktree", "list", "--porcelain"], LOCAL)
        .await
        .ok()?;
    // The main folder comes first, with its HEAD's branch on a line of its own.
    let block = out.split("\n\n").next()?;
    let main = block.lines().find_map(|l| l.strip_prefix("worktree "))?;
    let branch = block
        .lines()
        .find_map(|l| l.strip_prefix("branch refs/heads/"))
        // Owned: the name outlives git's output.
        .map(str::to_string);
    // Owned: as above.
    let main = PathBuf::from(main);
    let top = git(copy, &["rev-parse", "--show-toplevel"], LOCAL)
        .await
        .ok()?;
    let same = std::fs::canonicalize(&main).ok() == std::fs::canonicalize(top.trim()).ok();
    (!same).then_some((main, branch))
}

/// The branch checked out in `dir` (None: a detached HEAD, or no repository).
async fn branch_in(dir: &Path) -> Option<String> {
    let out = git(dir, &["symbolic-ref", "--quiet", "--short", "HEAD"], LOCAL)
        .await
        .ok()?;
    // Owned: the name past git's output.
    Some(out.trim().to_string()).filter(|b| !b.is_empty())
}

/// The branch checked out in the main folder `repo`, read from its `HEAD` file: no process, the
/// git panel asks at each look. Git itself when the file is not where a main folder keeps it, or
/// names a branch git never makes: a repository whose references are in a reftable keeps HEAD
/// there, its file naming `refs/heads/.invalid` (no part of a reference's name starts with a
/// dot).
async fn head_of(repo: &Path) -> Option<String> {
    // Allocated: the path looked at, once per look.
    let dot = repo.join(".git");
    let dir = match tokio::fs::metadata(&dot).await {
        Ok(m) if m.is_dir() => Some(dot),
        _ => None,
    };
    if let Some(dir) = dir
        && let Ok(head) = tokio::fs::read_to_string(dir.join("HEAD")).await
    {
        let branch = head.trim().strip_prefix("ref: refs/heads/");
        if !branch.is_some_and(|b| b.starts_with('.')) {
            return branch
                .filter(|b| !b.is_empty())
                // Owned: the name past the file's text.
                .map(str::to_string);
        }
    }
    branch_in(repo).await
}

/// The commits a copy on branch `own`, made at commit `at`, has to integrate into branch `into` of
/// its repository's main folder `repo`: its own commits since `at` that `into` has not (what the
/// remote brought in since, which `into` may lag, is no work of the copy's); None when `into` is
/// not the branch checked out there (the user moved to another one: the copy's work is not
/// offered to it), or is `own`. One process: the git panel asks at each look.
pub async fn integration_into(repo: &Path, own: &str, into: &str, at: &str) -> Option<u32> {
    if own == into || head_of(repo).await.as_deref() != Some(into) {
        return None;
    }
    // Allocated: git's range, once per look.
    let range = format!("refs/heads/{into}..refs/heads/{own}");
    let not_at = format!("^{at}");
    // Allocated: the few arguments, once per look.
    let mut args = vec!["rev-list", "--count", range.as_str()];
    if !at.is_empty() {
        args.push(&not_at);
    }
    let n = git(repo, &args, LOCAL).await.ok()?;
    n.trim().parse().ok()
}

/// The copy in `copy`'s branch merged into branch `into` of `main`, the folder it was made from,
/// from there; only while that branch is the one checked out there (else `OtherBranch`), and the
/// folder holds no change to a tracked file (else `MainChanged`: a merge taken back could not give
/// back what the user had staged), nor an operation of the user's left halfway (`MidOperation`):
/// nothing merged. On conflicts the merge is taken back, nothing is left half done, and git's
/// lines name the files.
pub async fn integrate(copy: &Path, main: &Path, into: &str) -> Result<(), GitError> {
    match head_of(main).await {
        Some(on) if on == into => {}
        Some(on) => return Err(GitError::OtherBranch(on)),
        None => return Err(GitError::NotACopy),
    }
    let own = branch_in(copy).await.ok_or(GitError::NotACopy)?;
    if crate::find(main)
        .await
        .is_ok_and(|repo| crate::operation(&repo.git_dir).is_some())
    {
        return Err(GitError::MidOperation);
    }
    let changed = git(
        main,
        &["status", "--porcelain", "--untracked-files=no"],
        LOCAL,
    )
    .await?;
    if !changed.trim().is_empty() {
        return Err(GitError::MainChanged);
    }
    let main = main.to_path_buf();
    let ours = commit_of(copy, "HEAD").await;
    let merged = git(&main, &["merge", "--no-edit", &own], HOOKS).await;
    let Err(e) = merged else { return Ok(()) };
    // Stopped in this merge (its MERGE_HEAD is the copy's commit): taken back, and its conflicts
    // named. Refused before it began (changes of the user's in the way): git's words, nothing to
    // take back. Stopped by a hook, with no conflict: taken back, git's words.
    let merging = commit_of(&main, "MERGE_HEAD").await;
    if merging.is_none() || merging != ours {
        return Err(e);
    }
    let files = git(&main, &["diff", "--name-only", "--diff-filter=U"], LOCAL).await;
    let _ = git(&main, &["merge", "--abort"], LOCAL).await;
    // Owned: the names outlive git's output (a few).
    let files: Vec<String> = match &files {
        Ok(out) => out
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .map(str::to_string)
            .collect(),
        Err(_) => Vec::new(),
    };
    if files.is_empty() {
        return Err(e);
    }
    Err(GitError::NotIntegrated(files))
}

/// The files of the copy in `copy` that a removal cut short deleted, brought back from its
/// commit. Only for a removal that began on a copy its branch kept whole: a file the user deleted
/// on purpose in a copy with work in it is never brought back (such a copy is never removed).
pub async fn bring_back(copy: &Path) -> Result<(), GitError> {
    let gone = git(copy, &["ls-files", "--deleted", "-z"], LOCAL).await?;
    // Borrowed: the paths, a slice of git's output; handed a hundred at a time (Windows bounds a
    // command line).
    let paths: Vec<&str> = gone.split('\0').filter(|p| !p.is_empty()).collect();
    for chunk in paths.chunks(100) {
        // Allocated: the few arguments, once per hundred files.
        let mut args = vec!["checkout", "--"];
        args.extend_from_slice(chunk);
        long(copy, &args).await?;
    }
    Ok(())
}

/// Branch `branch` of `repo` moved to `remote_ref` (`origin/feature`, just fetched), only when it
/// is behind it with nothing of its own and no folder has it checked out: a pull request's branch
/// the user once fetched starts a copy where the pull request is now. False: left as it is.
pub async fn fast_forward(repo: &Path, branch: &str, remote_ref: &str) -> bool {
    // Allocated: the ref's full name, once.
    let full = format!("refs/heads/{branch}");
    let can_forward = git(
        repo,
        &["merge-base", "--is-ancestor", &full, remote_ref],
        LOCAL,
    )
    .await
    .is_ok();
    let out = git(repo, &["worktree", "list", "--porcelain"], LOCAL).await;
    // Allocated: the line git writes for a folder on that branch, once.
    let line = format!("branch {full}");
    let checked_out = out.map_or(true, |o| o.lines().any(|l| l == line));
    if !can_forward || checked_out {
        return false;
    }
    let (Some(to), Some(from)) = (
        commit_of(repo, remote_ref).await,
        commit_of(repo, &full).await,
    ) else {
        return false;
    };
    // Moved only from where it was read: anyone else's move since is kept.
    git(repo, &["update-ref", &full, &to, &from], LOCAL)
        .await
        .is_ok()
}

/// Branch `branch` of `repo` deleted only if git says it is merged (`branch -d`): a branch whose
/// work lives on elsewhere; any other stays.
pub async fn drop_if_merged(repo: &Path, branch: &str) -> bool {
    git(repo, &["branch", "-d", branch], LOCAL).await.is_ok()
}

/// The remote's branch `branch` fetched now, for the user who asked (their credentials, as their
/// pull's): its remote-tracking branch (`origin/feature`) brought up to date. False when it could
/// not be (no remote, no such branch there): what was fetched last serves.
pub async fn fetch_branch(repo: &Path, branch: &str) -> bool {
    run(
        repo,
        &["fetch", "--quiet", "--no-auto-gc", "origin", branch],
        crate::NETWORK,
        Mode::Asked,
    )
    .await
    .is_ok()
}
