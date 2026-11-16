//! The operation itself given up, once what someone wrote is held: writing over nothing it did
//! not touch, and never left halfway where the next try could not finish it.

use std::path::Path;

use crate::run::GitError;
use crate::settled::git_settled;
use crate::snapshot::head_commit;
use crate::sync::tip;

/// What marks a rebase whose giving up began (its reset made): the next try finishes it rather
/// than take the rebase, its HEAD moved, for one someone changed. In the rebase's folder, which
/// git takes away with it.
const BEGUN: &str = "a1pa-giving-up";

/// Gives up the merge or rebase under way (`what`) without writing over anything the operation
/// did not touch: a merge by `merge --abort`; a rebase by going back to the commit it started
/// from by a reset that refuses rather than write over someone's change (`--merge`, where
/// `rebase --abort` writes over every file), then back on its branch and the rebase left. Past
/// the reset, what is left is finished now or at the next try (`finish_begun`): `Timeout` says
/// it waits for that try.
pub(super) async fn give_up(root: &Path, git_dir: &Path, what: &str) -> Result<(), GitError> {
    if what == "merge" {
        return git_settled(root, git_dir, &["merge", "--abort"], None)
            .await
            .map(drop);
    }
    let Some(rebase) = Rebase::read(git_dir) else {
        return Err(GitError::Stays(None));
    };
    // Allocated: the mark's path, once.
    let begun = rebase.dir.join(BEGUN);
    if std::fs::write(&begun, b"").is_err() {
        return Err(GitError::Stays(None));
    }
    let reset = ["reset", "--quiet", "--merge", rebase.from.as_str()];
    match git_settled(root, git_dir, &reset, None).await {
        Ok(_) => {}
        // Git still at work past its time: the mark stays for the try that finds it over.
        Err(GitError::Timeout) => return Err(GitError::Timeout),
        Err(e) => {
            let _ = std::fs::remove_file(&begun);
            return Err(e);
        }
    }
    match rebase.back_on_branch(root, git_dir).await {
        true => Ok(()),
        false => Err(GitError::Timeout),
    }
}

/// Finishes the giving up of a rebase that began (a1pa closed, or ended, past its reset): back on
/// its branch, the rebase left; still not (`Timeout`), it waits for the next try. One whose
/// reset was never made forgets it began.
pub(super) async fn finish_begun(root: &Path, git_dir: &Path) -> Result<(), GitError> {
    let Some(rebase) = Rebase::read(git_dir) else {
        return Ok(());
    };
    // Allocated: the mark's path, once a try.
    let begun = rebase.dir.join(BEGUN);
    if !begun.exists() {
        return Ok(());
    }
    if head_commit(root).await.as_deref() != Some(rebase.from.as_str()) {
        let _ = std::fs::remove_file(&begun);
        return Ok(());
    }
    match rebase.back_on_branch(root, git_dir).await {
        true => Ok(()),
        false => Err(GitError::Timeout),
    }
}

/// A rebase under way: its folder, the commit it started from, the branch it is on.
struct Rebase {
    dir: std::path::PathBuf,
    from: String,
    branch: String,
}

impl Rebase {
    fn read(git_dir: &Path) -> Option<Rebase> {
        // Allocated: each folder's path, two at most.
        let dir = ["rebase-merge", "rebase-apply"]
            .iter()
            .map(|d| git_dir.join(d))
            .find(|d| d.is_dir())?;
        // Read whole: a commit's id and the branch's name, a line each; owned past the files.
        let read = |name: &str| {
            std::fs::read_to_string(dir.join(name))
                .ok()
                .map(|s| s.trim().to_string())
        };
        let (from, branch) = (read("orig-head")?, read("head-name")?);
        Some(Rebase { dir, from, branch })
    }

    /// HEAD back on the branch where the rebase found it (as `rebase --abort` leaves it), then
    /// the rebase left; each step tried again a moment later (a lock another git held an
    /// instant). HEAD is already on the commit it started from. Answers whether all went: a step
    /// that still fails stops it there, the rebase and its mark kept for the next try.
    async fn back_on_branch(&self, root: &Path, git_dir: &Path) -> bool {
        if self.branch.starts_with("refs/heads/") {
            if tip(root, &self.branch).await.as_deref() != Some(self.from.as_str()) {
                let args = [
                    "update-ref",
                    "-m",
                    "a1pa: sync given up",
                    &self.branch,
                    &self.from,
                ];
                if !twice(root, git_dir, &args).await {
                    return false;
                }
            }
            let args = ["symbolic-ref", "HEAD", self.branch.as_str()];
            if !twice(root, git_dir, &args).await {
                return false;
            }
        }
        twice(root, git_dir, &["rebase", "--quit"]).await
    }
}

/// How long a step waits before it is tried again.
const AGAIN: std::time::Duration = std::time::Duration::from_millis(200);

/// `git args…` run to its end, tried again a moment later when it fails. Answers whether it went.
async fn twice(root: &Path, git_dir: &Path, args: &[&str]) -> bool {
    if git_settled(root, git_dir, args, None).await.is_ok() {
        return true;
    }
    tokio::time::sleep(AGAIN).await;
    git_settled(root, git_dir, args, None).await.is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::LOCAL;
    use crate::run::git;

    /// a1pa ends past the reset of a rebase it gives up: the next try finishes it, back on its
    /// branch, rather than take the rebase (its HEAD moved) for one someone changed.
    #[test]
    fn a_rebase_given_up_halfway_is_finished_at_the_next_try() {
        let rt = crate::tests::rt();
        let dir = tempfile::tempdir().expect("tempdir");
        rt.block_on(async {
            let root = dir.path();
            if !crate::tests::repo(root).await {
                return;
            }
            for (branch, text) in [("other", "other\n"), ("main", "main\n")] {
                if branch == "other" {
                    git(root, &["switch", "--quiet", "--create", "other"], LOCAL)
                        .await
                        .expect("branch");
                } else {
                    git(root, &["switch", "--quiet", "main"], LOCAL)
                        .await
                        .expect("back");
                }
                std::fs::write(root.join("a.txt"), text).expect("write");
                git(
                    root,
                    &["commit", "--quiet", "--all", "--message", branch],
                    LOCAL,
                )
                .await
                .expect("commit");
            }
            let kept = "refs/a1pa/before-9";
            git(root, &["update-ref", kept, "main"], LOCAL)
                .await
                .expect("kept");
            assert!(
                git(root, &["rebase", "--quiet", "other"], LOCAL)
                    .await
                    .is_err()
            );
            let rebase = Rebase::read(&root.join(".git")).expect("under way");
            // Its giving up began: its mark, its reset, then a1pa ended.
            std::fs::write(rebase.dir.join(BEGUN), b"").expect("mark");
            git(root, &["reset", "--quiet", "--merge", &rebase.from], LOCAL)
                .await
                .expect("reset");
            super::super::take_back(root, kept, None)
                .await
                .expect("finished");
            assert_eq!(crate::operation(&root.join(".git")), None);
            let on = git(root, &["symbolic-ref", "--short", "HEAD"], LOCAL).await;
            assert_eq!(on.expect("on a branch").trim(), "main");
            let text = std::fs::read_to_string(root.join("a.txt")).expect("read");
            assert_eq!(text, "main\n");
        });
    }
}
