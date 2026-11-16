//! A sync taken back (Undo), and a push over a branch the user rewrote.

use std::path::Path;

use crate::act::fetch_args;
use crate::live::{Live, Phase, Progress};
use crate::run::{Mode, git};
use crate::sync::{Settings, Synced, push, sync_as, tip};
use crate::{GitError, Head, LOCAL, NETWORK, find};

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
    let s = crate::quick::quick(&repo).await?;
    // Owned: compared with the commit the sync left, a short id.
    let here = s.oid.as_deref().map(str::to_string);
    if s.operation.is_some() {
        return Err(GitError::MidOperation);
    }
    if !matches!(&s.head, Head::Branch(b) if *b == done.branch) || here != done.head {
        return Err(GitError::Moved);
    }
    let Some(head) = here else {
        return Err(GitError::Moved);
    };
    // A push stopped while it may have reached the remote: what the remote has now, fetched on
    // the user's gesture, says whether it went.
    let landed = match &done.unsure {
        Some(u) => {
            let args = fetch_args(Some(&u.remote));
            crate::run::run(root, &args, NETWORK, Mode::Asked).await?;
            tip(root, &u.at).await.as_deref() == Some(head.as_str())
        }
        None => false,
    };
    let pushed = done.pushed || landed;
    let publishes = done.unsure.as_ref().is_some_and(|u| u.publishes);
    let published = done.published || (landed && publishes);
    match (&done.was, &done.kept) {
        (Some(was), _) if pushed => {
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
            let mut went = sync_as(folder, stamp, &mut undone, true, live, &|| false).await;
            // Stopped halfway (conflicts, a merge a hook would not commit, a rebase that stopped):
            // given up, nothing left halfway.
            if went.is_err()
                && let Some(kept) = &undone.kept
            {
                // Nothing left halfway: the remote's new commits stay out, the undoing one in,
                // and it goes with the next sync (whose models resolve the conflicts).
                // The held versions someone wrote over meanwhile go beside their files; the Undo's
                // own line says it goes with the next sync (no room for them there).
                went = crate::give_up::take_back(
                    folder,
                    kept,
                    undone.record.as_ref(),
                    &mut Vec::new(),
                )
                .await
                .and(Err(GitError::NextSync));
            }
            if !undone.pushed {
                // Boxed: the error carries its words.
                let why = went.err().unwrap_or(GitError::NextSync);
                return Err(GitError::NotPushed(Box::new(why)));
            }
        }
        _ if published => {
            if done.remote.is_empty() {
                return Err(GitError::NoUpstream);
            }
            // Allocated: the lease and the deletion, once.
            let lease = format!("--force-with-lease=refs/heads/{}:{head}", done.branch);
            let gone = format!(":refs/heads/{}", done.branch);
            let args = ["push", "--quiet", &lease, "--", &done.remote, &gone];
            push(root, &repo.git_dir, &args, Mode::Asked, live, &|| false).await?;
            // It followed what it made, or what it followed before it stays followed.
            if tip(root, "@{upstream}").await.is_none() {
                let _ = git(root, &["branch", "--unset-upstream"], LOCAL).await;
            }
            // What it integrated before publishing (a branch behind the one it follows) goes
            // too: the whole sync is taken back.
            if done.integrated
                && let Some(kept) = &done.kept
            {
                git(root, &["reset", "--quiet", "--keep", kept], LOCAL).await?;
            }
        }
        (_, Some(kept)) => {
            git(root, &["reset", "--quiet", "--keep", kept], LOCAL).await?;
        }
        _ => {}
    }
    Ok(())
}

/// The Undo of a sync as the panel runs it: `unsync`, the undoing commit's subject naming the
/// branch, `stamp` naming where HEAD is kept should it integrate again (`stamp_now`).
pub async fn undo(root: &Path, done: &Synced, stamp: u64, live: Live<'_>) -> Result<(), GitError> {
    // Allocated: the subject, once.
    let subject = format!("Revert the push to {}", done.branch);
    unsync(root, done, &subject, stamp, live).await
}

/// The stamp of an Undo made now (`undo`).
pub fn stamp_now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

/// Pushes the branch over the remote's branch it follows, which the user rewrote: on their
/// gesture (their credentials, their windows), only to the branch of its own name on the remote
/// it follows (the one a sync holds as rewritten: never a branch of another name), and only
/// while that branch is still at `expect`; a remote that moved since refuses it, and nothing of
/// anyone's is lost.
pub(crate) async fn push_over(root: &Path, expect: &str, live: Live<'_>) -> Result<(), GitError> {
    let repo = find(root).await?;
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
    push(root, &repo.git_dir, &args, Mode::Asked, live, &|| false).await
}
