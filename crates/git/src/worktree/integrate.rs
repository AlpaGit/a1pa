//! A copy merged into its base as the first step of a sync: kept before it moves, recorded
//! when it stops, and left for the same resolver and safe giving up as a remote integration.

use std::path::Path;

use crate::hooks::{How, traced};
use crate::run::{Mode, git};
use crate::{GitError, HOOKS, LOCAL, Live, Phase, Progress, Synced};

/// Integrates the requested immutable `revision` into `main` on `into`, keeping HEAD before
/// any mutation. A branch moved in the copy meanwhile never adds unrequested commits. Unlike
/// `integrate`, conflicts stay recorded for the caller's resolver or `take_back`. The caller
/// notes `kept_ref(stamp)` before entering and holds the main repository's lock until this
/// returns; a merge runs to its end even if the caller closes.
pub async fn integrate_synced(
    revision: &str,
    main: &Path,
    into: &str,
    stamp: u64,
    done: &mut Synced,
    live: Live<'_>,
) -> Result<(), GitError> {
    match super::head_of(main).await {
        Some(on) if on == into => {}
        Some(on) => return Err(GitError::OtherBranch(on)),
        None => return Err(GitError::NotACopy),
    }
    let repo = crate::find(main).await?;
    if crate::operation(&repo.git_dir).is_some() {
        return Err(GitError::MidOperation);
    }
    // Changes to followed files and where HEAD is, by one git process.
    let s = crate::quick::quick_followed(&repo).await?;
    if !s.changes.is_empty() {
        return Err(GitError::MainChanged);
    }
    // Owned: compared with HEAD after the merge (an id).
    let before = s.oid.map(String::from);
    // Owned: the outcome keeps the backup's name and the branch past this call.
    let kept = crate::kept_ref(stamp);
    git(main, &["update-ref", &kept, "HEAD"], LOCAL).await?;
    // Owned until git starts: its reflog survives a crash before the engine records success.
    let action = action(&kept, revision);
    done.kept = Some(kept);
    crate::sync::tidy(main).await;
    // Owned: Undo keeps the branch after this call; borrowing `into` would not survive it.
    done.branch = into.to_owned();
    live(Progress::Phase(Phase::Integrating));
    let went = traced(
        main,
        &repo.git_dir,
        &["merge", "--no-edit", revision],
        HOOKS,
        Mode::Asked,
        live,
        How::SettledAs(&action),
    )
    .await;
    done.head = crate::head_of(main).await;
    // A timed out git is still running: never read a partial index as its record.
    if went.is_err() && went != Err(GitError::Timeout) {
        done.record = crate::record(main).await?;
    }
    done.integrated = before != done.head || done.record.is_some();
    match went {
        Err(GitError::Timeout) => Err(GitError::Timeout),
        Err(_) if crate::in_conflict(main).await => Err(GitError::Conflicts),
        result => result.map(drop),
    }
}

/// A completed merge whose final engine checkpoint was cut short. Only its latest exact
/// reflog transition is proof: a later commit, amend or checkout invalidates it. The caller
/// holds the repository lock; no branch or working file is changed here.
pub async fn completed_integration(
    main: &Path,
    into: &str,
    kept: &str,
    revision: &str,
) -> Option<(String, String)> {
    if super::head_of(main).await.as_deref() != Some(into) {
        return None;
    }
    let repo = crate::find(main).await.ok()?;
    if crate::operation(&repo.git_dir).is_some() {
        return None;
    }
    let before = crate::commit_of(main, kept).await?;
    let head = crate::head_of(main).await?;
    let log = git(
        main,
        &["reflog", "show", "-2", "--format=%H%x00%gs", "HEAD", "--"],
        LOCAL,
    )
    .await
    .ok()?;
    let mut lines = log.lines();
    let (now, message) = lines.next()?.split_once('\0')?;
    let (was, _) = lines.next()?.split_once('\0')?;
    // Owned for one comparison; borrowing cannot build the command's composite marker.
    let expected = action(kept, revision);
    let marked = message
        .strip_prefix(&expected)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with(':'));
    (marked && was == before && now == head && before != head).then_some((before, head))
}

fn action(kept: &str, revision: &str) -> String {
    // One marker owned by git's command or recovery comparison, never process-wide state.
    format!("a1pa-copy {kept} {revision}")
}
