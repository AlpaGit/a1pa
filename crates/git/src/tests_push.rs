//! The two traps of git's network commands: a first push that would exit 0 without its
//! upstream (against real repositories in temporary folders, no network), and a fetch that would
//! pack the repository behind the user's back.
use super::tests::{configure, glance, look, rev, rt, with_remote};
use super::*;
use crate::act::{fetch_args, follow};

/// Another writer holding `.git/config`'s lock, the way a concurrent `git config` or IDE does.
fn hold_config_lock(work: &Path) -> PathBuf {
    let lock = work.join(".git").join("config.lock");
    std::fs::write(&lock, "").expect("lock");
    lock
}

/// With the config locked, `push --set-upstream` would push, fail to write the upstream and
/// still exit 0. Ours pushes by refspec, so the branch is on the remote either way, and the
/// upstream it could not write is written by the next push.
#[test]
fn a_first_push_under_a_locked_config_still_ends_up_followed() {
    let rt = rt();
    let dir = tempfile::tempdir().expect("tempdir");
    rt.block_on(async {
        let Some((work, remote)) = with_remote(dir.path()).await else {
            return;
        };
        let lock = hold_config_lock(&work);
        act(&work, &Op::Push)
            .await
            .expect("the push itself goes through");
        assert_eq!(rev(&remote, "main").await, rev(&work, "HEAD").await);
        assert_eq!(glance(&work).await.upstream, None, "the lock kept it out");

        std::fs::remove_file(&lock).expect("unlock");
        // Nothing new to send: the push is a no-op on the remote, and it writes the upstream.
        act(&work, &Op::Push).await.expect("push again");
        let s = look(&work).await;
        assert_eq!(s.upstream.as_deref(), Some("origin/main"));
        assert_eq!((s.ahead, s.behind, s.next()), (0, 0, None));
    });
}

/// A lock that goes away within a second (another writer finishing) does not even need a second
/// push: the upstream is written as soon as the config is free.
#[test]
fn a_brief_lock_only_delays_the_upstream() {
    let rt = rt();
    let dir = tempfile::tempdir().expect("tempdir");
    rt.block_on(async {
        let Some((work, _remote)) = with_remote(dir.path()).await else {
            return;
        };
        git(
            &work,
            &["push", "--quiet", "origin", "HEAD:refs/heads/main"],
            LOCAL,
        )
        .await
        .expect("push");
        let lock = hold_config_lock(&work);
        let release = tokio::spawn(async move {
            tokio::time::sleep(std::time::Duration::from_millis(250)).await;
            std::fs::remove_file(&lock).expect("unlock");
        });
        follow(&work, "main", "origin").await;
        release.await.expect("released");
        assert_eq!(glance(&work).await.upstream.as_deref(), Some("origin/main"));
    });
}

/// A first push asked for by the user writes what `push --set-upstream` writes, including the
/// rebase setting a user with `branch.autoSetupRebase` expects.
#[test]
fn a_first_push_follows_like_set_upstream_would() {
    let rt = rt();
    let dir = tempfile::tempdir().expect("tempdir");
    rt.block_on(async {
        let Some((work, _remote)) = with_remote(dir.path()).await else {
            return;
        };
        configure(&work.join(".git"), "[branch]\n\tautoSetupRebase = always\n");
        act(&work, &Op::Create("feat".into()))
            .await
            .expect("branch");
        act(&work, &Op::Push).await.expect("publish");
        // What the first push wrote of the branch's settings, read at once.
        let args = ["config", "--get-regexp", "^branch\\.feat\\."];
        let written = git(&work, &args, LOCAL)
            .await
            .expect("the branch's settings");
        let mut written: Vec<&str> = written.lines().map(str::trim).collect();
        written.sort_unstable();
        assert_eq!(
            written,
            [
                "branch.feat.merge refs/heads/feat",
                "branch.feat.rebase true",
                "branch.feat.remote origin",
            ]
        );
        assert_eq!(glance(&work).await.upstream.as_deref(), Some("origin/feat"));
    });
}

/// Every fetch, the background one and the one before a first pull, says `--no-auto-gc` (git
/// accepts it: the fetches of the other tests go through with it).
#[test]
fn a_fetch_never_runs_gc_behind_it() {
    assert!(fetch_args(None).contains(&"--no-auto-gc"));
    let with = fetch_args(Some("origin"));
    assert!(with.contains(&"--no-auto-gc"));
    assert_eq!(with.last(), Some(&"origin"));
}

/// What a pull request of a branch would hold: its commits since the remote's default branch,
/// oldest first, and what they change; the branch is ahead by them, and follows no remote before
/// its first push.
#[test]
fn a_branch_reads_as_its_pull_request() {
    let rt = rt();
    let dir = tempfile::tempdir().expect("tempdir");
    rt.block_on(async {
        let Some((work, _remote)) = with_remote(dir.path()).await else {
            return;
        };
        act(&work, &Op::Push).await.expect("publish");
        let head = [
            "symbolic-ref",
            "refs/remotes/origin/HEAD",
            "refs/remotes/origin/main",
        ];
        git(&work, &head, LOCAL).await.expect("origin/HEAD");
        act(&work, &Op::Create("feat".into()))
            .await
            .expect("branch");
        for (file, subject) in [("a.txt", "Add a"), ("b.txt", "Add b")] {
            std::fs::write(work.join(file), "new line\n").expect("write");
            git(&work, &["add", "--all"], LOCAL).await.expect("add");
            git(&work, &["commit", "--quiet", "--message", subject], LOCAL)
                .await
                .expect("commit");
        }
        assert_eq!(default_branch(&work).await.as_deref(), Some("main"));
        assert_eq!(ahead_of_default(&work).await, Some(2));
        assert!(!follows_remote(&work, "feat").await);
        let input = pr_input(&work, None, 10_000).await.expect("input");
        let subjects: Vec<&str> = input.commits.iter().map(|c| c.trim()).collect();
        assert_eq!(subjects, ["Add a", "Add b"]);
        assert!(input.diff.contains("b.txt") && input.diff.contains("+new line"));
    });
}
