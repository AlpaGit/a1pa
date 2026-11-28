//! Git with no gesture, against a local remote: the remote's commits integrated (a merge, or a
//! rebase when the repository says so), the branch pushed, HEAD kept before; a branch that
//! follows another published under its own name; conflicts left for their resolution, never
//! kept both ways nor given up over a resolution by hand, an integration given up with what
//! changed meanwhile kept (staged or not), a rebase of the user's left theirs; a push the
//! remote refuses because it moved on, made again after a new fetch; never a push over a
//! rewritten branch without the user; a hook that says no; and Undo.

use super::tests::{clone, configure, published, push_from, rev, revs, rt, theirs_pushed};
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

/// A sync from scratch, its progress unheard.
async fn synced(work: &Path, stamp: u64) -> (Synced, Result<(), GitError>) {
    let mut done = Synced::default();
    let went = sync(work, stamp, &mut done, &|_| {}, &|| false).await;
    (done, went)
}

/// A hook of `work`'s, written as git runs it.
fn hook(work: &Path, name: &str, body: &str) {
    let hooks = work.join(".git").join("hooks");
    std::fs::create_dir_all(&hooks).expect("hooks");
    std::fs::write(hooks.join(name), format!("#!/bin/sh\n{body}\n")).expect("hook");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(hooks.join(name), std::fs::Permissions::from_mode(0o755))
            .expect("mode");
    }
}

/// Branches gone apart are merged (no `pull.rebase`), and the merge pushed; HEAD was kept first.
/// Undone, a commit on top brings the remote's files back as they were, pushed: nothing is
/// rewritten.
#[test]
fn a_sync_merges_pushes_and_its_undo_reverts_what_went() {
    let rt = rt();
    let dir = tempfile::tempdir().expect("tempdir");
    rt.block_on(async {
        let Some((work, remote, _)) = theirs_pushed(dir.path()).await else {
            return;
        };
        // A custom fetch mapping in place of the usual one, as `git config --replace-all` leaves
        // it, written without a git process.
        let config = work.join(".git").join("config");
        let text = std::fs::read_to_string(&config).expect("the config");
        let usual = "fetch = +refs/heads/*:refs/remotes/origin/*";
        assert!(text.contains(usual), "{text}");
        let custom = text.replace(usual, "fetch = +refs/heads/*:refs/custom/origin/*");
        std::fs::write(&config, custom).expect("custom fetch mapping");
        configure(&work.join(".git"), "[remote \"origin\"]\n\tpush = HEAD\n");
        let theirs = rev(&remote, "main").await;
        commit_ours(&work, "ours.txt", b"ours\n").await;
        let before = rev(&work, "HEAD").await;
        let (done, went) = synced(&work, 7).await;
        went.expect("synced");
        assert!(
            done.integrated && done.pushed && !done.published,
            "{done:?}"
        );
        assert_eq!(done.kept, Some(kept_ref(7)));
        assert_eq!(rev(&work, &kept_ref(7)).await, before);
        assert_eq!(done.was.as_deref(), Some(theirs.as_str()));
        assert!(work.join("theirs.txt").exists());
        let pushed = rev(&remote, "main").await;
        assert_eq!(pushed, rev(&work, "HEAD").await);

        unsync(&work, &done, "Revert the push", 9, &|_| {})
            .await
            .expect("undone");
        let theirs_tree = format!("{theirs}^{{tree}}");
        let [parent, tree, was] = revs(&remote, ["main^", "main^{tree}", &theirs_tree]).await;
        assert_eq!(parent, pushed, "a commit on top, never a rewrite");
        assert_eq!(tree, was);
        assert!(!work.join("ours.txt").exists() && work.join("theirs.txt").exists());
        // Once moved, the same sync is not taken back again.
        assert_eq!(
            unsync(&work, &done, "again", 10, &|_| {}).await,
            Err(GitError::Moved)
        );
    });
}

/// With `pull.rebase`, our commit goes on top of theirs: no merge commit. Changes to a followed
/// file hold the integration (nothing moves under them), not a push with nothing to integrate.
#[test]
fn a_sync_rebases_when_the_repository_says_so_and_waits_on_changes() {
    let rt = rt();
    let dir = tempfile::tempdir().expect("tempdir");
    rt.block_on(async {
        let Some((work, remote, other)) = theirs_pushed(dir.path()).await else {
            return;
        };
        configure(&work.join(".git"), "[pull]\n\trebase = true\n");
        let theirs = rev(&other, "HEAD").await;
        commit_ours(&work, "ours.txt", b"ours\n").await;
        std::fs::write(work.join("ours.txt"), "being written\n").expect("write");
        let (held, went) = synced(&work, 1).await;
        went.expect("held");
        assert_eq!(held.held, Some(Held::Changes));
        assert!(!held.changed() && held.kept.is_none(), "{held:?}");
        assert_eq!(rev(&remote, "main").await, theirs, "nothing pushed");

        git(&work, &["checkout", "--", "ours.txt"], LOCAL)
            .await
            .expect("clean");
        let (done, went) = synced(&work, 2).await;
        went.expect("synced");
        assert!(done.integrated && done.pushed, "{done:?}");
        assert_eq!(rev(&work, "HEAD^").await, theirs, "ours on top of theirs");
        assert_eq!(rev(&remote, "main").await, rev(&work, "HEAD").await);
    });
}

/// A new branch that follows `main` (as `switch -c feature origin/main` leaves it) goes to the
/// remote under its own name, never onto `main`, nor pushed over it; undone, it leaves it again.
#[test]
fn a_branch_that_follows_main_is_published_under_its_own_name() {
    let rt = rt();
    let dir = tempfile::tempdir().expect("tempdir");
    rt.block_on(async {
        let Some((work, remote)) = published(dir.path()).await else {
            return;
        };
        let main = rev(&remote, "main").await;
        let args = [
            "switch",
            "--quiet",
            "--create",
            "feature",
            "--track",
            "origin/main",
        ];
        git(&work, &args, LOCAL).await.expect("branch");
        commit_ours(&work, "feature.txt", b"f\n").await;
        let (first, went) = synced(&work, 3).await;
        went.expect("published");
        assert!(first.published && first.pushed, "{first:?}");
        assert_eq!(rev(&remote, "feature").await, rev(&work, "HEAD").await);
        assert_eq!(rev(&remote, "main").await, main, "main untouched");
        // Nor pushed over: a push over goes only to the branch of its own name it follows.
        assert_eq!(
            act(&work, &Op::PushOver(main.clone())).await,
            Err(GitError::NoUpstream)
        );
        assert_eq!(rev(&remote, "main").await, main);
        unsync(&work, &first, "unused", 4, &|_| {})
            .await
            .expect("undone");
        assert!(
            git(
                &remote,
                &["rev-parse", "--verify", "--quiet", "feature"],
                LOCAL
            )
            .await
            .is_err()
        );
        assert!(work.join("feature.txt").exists(), "the work stays here");
    });
}

/// A remote whose own refspecs say where a push goes (`HEAD:refs/for/main`, a review's): the
/// push goes there, never onto the branch itself.
#[test]
fn a_push_goes_where_the_remotes_own_refspecs_say() {
    let rt = rt();
    let dir = tempfile::tempdir().expect("tempdir");
    rt.block_on(async {
        let Some((work, remote)) = published(dir.path()).await else {
            return;
        };
        configure(
            &work.join(".git"),
            "[remote \"origin\"]\n\tpush = HEAD:refs/for/main\n",
        );
        let main = rev(&remote, "main").await;
        commit_ours(&work, "r.txt", b"r\n").await;
        let (done, went) = synced(&work, 5).await;
        went.expect("pushed");
        assert!(done.pushed, "{done:?}");
        assert_eq!(
            rev(&remote, "refs/for/main").await,
            rev(&work, "HEAD").await
        );
        assert_eq!(
            rev(&remote, "main").await,
            main,
            "the branch itself untouched"
        );
    });
}

/// The same file changed on both sides: the merge stops on its conflict, recorded and left for
/// its resolution; nothing is pushed. A conflict resolved by hand (staged) is neither kept both
/// ways nor given up: the merge stays as it is. Once that file is in conflict again, giving the
/// merge up leaves the branch where it was kept and every file written meanwhile as it was: one
/// the merge brought, staged and still staged, one in a folder it brought, one recreated where
/// the other side deleted it (git refuses to give up over it otherwise).
#[test]
fn a_conflict_stops_a_sync_and_what_was_written_meanwhile_stays() {
    let rt = rt();
    let dir = tempfile::tempdir().expect("tempdir");
    rt.block_on(async {
        let Some((work, remote)) = published(dir.path()).await else {
            return;
        };
        let other = clone(dir.path(), "other").await;
        std::fs::remove_file(other.join("a.txt")).expect("their deletion");
        std::fs::create_dir_all(other.join("new")).expect("folder");
        std::fs::write(other.join("new").join("n.txt"), "n\n").expect("write");
        std::fs::write(other.join("new").join("m.txt"), "m\n").expect("write");
        commit_ours(&other, "logo.png", b"\0theirs").await;
        git(&other, &["push", "--quiet"], LOCAL)
            .await
            .expect("their push");
        let theirs = rev(&remote, "main").await;
        commit_ours(&work, "logo.png", b"\0ours").await;
        let (done, went) = synced(&work, 1).await;
        assert_eq!(went, Err(GitError::Conflicts));
        assert!(done.kept.is_some() && done.record.is_some() && !done.pushed);
        assert_eq!(rev(&remote, "main").await, theirs, "nothing pushed");
        let s = super::tests::glance(&work).await;
        assert_eq!((s.conflicts(), s.operation), (1, Some(Operation::Merge)));
        let record = done.record.as_ref().expect("recorded");
        assert!(!record.staged_by_others(&work).await, "as recorded");

        std::fs::write(work.join("logo.png"), b"\0edited").expect("edit");
        git(&work, &["add", "logo.png"], LOCAL).await.expect("add");
        // Staged by someone: going on would commit it into the merge.
        assert!(record.staged_by_others(&work).await);
        assert_eq!(
            keep_both(&work, "logo.png", "origin").await,
            Err(GitError::Moved),
            "never over an edit"
        );
        let record = done.record.as_ref();
        assert_eq!(
            take_back(&work, &kept_ref(1), record, &mut Vec::new()).await,
            Err(GitError::Stays(None)),
            "never over a resolution by hand"
        );
        assert_eq!(operation(&work.join(".git")), Some(Operation::Merge));

        git(&work, &["checkout", "--merge", "--", "logo.png"], LOCAL)
            .await
            .expect("in conflict again");
        std::fs::write(work.join("new").join("n.txt"), "staged\n").expect("edit");
        git(&work, &["add", "new/n.txt"], LOCAL).await.expect("add");
        std::fs::write(work.join("new").join("m.txt"), "mine\n").expect("edit");
        std::fs::write(work.join("a.txt"), "recreated\n").expect("recreate");
        take_back(&work, &kept_ref(1), record, &mut Vec::new())
            .await
            .expect("given up");
        assert_eq!(operation(&work.join(".git")), None);
        let [head, kept] = revs(&work, ["HEAD", &kept_ref(1)]).await;
        assert_eq!(head, kept);
        for (path, text) in [
            ("new/n.txt", &b"staged\n"[..]),
            ("new/m.txt", b"mine\n"),
            ("a.txt", b"recreated\n"),
            ("logo.png", b"\0ours"),
        ] {
            assert_eq!(
                std::fs::read(work.join(path)).expect("kept"),
                text,
                "{path}"
            );
        }
        let staged = git(&work, &["diff", "--cached", "--name-only"], LOCAL)
            .await
            .expect("diff");
        assert_eq!(staged.trim(), "new/n.txt", "still staged");
    });
}

/// A rebase stopped on its conflict is given up, a file it replayed and someone changed and
/// staged meanwhile kept and staged. A rebase the user starts afterwards from the same commit
/// is theirs: the sync's record never gives it up.
#[test]
fn a_rebase_given_up_keeps_what_was_staged_and_never_the_users_own() {
    let rt = rt();
    let dir = tempfile::tempdir().expect("tempdir");
    rt.block_on(async {
        let Some((work, _)) = published(dir.path()).await else {
            return;
        };
        configure(&work.join(".git"), "[pull]\n\trebase = true\n");
        let other = clone(dir.path(), "other").await;
        push_from(&other, "a.txt").await;
        std::fs::write(work.join("b.txt"), "b\n").expect("write");
        commit_ours(&work, "a.txt", b"ours\n").await;
        let (done, went) = synced(&work, 1).await;
        assert_eq!(went, Err(GitError::Conflicts));
        assert_eq!(operation(&work.join(".git")), Some(Operation::Rebase));

        std::fs::write(work.join("b.txt"), "staged\n").expect("edit");
        git(&work, &["add", "b.txt"], LOCAL).await.expect("add");
        take_back(&work, &kept_ref(1), done.record.as_ref(), &mut Vec::new())
            .await
            .expect("given up");
        assert_eq!(operation(&work.join(".git")), None);
        let [head, kept] = revs(&work, ["HEAD", &kept_ref(1)]).await;
        assert_eq!(head, kept);
        assert_eq!(
            std::fs::read(work.join("b.txt")).expect("kept"),
            b"staged\n"
        );
        let staged = git(&work, &["diff", "--cached", "--name-only"], LOCAL)
            .await
            .expect("diff");
        assert_eq!(staged.trim(), "b.txt", "still staged");

        git(&work, &["reset", "--quiet", "--hard"], LOCAL)
            .await
            .expect("clean");
        assert!(
            git(&work, &["rebase", "origin/main"], LOCAL).await.is_err(),
            "their own rebase, in conflict"
        );
        assert_eq!(
            take_back(&work, &kept_ref(1), done.record.as_ref(), &mut Vec::new()).await,
            Err(GitError::MidOperation)
        );
        assert_eq!(operation(&work.join(".git")), Some(Operation::Rebase));
    });
}

/// The remote moves on while we push (another clone pushes from our pre-push hook, once): the
/// refused push is made again after a new fetch and merge, never forced, so their commit stays.
#[test]
fn a_push_refused_by_a_remote_that_moved_on_is_made_again() {
    let rt = rt();
    let dir = tempfile::tempdir().expect("tempdir");
    rt.block_on(async {
        let Some((work, remote)) = published(dir.path()).await else {
            return;
        };
        let other = clone(dir.path(), "other").await;
        let slash = |p: &Path| p.to_string_lossy().replace('\\', "/");
        hook(
            &work,
            "pre-push",
            &format!(
                "unset GIT_DIR GIT_WORK_TREE GIT_INDEX_FILE GIT_PREFIX\n\
                 if [ ! -f \"{once}\" ]; then\n  touch \"{once}\"\n  cd \"{other}\" && echo late > \
                 late.txt && git add -A && git commit -q -m late && git push -q\nfi\nexit 0",
                once = slash(&dir.path().join("once")),
                other = slash(&other),
            ),
        );
        commit_ours(&work, "ours.txt", b"ours\n").await;
        let (done, went) = synced(&work, 1).await;
        went.expect("synced");
        assert!(done.integrated && done.pushed, "{done:?}");
        assert!(work.join("late.txt").exists(), "their late commit came in");
        assert_eq!(rev(&remote, "main").await, rev(&work, "HEAD").await);
        git(&remote, &["cat-file", "-e", "main:late.txt"], LOCAL)
            .await
            .expect("their commit still on the remote");
    });
}

/// A commit the user makes while the sync's push runs (here, by a pre-push hook of theirs) is
/// neither pushed nor taken for the sync's: the merge goes, the sync left HEAD at it, and its
/// Undo, HEAD moved on since, leaves the user's commit alone.
#[test]
fn a_commit_made_while_the_push_runs_stays_the_users() {
    let rt = rt();
    let dir = tempfile::tempdir().expect("tempdir");
    rt.block_on(async {
        let Some((work, remote, _)) = theirs_pushed(dir.path()).await else {
            return;
        };
        let once = dir.path().join("once").to_string_lossy().replace('\\', "/");
        hook(
            &work,
            "pre-push",
            &format!(
                "unset GIT_DIR GIT_WORK_TREE GIT_INDEX_FILE GIT_PREFIX\n\
                 if [ ! -f \"{once}\" ]; then\n  touch \"{once}\"\n  echo late > late.txt && \
                 git add late.txt && git commit -q -m late\nfi\nexit 0"
            ),
        );
        commit_ours(&work, "ours.txt", b"ours\n").await;
        let (done, went) = synced(&work, 3).await;
        went.expect("synced");
        assert!(done.integrated && done.pushed, "{done:?}");
        let [late, merge] = revs(&work, ["HEAD", "HEAD^"]).await;
        assert!(
            work.join("late.txt").exists() && late != merge,
            "the hook committed"
        );
        assert_eq!(done.head.as_deref(), Some(merge.as_str()));
        assert_eq!(
            rev(&remote, "main").await,
            merge,
            "the merge went, not the late commit"
        );
        assert_eq!(
            unsync(&work, &done, "Revert the push", 4, &|_| {}).await,
            Err(GitError::Moved)
        );
        assert_eq!(rev(&work, "HEAD").await, late);
    });
}

/// A branch amended after it went to the remote is neither merged with its old self nor pushed
/// over the remote's: it waits for the user, whose push over it goes only while the remote is
/// where it was seen. A pre-push hook that says no is said as such; the sync's Undo takes the
/// integration back while nothing went.
#[test]
fn a_rewritten_branch_waits_for_the_user_and_a_hook_says_no() {
    let rt = rt();
    let dir = tempfile::tempdir().expect("tempdir");
    rt.block_on(async {
        let Some((work, remote)) = published(dir.path()).await else {
            return;
        };
        let pushed = rev(&remote, "main").await;
        std::fs::write(work.join("amend.txt"), "x\n").expect("write");
        git(&work, &["add", "--all"], LOCAL).await.expect("add");
        git(&work, &["commit", "--quiet", "--amend", "--no-edit"], LOCAL)
            .await
            .expect("amend");
        let (held, went) = synced(&work, 1).await;
        went.expect("held");
        assert_eq!(held.held, Some(Held::Rewritten));
        assert_eq!(held.was.as_deref(), Some(pushed.as_str()));
        assert!(!held.changed());
        assert_eq!(
            rev(&remote, "main").await,
            pushed,
            "never pushed over by itself"
        );
        act(&work, &Op::PushOver(pushed))
            .await
            .expect("pushed over");
        assert_eq!(rev(&remote, "main").await, rev(&work, "HEAD").await);

        let other = clone(dir.path(), "other").await;
        for args in [
            &["fetch", "--quiet"][..],
            &["reset", "--quiet", "--hard", "origin/main"],
        ] {
            git(&other, args, LOCAL)
                .await
                .expect("their clone up to date");
        }
        push_from(&other, "theirs.txt").await;
        commit_ours(&work, "ours.txt", b"ours\n").await;
        let before = rev(&work, "HEAD").await;
        hook(&work, "pre-push", "echo 'lint: two errors' >&2\nexit 1");
        let (done, went) = synced(&work, 3).await;
        match went {
            Err(GitError::Hook(said)) => {
                assert_eq!(said.hook, "pre-push");
                assert!(said.words.contains("lint: two errors"), "{}", said.words);
            }
            other => panic!("the hook's no, not {other:?}"),
        }
        assert!(done.integrated && !done.pushed, "{done:?}");
        act(&work, &Op::Unsync(std::sync::Arc::new(done)))
            .await
            .expect("undone");
        assert_eq!(rev(&work, "HEAD").await, before, "back where it was kept");
    });
}

/// On a system that ignores case, a file the other side renamed in case only is the merge's,
/// never one of the user's in the way: given up, the kept commit's version stays, nothing left
/// modified.
#[test]
fn a_file_renamed_in_case_only_is_never_taken_for_the_users() {
    if !cfg!(any(windows, target_os = "macos")) {
        return;
    }
    let rt = rt();
    let dir = tempfile::tempdir().expect("tempdir");
    rt.block_on(async {
        let Some((work, _)) = published(dir.path()).await else {
            return;
        };
        commit_ours(&work, "readme.md", b"ours\n").await;
        git(&work, &["push", "--quiet"], LOCAL).await.expect("push");
        let other = clone(dir.path(), "other").await;
        for args in [
            &["pull", "--quiet", "--no-rebase"][..],
            &["mv", "readme.md", "README.md"],
        ] {
            git(&other, args, LOCAL).await.expect("their rename");
        }
        std::fs::write(other.join("README.md"), "theirs\n").expect("write");
        push_from(&other, "a.txt").await;
        commit_ours(&work, "a.txt", b"ours\n").await;
        let (done, went) = synced(&work, 1).await;
        assert_eq!(went, Err(GitError::Conflicts));
        take_back(&work, &kept_ref(1), done.record.as_ref(), &mut Vec::new())
            .await
            .expect("given up");
        assert_eq!(
            std::fs::read(work.join("readme.md")).expect("kept"),
            b"ours\n"
        );
        let status = git(&work, &["status", "--porcelain"], LOCAL)
            .await
            .expect("status");
        assert_eq!(status.trim(), "", "nothing left modified");
    });
}
