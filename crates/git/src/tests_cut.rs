//! A sync cut short, against a local remote: a1pa ended between git stopping on its merge and
//! the merge's record (taken again from what git left, or the merge kept as it is when that is
//! no longer so); a push stopped once the remote took it (its Undo learns where it went); a
//! first publication to the remote the user pushes to, taken back from there.

use super::tests::{clone, published, rev, rt};
use super::*;
use crate::run::git;

/// Our commit of `file`, made with plain git.
async fn commit_ours(work: &Path, file: &str, text: &[u8]) {
    std::fs::write(work.join(file), text).expect("write");
    git(work, &["add", "--all"], LOCAL).await.expect("add");
    git(work, &["commit", "--quiet", "--message", file], LOCAL)
        .await
        .expect("commit");
}

/// a1pa ends while git stops its merge on a conflict, before the merge is recorded: the record
/// is taken again from what git left (a file in conflict not as git left it would keep the merge
/// as it is), and a file the merge brought and someone changed since is kept when the merge is
/// given up.
#[test]
fn a_merge_cut_before_its_record_is_given_up_from_what_git_left() {
    let rt = rt();
    let dir = tempfile::tempdir().expect("tempdir");
    rt.block_on(async {
        let Some((work, _)) = published(dir.path()).await else {
            return;
        };
        let other = clone(dir.path(), "other").await;
        std::fs::create_dir_all(other.join("new")).expect("folder");
        std::fs::write(other.join("new").join("n.txt"), "n\n").expect("write");
        commit_ours(&other, "logo.png", b"\0theirs").await;
        git(&other, &["push", "--quiet"], LOCAL)
            .await
            .expect("their push");
        commit_ours(&work, "logo.png", b"\0ours").await;
        let mut done = Synced::default();
        let went = sync(&work, 1, &mut done, &|_| {}, &|| false).await;
        assert_eq!(went, Err(GitError::Conflicts));
        // Cut there: no record. A file the merge brought changed since.
        std::fs::write(work.join("new").join("n.txt"), "mine\n").expect("edit");
        let late = late_record(&work).await;
        assert!(late.is_some(), "taken again from what git left");
        let beside = take_back(&work, &kept_ref(1), late.as_ref())
            .await
            .expect("given up");
        assert!(beside.is_empty());
        assert_eq!(operation(&work.join(".git")), None);
        assert_eq!(rev(&work, "HEAD").await, rev(&work, &kept_ref(1)).await);
        assert_eq!(
            std::fs::read(work.join("new").join("n.txt")).expect("kept"),
            b"mine\n"
        );
    });
}

/// The remote takes the push whole, then the user stops the sync (its own post-receive hook
/// still at work): the sync says it stopped, unsure of the push; its Undo fetches first, sees
/// the push went, and takes it off the remote with a commit on top.
#[test]
fn a_push_stopped_once_the_remote_took_it_is_undone_from_the_remote() {
    let rt = rt();
    let dir = tempfile::tempdir().expect("tempdir");
    rt.block_on(async {
        let Some((work, remote)) = published(dir.path()).await else {
            return;
        };
        let go = dir.path().join("go");
        let hooks = remote.join("hooks");
        std::fs::create_dir_all(&hooks).expect("hooks");
        let slashed = go.to_string_lossy().replace('\\', "/");
        std::fs::write(
            hooks.join("post-receive"),
            format!("#!/bin/sh\nwhile [ ! -f \"{slashed}\" ]; do sleep 0.05; done\n"),
        )
        .expect("hook");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::Permissions::from_mode(0o755);
            std::fs::set_permissions(hooks.join("post-receive"), mode).expect("mode");
        }
        let before = rev(&remote, "main").await;
        commit_ours(&work, "ours.txt", b"ours\n").await;
        // Stopped once the remote's branch moved: it took the push.
        let main = remote.join("refs").join("heads").join("main");
        let moved = || std::fs::read_to_string(&main).is_ok_and(|t| t.trim() != before);
        let mut done = Synced::default();
        let went = sync(&work, 1, &mut done, &|_| {}, &moved).await;
        std::fs::write(&go, b"").expect("the hook ends");
        assert_eq!(went, Err(GitError::Stopped));
        assert!(!done.pushed && done.unsure.is_some(), "{done:?}");
        assert!(done.undoable());
        let pushed = rev(&remote, "main").await;
        assert_eq!(pushed, rev(&work, "HEAD").await, "the remote has it");

        unsync(&work, &done, "Revert the push", 2, &|_| {})
            .await
            .expect("undone");
        assert_eq!(rev(&remote, "main^").await, pushed, "a commit on top");
        assert_eq!(
            rev(&remote, "main^{tree}").await,
            rev(&remote, &format!("{before}^{{tree}}")).await
        );
    });
}

/// A branch the remote does not have yet goes to the remote the user pushes to
/// (`remote.pushDefault`), and its Undo takes it off there, never from `origin`.
#[test]
fn a_first_publication_goes_where_the_user_pushes_and_is_undone_there() {
    let rt = rt();
    let dir = tempfile::tempdir().expect("tempdir");
    rt.block_on(async {
        let Some((work, remote)) = published(dir.path()).await else {
            return;
        };
        let fork = dir.path().join("fork.git");
        let fork_s = fork.to_string_lossy().replace('\\', "/");
        git(dir.path(), &["init", "--quiet", "--bare", &fork_s], LOCAL)
            .await
            .expect("fork");
        super::tests::configure(
            &work.join(".git"),
            &format!(
                "[remote \"fork\"]\n\turl = \"{fork_s}\"\n\
                 \tfetch = +refs/heads/*:refs/remotes/fork/*\n[remote]\n\tpushDefault = fork\n"
            ),
        );
        git(&work, &["switch", "--quiet", "--create", "feature"], LOCAL)
            .await
            .expect("branch");
        commit_ours(&work, "feature.txt", b"f\n").await;
        let mut done = Synced::default();
        sync(&work, 1, &mut done, &|_| {}, &|| false)
            .await
            .expect("published");
        assert!(done.published && done.remote == "fork", "{done:?}");
        assert_eq!(rev(&fork, "feature").await, rev(&work, "HEAD").await);
        let on_origin = ["rev-parse", "--verify", "--quiet", "feature"];
        assert!(git(&remote, &on_origin, LOCAL).await.is_err());

        unsync(&work, &done, "unused", 2, &|_| {})
            .await
            .expect("undone");
        assert!(
            git(&fork, &on_origin, LOCAL).await.is_err(),
            "gone from fork"
        );
    });
}

/// A path git writes in bytes that are not UTF-8 (a Linux name), staged by someone during the
/// merge: nothing of it could be held under its own name, and the merge stays as it is rather
/// than lose it.
#[cfg(target_os = "linux")]
#[test]
fn a_path_not_in_utf8_keeps_the_merge_as_it_is() {
    use std::os::unix::ffi::OsStrExt;
    let rt = rt();
    let dir = tempfile::tempdir().expect("tempdir");
    rt.block_on(async {
        let Some((work, _)) = published(dir.path()).await else {
            return;
        };
        let other = clone(dir.path(), "other").await;
        commit_ours(&other, "logo.png", b"\0theirs").await;
        git(&other, &["push", "--quiet"], LOCAL)
            .await
            .expect("their push");
        commit_ours(&work, "logo.png", b"\0ours").await;
        let mut done = Synced::default();
        let went = sync(&work, 1, &mut done, &|_| {}, &|| false).await;
        assert_eq!(went, Err(GitError::Conflicts));
        let name = std::ffi::OsStr::from_bytes(b"caf\xe9.txt");
        std::fs::write(work.join(name), b"staged\n").expect("write");
        let added = crate::run::blocking_command()
            .arg("-C")
            .arg(&work)
            .arg("add")
            .arg(name)
            .status()
            .expect("git");
        assert!(added.success());
        assert_eq!(
            take_back(&work, &kept_ref(1), done.record.as_ref()).await,
            Err(GitError::Stays(None))
        );
        assert_eq!(operation(&work.join(".git")), Some(Operation::Merge));
        assert_eq!(std::fs::read(work.join(name)).expect("kept"), b"staged\n");
    });
}
