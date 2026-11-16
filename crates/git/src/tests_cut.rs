//! A sync cut short, against a local remote: a1pa ended between git stopping on its merge and
//! the merge's record (taken again from what git left, or the merge kept as it is when that is
//! no longer so), then again while git gives it up; a rebase given up while someone writes; a git
//! left to run on alone, waited for; a push stopped once the remote took it (its Undo learns
//! where it went); a first publication to the remote the user pushes to, taken back from there.

use std::cell::RefCell;
use std::time::Duration;

use super::tests::{clone, configure, published, rev, rt};
use super::*;
use crate::run::git;

/// What a test does where `take_back` is about to give up in a repository (its top): writes as
/// someone would, and says whether a1pa ends there.
type AtGivingUp = Box<dyn Fn(&Path) -> bool>;

thread_local! {
    static AT_GIVING_UP: RefCell<Option<AtGivingUp>> = const { RefCell::new(None) };
}

/// Where `take_back` is about to give up in the repository at `root`: whether a1pa ends there
/// (`AT_GIVING_UP`).
pub(super) fn cut_here(root: &Path) -> bool {
    AT_GIVING_UP.with(|at| at.borrow().as_ref().is_some_and(|f| f(root)))
}

fn at_giving_up(f: impl Fn(&Path) -> bool + 'static) {
    AT_GIVING_UP.with(|at| *at.borrow_mut() = Some(Box::new(f)));
}

/// A hook of `name` in the hooks folder `hooks` that waits until the file `go` is there.
fn waiting_hook(hooks: &Path, name: &str, go: &Path) {
    std::fs::create_dir_all(hooks).expect("hooks");
    let slashed = go.to_string_lossy().replace('\\', "/");
    std::fs::write(
        hooks.join(name),
        format!("#!/bin/sh\nwhile [ ! -f \"{slashed}\" ]; do sleep 0.05; done\n"),
    )
    .expect("hook");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::Permissions::from_mode(0o755);
        std::fs::set_permissions(hooks.join(name), mode).expect("mode");
    }
}

/// Our commit of `file`, made with plain git.
async fn commit_ours(work: &Path, file: &str, text: &[u8]) {
    std::fs::write(work.join(file), text).expect("write");
    git(work, &["add", "--all"], LOCAL).await.expect("add");
    git(work, &["commit", "--quiet", "--message", file], LOCAL)
        .await
        .expect("commit");
}

/// a1pa ends while git stops its merge on a conflict (an image, not UTF-8), before the merge is
/// recorded: the record is taken again from what git left. It ends again while git gives the
/// merge up, git going on to its end alone: taken up, what git wrote is a1pa's, and a file the
/// merge brought and someone changed since goes back as they left it, never beside.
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
        commit_ours(&other, "logo.png", b"\x89PNG theirs").await;
        git(&other, &["push", "--quiet"], LOCAL)
            .await
            .expect("their push");
        commit_ours(&work, "logo.png", b"\x89PNG ours").await;
        let mut done = Synced::default();
        let went = sync(&work, 1, &mut done, &|_| {}, &|| false).await;
        assert_eq!(went, Err(GitError::Conflicts));
        // Cut there: no record. A file the merge brought changed since.
        std::fs::write(work.join("new").join("n.txt"), "mine\n").expect("edit");
        let late = late_record(&work).await;
        assert!(late.is_some(), "taken again from what git left");
        at_giving_up(|_| true);
        assert_eq!(
            take_back(&work, &kept_ref(1), late.as_ref()).await,
            Err(GitError::Stopped)
        );
        git(&work, &["merge", "--abort"], LOCAL)
            .await
            .expect("git to its end, alone");
        let (there, beside) = restore_held(&work).await.expect("taken up");
        assert!(there && beside.is_empty(), "{beside:?}");
        assert_eq!(operation(&work.join(".git")), None);
        assert_eq!(rev(&work, "HEAD").await, rev(&work, &kept_ref(1)).await);
        assert_eq!(
            std::fs::read(work.join("new").join("n.txt")).expect("kept"),
            b"mine\n"
        );
    });
}

/// A rebase of the sync's given up writes over nothing it did not touch: a folder someone made
/// of a file keeps the rebase as it is (what is in it is not held one by one); a file someone
/// saves while it is given up stays theirs (where `rebase --abort` writes the commit's over it),
/// and the branch is back where it was, HEAD on it.
#[test]
fn a_rebase_given_up_keeps_what_is_written_meanwhile() {
    let rt = rt();
    let dir = tempfile::tempdir().expect("tempdir");
    rt.block_on(async {
        let Some((work, _)) = published(dir.path()).await else {
            return;
        };
        configure(&work.join(".git"), "[pull]\n\trebase = true\n");
        let other = clone(dir.path(), "other").await;
        commit_ours(&other, "c.txt", b"theirs\n").await;
        git(&other, &["push", "--quiet"], LOCAL)
            .await
            .expect("their push");
        commit_ours(&work, "c.txt", b"ours\n").await;
        let mut done = Synced::default();
        let went = sync(&work, 1, &mut done, &|_| {}, &|| false).await;
        assert_eq!(went, Err(GitError::Conflicts));
        assert_eq!(operation(&work.join(".git")), Some(Operation::Rebase));
        let module = work.join("a.txt");
        std::fs::remove_file(&module).expect("the file goes");
        std::fs::create_dir(&module).expect("a folder in its place");
        std::fs::write(module.join("mod.rs"), "module\n").expect("write");
        assert_eq!(
            take_back(&work, &kept_ref(1), done.record.as_ref()).await,
            Err(GitError::Stays(None))
        );
        assert_eq!(
            std::fs::read_to_string(module.join("mod.rs")).expect("kept"),
            "module\n"
        );
        std::fs::remove_dir_all(&module).expect("the folder goes");
        std::fs::write(&module, "base\n").expect("the file again");
        at_giving_up(|root| {
            std::fs::write(root.join("a.txt"), "saved meanwhile\n").expect("save");
            false
        });
        take_back(&work, &kept_ref(1), done.record.as_ref())
            .await
            .expect("given up");
        assert_eq!(operation(&work.join(".git")), None);
        let read = |p: &str| std::fs::read_to_string(work.join(p)).expect("read");
        assert_eq!(read("a.txt"), "saved meanwhile\n");
        assert_eq!(read("c.txt"), "ours\n");
        assert_eq!(rev(&work, "main").await, rev(&work, &kept_ref(1)).await);
        let on = git(&work, &["symbolic-ref", "--short", "HEAD"], LOCAL).await;
        assert_eq!(on.expect("on a branch").trim(), "main");
    });
}

/// A git a1pa left to run on alone (a1pa closed while it ran) says so by its files: whoever comes
/// next waits for it, and its files go once it is over.
#[test]
fn a_git_left_to_run_alone_is_waited_for() {
    let rt = rt();
    let dir = tempfile::tempdir().expect("tempdir");
    rt.block_on(async {
        let Some((work, _)) = published(dir.path()).await else {
            return;
        };
        let git_dir = work.join(".git");
        let go = dir.path().join("go");
        waiting_hook(&git_dir.join("hooks"), "pre-commit", &go);
        let args = ["commit", "--allow-empty", "--quiet", "--message", "slow"];
        let mut run = Box::pin(crate::settled::git_settled(&work, &git_dir, &args, None));
        tokio::select! {
            _ = &mut run => panic!("the hook holds git"),
            () = async {
                while !crate::settled::left_running(&git_dir) {
                    tokio::time::sleep(Duration::from_millis(10)).await;
                }
            } => {}
        }
        // a1pa closes: git runs on alone.
        drop(run);
        assert!(!settle(&work, Duration::ZERO).await, "still at work");
        std::fs::write(&go, b"").expect("the hook ends");
        assert!(settle(&work, Duration::from_secs(20)).await);
        let left = std::fs::read_dir(&git_dir)
            .expect("git folder")
            .flatten()
            .any(|e| {
                e.file_name()
                    .to_string_lossy()
                    .starts_with(crate::settled::RUN)
            });
        assert!(!left, "its files gone");
        assert_eq!(
            git(&work, &["log", "-1", "--format=%s"], LOCAL)
                .await
                .expect("log")
                .trim(),
            "slow"
        );
    });
}

/// The remote the user pushes to (`remote.pushDefault`) takes the push whole, then the user stops
/// the sync (its own post-receive hook still at work): the sync says it stopped, unsure of the
/// push; its Undo fetches that remote first, sees the push went, and takes it off there with a
/// commit on top.
#[test]
fn a_push_stopped_once_the_remote_took_it_is_undone_from_the_remote() {
    let rt = rt();
    let dir = tempfile::tempdir().expect("tempdir");
    rt.block_on(async {
        let Some((work, remote)) = published(dir.path()).await else {
            return;
        };
        let fork = dir.path().join("fork.git");
        let (remote_s, fork_s) = (remote.to_string_lossy(), fork.to_string_lossy());
        git(
            dir.path(),
            &["clone", "--quiet", "--bare", &remote_s, &fork_s],
            LOCAL,
        )
        .await
        .expect("fork");
        configure(
            &work.join(".git"),
            &format!(
                "[remote \"fork\"]\n\turl = \"{}\"\n\
                 \tfetch = +refs/heads/*:refs/remotes/fork/*\n[remote]\n\tpushDefault = fork\n",
                fork_s.replace('\\', "/")
            ),
        );
        let go = dir.path().join("go");
        waiting_hook(&fork.join("hooks"), "post-receive", &go);
        let remote = fork;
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
