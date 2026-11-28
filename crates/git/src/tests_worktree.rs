//! A conversation's working copy, against a real repository in a temporary folder (no network).
//! One test: each git process costs tens of milliseconds, and the steps share their repository.
use super::tests::{glance, repo, rt};
use super::worktree;
use super::*;
use crate::run::git;

/// A copy is made from the base on a new branch that follows nothing, its untracked files named
/// by `.worktreeinclude` listed, files a removal cut short took brought back, its branch renamed.
/// Its committed work is counted, then integrated into its base, never into another branch the
/// repository moved to; a conflict takes the merge back and names its file. A branch that only
/// lags another is brought to it, one checked out stays. With work its branch does not keep it
/// stays; removed, its branch stays with what was committed, and it is made again on it.
#[test]
fn a_copy_is_made_integrated_kept_and_made_again() {
    let rt = rt();
    let dir = tempfile::tempdir().expect("tempdir");
    let root = dir.path().join("work");
    let copy = dir.path().join("copies").join("bright-otter");
    std::fs::create_dir_all(&root).expect("dir");
    // A commit of all a folder holds, by git itself (the quick actions run more).
    let commit = |at: &std::path::Path, file: &str, text: &str| {
        std::fs::write(at.join(file), text).expect("write");
        let ok = crate::run::blocking_command()
            .args(["-c", "user.name=t", "-c", "user.email=t@example.invalid"])
            .args(["commit", "-qam", "c", "--no-verify"])
            .current_dir(at)
            .status()
            .is_ok_and(|s| s.success());
        assert!(ok, "commit in {at:?}");
    };
    rt.block_on(async {
        if !repo(&root).await {
            return;
        }
        std::fs::write(root.join(".env"), "KEY=1\n").expect("write");
        std::fs::write(root.join(".worktreeinclude"), ".env\n").expect("write");
        assert_eq!(
            worktree::base_of(&root).await,
            "main",
            "no remote: the branch"
        );
        git(&root, &["branch", "lagging"], LOCAL)
            .await
            .expect("branch");
        worktree::make(&root, &copy, "a1pa/bright-otter", "main")
            .await
            .expect("made");
        let s = glance(&copy).await;
        assert_eq!(s.head, Head::Branch("a1pa/bright-otter".into()));
        assert_eq!(s.upstream, None, "it follows nothing");
        assert!(!worktree::published(&root, "a1pa/bright-otter").await);
        let included = worktree::included(&root, &root.join(".worktreeinclude")).await;
        assert!(
            included.iter().any(|p| p == std::path::Path::new(".env")),
            "{included:?}"
        );
        // A name taken: nothing is left behind.
        assert!(
            worktree::make(
                &root,
                &dir.path().join("other"),
                "a1pa/bright-otter",
                "main"
            )
            .await
            .is_err()
        );
        assert!(worktree::has_branch(&root, "a1pa/bright-otter").await);
        // A removal cut short took a file: it comes back from the commit.
        let tracked = std::fs::read_dir(&copy)
            .expect("read")
            .flatten()
            .find(|e| e.path().is_file() && e.file_name() != ".git")
            .map(|e| e.file_name().to_string_lossy().to_string())
            .expect("a tracked file");
        std::fs::remove_file(copy.join(&tracked)).expect("remove");
        worktree::bring_back(&copy).await.expect("brought back");
        assert!(copy.join(&tracked).exists());
        worktree::rename_branch(&copy, "a1pa/bright-otter", "a1pa/fix-parser")
            .await
            .expect("renamed");

        // Where the copy began: what came before is no work of its own.
        let at = worktree::commit_of(&copy, "HEAD")
            .await
            .expect("its commit");
        commit(&copy, &tracked, "copy one\n");
        let into = |b: &'static str, at: String| {
            let root = root.clone();
            async move { worktree::integration_into(&root, "a1pa/fix-parser", b, &at).await }
        };
        assert_eq!(into("main", at.clone()).await, Some(1));
        let now = worktree::commit_of(&copy, "HEAD")
            .await
            .expect("its commit");
        assert_eq!(into("main", now).await, Some(0), "nothing since it began");
        assert_eq!(into("dev", at).await, None, "the repository is on main");
        assert_eq!(
            worktree::integrate(&copy, &root, "dev").await,
            Err(GitError::OtherBranch("main".into()))
        );
        // A change of the user's in the repository: nothing is merged, the change stays.
        std::fs::write(root.join(&tracked), "the user's\n").expect("write");
        assert_eq!(
            worktree::integrate(&copy, &root, "main").await,
            Err(GitError::MainChanged)
        );
        git(&root, &["checkout", "--", &tracked], LOCAL)
            .await
            .expect("put back");
        worktree::integrate(&copy, &root, "main")
            .await
            .expect("integrated");
        let main = std::fs::read_to_string(root.join(&tracked)).expect("read");
        assert_eq!(main, "copy one\n", "fast-forwarded into main");
        assert!(worktree::fast_forward(&root, "lagging", "main").await);
        assert_eq!(
            worktree::commit_of(&root, "lagging").await,
            worktree::commit_of(&root, "main").await
        );
        assert!(
            !worktree::fast_forward(&root, "main", "a1pa/fix-parser").await,
            "checked out"
        );
        // Both sides change one file: nothing is merged, and the file is named.
        commit(&copy, &tracked, "copy two\n");
        commit(&root, &tracked, "main two\n");
        let e = worktree::integrate(&copy, &root, "main").await.unwrap_err();
        assert_eq!(e, GitError::NotIntegrated(vec![tracked.clone()]));
        let left = git(
            &root,
            &["status", "--porcelain", "--untracked-files=no"],
            LOCAL,
        )
        .await
        .expect("status");
        assert_eq!(left.trim(), "", "taken back");

        std::fs::write(copy.join("fix.txt"), "fixed\n").expect("write");
        assert!(!worktree::kept_by_branch(&copy).await, "work not committed");
        assert!(
            worktree::remove(&root, &copy).await.is_err() && copy.join("fix.txt").exists(),
            "git refuses a copy with work in it"
        );
        act(&copy, &Op::Commit("Fix the parser".into()))
            .await
            .expect("commit");
        assert!(worktree::kept_by_branch(&copy).await);
        worktree::remove(&root, &copy).await.expect("removed");
        assert!(!copy.exists());
        // Its folder deleted by hand meanwhile: made again all the same.
        worktree::make_on(&root, &copy, "a1pa/fix-parser")
            .await
            .expect("made again");
        assert!(copy.join("fix.txt").exists());
    });
}

/// A repository whose references are in a reftable, whose `HEAD` file names no branch: the
/// branch checked out there is git's to say, and a copy's work is counted against it.
#[test]
fn a_reftable_repositorys_branch_is_read_by_git() {
    let rt = rt();
    let dir = tempfile::tempdir().expect("tempdir");
    let root = dir.path();
    rt.block_on(async {
        if !super::tests::has_git() {
            return;
        }
        let init = [
            "init",
            "--quiet",
            "--ref-format=reftable",
            "--initial-branch=main",
        ];
        // A git older than 2.45 makes no reftable: nothing to read then.
        if git(root, &init, LOCAL).await.is_err() {
            return;
        }
        let identity = ["-c", "user.name=t", "-c", "user.email=t@example.invalid"];
        let commit = ["commit", "--quiet", "--allow-empty", "--message", "base"];
        git(root, &[&identity[..], &commit[..]].concat(), LOCAL)
            .await
            .expect("commit");
        git(root, &["branch", "own"], LOCAL).await.expect("branch");
        assert_eq!(
            worktree::integration_into(root, "own", "main", "").await,
            Some(0)
        );
    });
}
