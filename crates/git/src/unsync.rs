//! A sync taken back (Undo), a push over a branch the user rewrote, and an integration given up
//! without losing what was changed meanwhile.

use std::path::Path;

use crate::live::{Live, Phase, Progress};
use crate::run::{Mode, git};
use crate::sync::{Settings, Synced, push, sync_as, tip};
use crate::{GitError, Head, LOCAL, Operation, find, status};

/// Takes a sync back (Undo), on the user's gesture (their credentials and windows). While
/// nothing went to the remote: the branch back on the commit kept before it (`reset --keep`: a
/// change made since stays, and one it would overwrite refuses it all). Once pushed: a commit of
/// its own on top, which brings the files back to what the remote's branch had before (what the
/// push sent is taken off the remote, never by a rewrite), pushed in turn; its subject is
/// `subject`. A branch it published goes from the remote again, only while the remote has it
/// where it was put (`--force-with-lease`), and follows nothing any more. The branch moved
/// since: nothing (`Moved`). The undoing commit made but not pushed (the remote out of reach,
/// moved on with conflicts, changes under way): `NotPushed`, the commit goes with the next sync.
pub async fn unsync(
    folder: &Path,
    done: &Synced,
    subject: &str,
    stamp: u64,
    live: Live<'_>,
) -> Result<(), GitError> {
    let repo = find(folder).await?;
    let root = repo.root.as_path();
    let s = status(&repo).await?;
    let here = crate::snapshot::head_commit(root).await;
    if s.operation.is_some() {
        return Err(GitError::MidOperation);
    }
    if !matches!(&s.head, Head::Branch(b) if *b == done.branch) || here != done.head {
        return Err(GitError::Moved);
    }
    let Some(head) = here else {
        return Err(GitError::Moved);
    };
    match (&done.was, &done.kept) {
        (Some(was), _) if done.pushed => {
            // Allocated: the tree's name, once.
            let tree = format!("{was}^{{tree}}");
            let made = git(
                root,
                &["commit-tree", &tree, "-p", &head, "-m", subject],
                LOCAL,
            )
            .await?;
            git(root, &["reset", "--quiet", "--keep", made.trim()], LOCAL).await?;
            let mut undone = Synced::default();
            let went = sync_as(folder, stamp, &mut undone, true, live).await;
            if went == Err(GitError::Conflicts)
                && let Some(kept) = &undone.kept
            {
                // Nothing left halfway: the remote's new commits stay out, the undoing one in.
                take_back(folder, kept, &[]).await?;
            }
            if !undone.pushed {
                // Owned and boxed: the error carries its words.
                let why = went.err().unwrap_or(GitError::Failed(
                    "the commit that takes it back waits for the next sync".into(),
                ));
                return Err(GitError::NotPushed(Box::new(why)));
            }
        }
        _ if done.published => {
            if done.remote.is_empty() {
                return Err(GitError::NoUpstream);
            }
            // Allocated: the lease and the deletion, once.
            let lease = format!("--force-with-lease=refs/heads/{}:{head}", done.branch);
            let gone = format!(":refs/heads/{}", done.branch);
            let args = ["push", "--quiet", &lease, "--", &done.remote, &gone];
            push(root, &args, Mode::Asked, live).await?;
            // It followed what it made, or what it followed before it stays followed.
            if tip(root, "@{upstream}").await.is_none() {
                let _ = git(root, &["branch", "--unset-upstream"], LOCAL).await;
            }
        }
        (_, Some(kept)) => {
            git(root, &["reset", "--quiet", "--keep", kept], LOCAL).await?;
        }
        _ => {}
    }
    Ok(())
}

/// The Undo of a sync as the panel runs it: `unsync` at this moment, the undoing commit's
/// subject naming the branch.
pub(crate) async fn undo(root: &Path, done: &Synced, live: Live<'_>) -> Result<(), GitError> {
    // Allocated: the subject, once.
    let subject = format!("Revert the push to {}", done.branch);
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64);
    unsync(root, done, &subject, stamp, live).await
}

/// Pushes the branch over the remote's branch it follows, which the user rewrote: on their
/// gesture (their credentials, their windows), only to the branch of its own name on the remote
/// it follows (the one a sync holds as rewritten: never a branch of another name), and only
/// while that branch is still at `expect`; a remote that moved since refuses it, and nothing of
/// anyone's is lost.
pub(crate) async fn push_over(root: &Path, expect: &str, live: Live<'_>) -> Result<(), GitError> {
    let Ok(name) = git(root, &["symbolic-ref", "--quiet", "--short", "HEAD"], LOCAL).await else {
        return Err(GitError::NoUpstream);
    };
    let name = name.trim();
    let set = Settings::read(root, name).await;
    if !set.pushes_to_upstream(name) {
        return Err(GitError::NoUpstream);
    }
    live(Progress::Phase(Phase::Pushing));
    // Allocated: the lease and the refspec, once.
    let lease = format!("--force-with-lease=refs/heads/{name}:{expect}");
    let refspec = format!("HEAD:refs/heads/{name}");
    let args = ["push", "--quiet", &lease, "--", &set.remote, &refspec];
    push(root, &args, Mode::Asked, live).await
}

/// Gives up the merge or rebase of a sync under way in `folder`'s repository (the one that
/// started from `kept`, the reference HEAD was kept under; any other operation is the user's,
/// left alone: `MidOperation`), keeping what was written meanwhile: a file changed outside the
/// conflicts (an agent at work, the user's editor), and a file in conflict someone wrote since
/// git left it (resolved by hand, `resolved` aside: those a model wrote for the sync). Their
/// bytes are read first, put back to what the operation left (git refuses to give up over them
/// otherwise), the operation given up, then the bytes written back, every one of them, creating
/// its folders; a file that cannot be read (a submodule) is left to git.
pub async fn take_back(folder: &Path, kept: &str, resolved: &[&str]) -> Result<(), GitError> {
    let repo = find(folder).await?;
    let root = repo.root.as_path();
    let what = match crate::operation(&repo.git_dir) {
        Some(Operation::Merge) => "merge",
        Some(Operation::Rebase) => "rebase",
        Some(Operation::CherryPick | Operation::Revert) => return Err(GitError::MidOperation),
        None => return Ok(()),
    };
    if !started_from(&repo.git_dir, what, root, kept).await {
        return Err(GitError::MidOperation);
    }
    let changed = git(root, &["diff", "--name-only", "-z"], LOCAL).await?;
    let unmerged = git(root, &["ls-files", "-u", "-z"], LOCAL).await?;
    // The paths in conflict, from their index entries (`<mode> <object> <stage>\t<path>`).
    let conflicted = |p: &str| {
        unmerged
            .split('\0')
            .filter_map(|e| e.split_once('\t'))
            .any(|(_, path)| path == p)
    };
    // Each path to keep: changed outside the conflicts, or in conflict and no longer as git
    // left it (no model of the sync wrote it).
    let mut keep: Vec<&str> = Vec::new();
    for p in changed.split('\0').filter(|p| !p.is_empty()) {
        let ours = resolved.contains(&p);
        let left = conflicted(p) && crate::both::as_git_left(root, p, &unmerged).await;
        if !ours && !left && !keep.contains(&p) {
            keep.push(p);
        }
    }
    // What each holds (None: gone), read once; a folder (a submodule) is git's, and so is a
    // file that cannot be read (locked, no rights): never taken for one deleted.
    let held: Vec<(&str, Option<Vec<u8>>)> = keep
        .into_iter()
        .filter(|p| !root.join(p).is_dir())
        .filter_map(|p| match std::fs::read(root.join(p)) {
            Ok(bytes) => Some((p, Some(bytes))),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Some((p, None)),
            Err(_) => None,
        })
        .collect();
    // Back to what the operation left, so that git gives it up; in conflict, its stage 2.
    for (p, _) in &held {
        let args = ["--literal-pathspecs", "checkout", "--ours", "--", p];
        if git(root, &args, LOCAL).await.is_err() {
            let _ = git(root, &["--literal-pathspecs", "checkout", "--", p], LOCAL).await;
        }
    }
    let gave_up = git(root, &[what, "--abort"], LOCAL).await;
    // Every one written back before any failure is said.
    let mut failed = None;
    for (path, bytes) in &held {
        let at = root.join(path);
        let put = match bytes {
            Some(b) => at
                .parent()
                .map_or(Ok(()), std::fs::create_dir_all)
                .and_then(|()| std::fs::write(&at, b)),
            None if at.is_file() => std::fs::remove_file(&at),
            None => Ok(()),
        };
        if let Err(e) = put {
            // Owned: the system's words, in the error.
            failed.get_or_insert_with(|| GitError::System(e.to_string()));
        }
    }
    gave_up?;
    failed.map_or(Ok(()), Err)
}

/// Whether the merge or rebase under way (`what`) started from the commit `kept` names: the
/// sync's own, not one of the user's.
async fn started_from(git_dir: &Path, what: &str, root: &Path, kept: &str) -> bool {
    let from = match what {
        "rebase" => ["rebase-merge", "rebase-apply"]
            .iter()
            .find_map(|d| std::fs::read_to_string(git_dir.join(d).join("orig-head")).ok()),
        _ => std::fs::read_to_string(git_dir.join("ORIG_HEAD")).ok(),
    };
    let Some(from) = from else { return false };
    tip(root, kept)
        .await
        .is_some_and(|k| k.trim() == from.trim())
}
