//! The quick actions. Each one does what the user would type, plus the setup that would
//! otherwise stop them (an upstream to follow, a branch to create on the remote).

use std::path::Path;

use crate::live::{Live, Phase, Progress, git_live};
use crate::run::{Mode, git, run};
use crate::{GitError, HOOKS, Head, LOCAL, NETWORK, Op, Operation, Repo, find};

/// Runs a quick action in a folder's repository.
pub async fn act(folder: &Path, op: &Op) -> Result<(), GitError> {
    act_live(folder, op, &|_| {}).await
}

/// Runs a quick action, telling `live` its phases and what git and the user's hooks write as
/// they write it (a commit, a push, a pull: what may take a while).
pub async fn act_live(folder: &Path, op: &Op, live: Live<'_>) -> Result<(), GitError> {
    if *op == Op::Init {
        return git(folder, &["init", "--quiet"], LOCAL).await.map(drop);
    }
    let repo = find(folder).await?;
    let root = repo.root.as_path();
    match op {
        Op::Init => Ok(()),
        Op::Fetch => fetch(root, false).await,
        Op::Refresh => fetch(root, true).await,
        Op::Pull => pull(&repo, live).await,
        Op::Push => push(&repo, live).await,
        Op::Commit(message) => commit(&repo, message, live).await,
        // Nothing is pushed unless the commit went through; once it has, a failed push leaves it
        // in place and says so.
        Op::CommitPush(message) => {
            commit(&repo, message, live).await?;
            push(&repo, live)
                .await
                .map_err(|e| GitError::NotPushed(Box::new(e)))
        }
        Op::Switch(name) => git(root, &["switch", "--quiet", name], LOCAL)
            .await
            .map(drop),
        Op::Create(name) => git(root, &["switch", "--quiet", "--create", name], LOCAL)
            .await
            .map(drop),
        Op::UndoCreate { name, back } => undo_create(&repo, name, back).await,
        Op::Abort => {
            let what = match crate::operation(&repo.git_dir) {
                Some(Operation::Merge) => "merge",
                Some(Operation::Rebase) => "rebase",
                Some(Operation::CherryPick) => "cherry-pick",
                Some(Operation::Revert) => "revert",
                None => return Ok(()),
            };
            git(root, &[what, "--abort"], LOCAL).await.map(drop)
        }
        Op::Restore(snap) => crate::snapshot::restore(&repo, snap).await,
        Op::Unsync(done) => crate::unsync::undo(root, done, crate::stamp_now(), live).await,
        Op::PushOver(expect) => crate::unsync::push_over(root, expect, live).await,
        Op::Uncommit(oid) => crate::uncommit::uncommit(&repo, oid).await,
        Op::Recommit(oid) => crate::uncommit::recommit(&repo, oid).await,
        Op::SetAside { path, stamp } => crate::aside::set_aside(&repo, path, *stamp).await,
        Op::BringBack { path, stamp } => crate::aside::bring_back(&repo, path, *stamp).await,
        // Only a copy integrates, into the branch it was made from (the engine, which knows
        // it): nothing is merged elsewhere.
        Op::Integrate => Err(GitError::NotACopy),
    }
}

/// What the remote has. Unasked, it never shows a window or a prompt: credentials that need the
/// user wait for their own action. Asked, it runs as their pull does.
async fn fetch(root: &Path, asked: bool) -> Result<(), GitError> {
    if git(root, &["remote"], LOCAL).await?.trim().is_empty() {
        return Ok(());
    }
    let own_ssh = !asked && own_ssh(root).await;
    run(root, &fetch_args(None), NETWORK, fetch_mode(asked, own_ssh))
        .await
        .map(drop)
}

/// Whether the user has an SSH command of their own (then a quiet fetch leaves it as it is).
pub(crate) async fn own_ssh(root: &Path) -> bool {
    std::env::var_os("GIT_SSH_COMMAND").is_some()
        || std::env::var_os("GIT_SSH").is_some()
        || git(root, &["config", "--get", "core.sshCommand"], LOCAL)
            .await
            .is_ok()
}

/// A fetch never runs `gc --auto` behind it: a gc that fails or is killed halfway leaves
/// `tmp_pack_*` files in the user's repository, and a background look has no business packing it.
pub(crate) fn fetch_args(remote: Option<&str>) -> Vec<&str> {
    let mut args = vec!["fetch", "--quiet", "--no-auto-gc"];
    args.extend(remote);
    args
}

/// Who a fetch runs for: the user who asked, or nobody (then SSH is told never to ask, unless
/// the user has an SSH command of their own).
pub(crate) fn fetch_mode(asked: bool, own_ssh: bool) -> Mode {
    if asked {
        Mode::Asked
    } else {
        Mode::Background {
            batch_ssh: !own_ssh,
        }
    }
}

/// Takes back a branch just created: HEAD goes back where it was, and the branch goes unless
/// something was committed on it since (that work stays on its branch).
async fn undo_create(repo: &Repo, name: &str, back: &Head) -> Result<(), GitError> {
    let root = repo.root.as_path();
    let head = crate::quick::quick(repo).await?.head;
    let on_it = matches!(&head, Head::Branch(n) | Head::Unborn(n) if n == name);
    let base = match back {
        Head::Branch(b) => format!("refs/heads/{b}"),
        Head::Detached(sha) => sha.clone(),
        // Made in a repository without commits: it has no commit either, unless one was made on
        // it since, which then stays where it is.
        Head::Unborn(b) => {
            if matches!(&head, Head::Unborn(n) if n == name) {
                let to = format!("refs/heads/{b}");
                git(root, &["symbolic-ref", "HEAD", &to], LOCAL).await?;
            }
            return Ok(());
        }
    };
    if on_it {
        match back {
            Head::Branch(b) => git(root, &["switch", "--quiet", b], LOCAL).await?,
            _ => git(root, &["switch", "--quiet", "--detach", &base], LOCAL).await?,
        };
    }
    let branch = format!("refs/heads/{name}");
    // Already gone (deleted in a terminal meanwhile): nothing left to take back.
    if git(root, &["rev-parse", "--verify", "--quiet", &branch], LOCAL)
        .await
        .is_err()
    {
        return Ok(());
    }
    let own = git(
        root,
        &["rev-list", "--count", &format!("{base}..{branch}"), "--"],
        LOCAL,
    )
    .await?;
    if own.trim() == "0" {
        git(
            root,
            &["branch", "--quiet", "--delete", "--force", name],
            LOCAL,
        )
        .await?;
    }
    Ok(())
}

async fn push(repo: &Repo, live: Live<'_>) -> Result<(), GitError> {
    let root = repo.root.as_path();
    let s = crate::quick::quick(repo).await?;
    // The user's pre-push hooks run inside it: their time, not the network's.
    live(Progress::Phase(Phase::Pushing));
    if s.upstream.is_some() {
        return git_live(root, &["push", "--quiet"], HOOKS, live)
            .await
            .map(drop);
    }
    // The first push of a branch creates it on the remote and follows it.
    let remote = first_remote(root).await?;
    let Head::Branch(name) = &s.head else {
        // No branch to follow: git says why in its own words.
        return git_live(root, &["push", "--quiet", &remote, "HEAD"], HOOKS, live)
            .await
            .map(drop);
    };
    // Not `--set-upstream`: it exits 0 without writing the upstream when another writer holds
    // the config lock. The branch goes by an explicit refspec, and the upstream is written after.
    let refspec = format!("HEAD:refs/heads/{name}");
    let args = ["push", "--quiet", "--", &remote, &refspec];
    git_live(root, &args, HOOKS, live).await?;
    follow(root, name, &remote).await;
    Ok(())
}

/// Writes the upstream a first push would have set. The push already went through, so a config
/// still locked after a few tries is no failure: the branch then has no upstream, and its next
/// push takes this path again and writes it.
pub(crate) async fn follow(root: &Path, name: &str, remote: &str) {
    for attempt in 0..FOLLOW_TRIES {
        if attempt > 0 {
            tokio::time::sleep(FOLLOW_PAUSE).await;
        }
        if write_upstream(root, name, remote).await.is_ok() {
            return;
        }
    }
}

const FOLLOW_TRIES: u32 = 5;
const FOLLOW_PAUSE: std::time::Duration = std::time::Duration::from_millis(200);

async fn write_upstream(root: &Path, name: &str, remote: &str) -> Result<(), GitError> {
    // The merge ref first: without a remote, git ignores it, so losing the second write leaves
    // no upstream rather than a wrong one.
    let merge = format!("refs/heads/{name}");
    git(
        root,
        &["config", &format!("branch.{name}.merge"), &merge],
        LOCAL,
    )
    .await?;
    git(
        root,
        &["config", &format!("branch.{name}.remote"), remote],
        LOCAL,
    )
    .await?;
    // What `push --set-upstream` sets too, for a user who asked for it.
    let rebase = git(root, &["config", "--get", "branch.autoSetupRebase"], LOCAL)
        .await
        .unwrap_or_default();
    if matches!(rebase.trim(), "always" | "remote") {
        git(
            root,
            &["config", &format!("branch.{name}.rebase"), "true"],
            LOCAL,
        )
        .await?;
    }
    Ok(())
}

async fn pull(repo: &Repo, live: Live<'_>) -> Result<(), GitError> {
    let root = repo.root.as_path();
    let s = crate::quick::quick(repo).await?;
    live(Progress::Phase(Phase::Pulling));
    if s.upstream.is_none() {
        // A branch with a namesake on the remote follows it, then pulls: nothing to set up.
        let Head::Branch(name) = &s.head else {
            return Err(GitError::NoUpstream);
        };
        let remote = first_remote(root).await?;
        let tracked = format!("{remote}/{name}");
        git(root, &fetch_args(Some(&remote)), NETWORK).await?;
        if git(
            root,
            &[
                "rev-parse",
                "--verify",
                "--quiet",
                &format!("refs/remotes/{tracked}"),
            ],
            LOCAL,
        )
        .await
        .is_err()
        {
            return Err(GitError::NoUpstream);
        }
        git(
            root,
            &["branch", &format!("--set-upstream-to={tracked}")],
            LOCAL,
        )
        .await?;
    }
    // Diverged branches with no `pull.rebase` set: git would stop and ask how to reconcile.
    // A merge is what git did for years by default, and it rewrites nothing.
    let mut args = vec!["pull", "--quiet", "--no-edit"];
    if git(root, &["config", "--get", "pull.rebase"], LOCAL)
        .await
        .is_err()
    {
        args.push("--no-rebase");
    }
    git_live(root, &args, NETWORK, live).await.map(drop)
}

async fn commit(repo: &Repo, message: &str, live: Live<'_>) -> Result<(), GitError> {
    let root = repo.root.as_path();
    let s = crate::quick::quick(repo).await?;
    if s.conflicts() > 0 {
        return Err(GitError::Conflicts);
    }
    // What the user staged is what they mean to commit; with nothing staged, or to finish a
    // merge, everything goes.
    if s.staged() == 0 || s.operation.is_some() {
        live(Progress::Phase(Phase::Staging));
        git(root, &["add", "--all"], LOCAL).await?;
    }
    live(Progress::Phase(Phase::Committing));
    let mut args = vec!["commit", "--quiet"];
    if message.trim().is_empty() {
        // Git's own message for the merge, without the list of conflicts it adds as comments.
        args.extend(["--no-edit", "--cleanup=strip"]);
    } else {
        args.extend(["--message", message]);
    }
    // The user's hooks run now: what they write is told as it comes.
    git_live(root, &args, HOOKS, live).await.map(drop)
}

/// The remote to push to: `origin` when there is one, else the first.
pub(crate) async fn first_remote(root: &Path) -> Result<String, GitError> {
    let out = git(root, &["remote"], LOCAL).await?;
    let remotes: Vec<&str> = out
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect();
    remotes
        .iter()
        .find(|r| **r == "origin")
        .or(remotes.first())
        .map(|r| r.to_string())
        .ok_or(GitError::NoRemote)
}
