//! A resolution taken back whole, in real repositories in a temporary folder (no network): what
//! rerere recorded of it forgotten, the branches and labels a rebase moved put back, a rebase
//! that stopped again on its next commit put back where it first stopped, and Undo refused while
//! a branch it would move back was moved since.

use std::sync::Arc;

use super::*;
use crate::run::git;
use crate::tests::{configure, glance, repo, revs, rt};

/// Git in `path`, to its end.
async fn run(path: &Path, args: &[&str]) {
    git(path, args, LOCAL).await.expect("git");
}

/// Git in `path`, stopped on conflicts.
async fn stops(path: &Path, args: &[&str]) {
    assert!(git(path, args, LOCAL).await.is_err(), "{args:?} stops");
}

/// Nothing of the machine's configuration changes what git does here; `more` is the test's own.
fn settle(path: &Path, more: &str) {
    let lines = "[core]\n\tautocrlf = false\n\thooksPath = no-hooks\n[commit]\n\tgpgsign = false\n\
                 [merge]\n\tconflictStyle = merge\n[rebase]\n\tautoStash = false\n\
                 \tupdateRefs = false\n";
    configure(&path.join(".git"), &format!("{lines}{more}"));
}

/// Writes `file` with `side` between the same two lines on every side.
fn write(path: &Path, file: &str, side: &str) {
    std::fs::write(path.join(file), format!("top\n{side}\nbottom\n")).expect("write");
}

fn read(path: &Path, file: &str) -> String {
    std::fs::read_to_string(path.join(file)).expect("read")
}

/// Writes both files on one side and commits them, `b.txt` added: the first commit of a test.
async fn base(path: &Path, a: &str, b: &str) {
    write(path, "a.txt", a);
    write(path, "b.txt", b);
    run(path, &["add", "a.txt", "b.txt"]).await;
    run(path, &["commit", "--quiet", "-m", "base"]).await;
}

/// Writes both files on one side and commits them: both followed since `base`, one process.
async fn commit(path: &Path, sides: [(&str, &str); 2], message: &str) {
    for (file, side) in sides {
        write(path, file, side);
    }
    run(path, &["commit", "--quiet", "--all", "-m", message]).await;
}

/// Resolves `files` as a model would, goes on with the operation, and answers how that went and
/// what takes it all back.
async fn resolve(path: &Path, files: &[&str]) -> (Result<(), GitError>, Op) {
    let mut kept = snapshot(path).await.expect("kept");
    for file in files {
        write(path, file, "model");
        kept.wrote(file, b"top\nmodel\nbottom\n");
    }
    run(path, &[&["add", "--"][..], files].concat()).await;
    let went = kept.go_on(path, &|_| {}).await;
    (went, Op::Restore(Arc::new(kept)))
}

/// With rerere on (replayed resolutions staged too), the merge the model resolved records its
/// resolution; Undo forgets it and keeps the one the user had recorded before, even for a file
/// they brought back in conflict for the model to resolve: merged again, the conflict the model
/// resolved comes back as a conflict, the user's comes back resolved.
#[test]
fn undo_forgets_what_rerere_recorded_and_keeps_what_the_user_had() {
    let rt = rt();
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path();
    rt.block_on(async {
        if !repo(path).await {
            return;
        }
        settle(path, "[rerere]\n\tenabled = true\n\tautoUpdate = true\n");
        base(path, "a base", "b base").await;
        run(path, &["switch", "--quiet", "-c", "other"]).await;
        commit(
            path,
            [("a.txt", "a theirs"), ("b.txt", "b theirs")],
            "theirs",
        )
        .await;
        run(path, &["switch", "--quiet", "main"]).await;
        commit(path, [("a.txt", "a ours"), ("b.txt", "b ours")], "ours").await;
        // The user resolved b.txt's conflict by hand once: rerere keeps it.
        stops(path, &["merge", "--quiet", "other"]).await;
        write(path, "b.txt", "b mine");
        run(path, &["add", "b.txt"]).await;
        run(path, &["rerere"]).await;
        run(path, &["merge", "--abort"]).await;
        // Merged again, rerere replays it; the user brings that conflict back too.
        stops(path, &["merge", "--quiet", "other"]).await;
        assert_eq!(read(path, "b.txt"), "top\nb mine\nbottom\n");
        run(path, &["checkout", "--merge", "--", "b.txt"]).await;

        let (went, undo) = resolve(path, &["a.txt", "b.txt"]).await;
        went.expect("merged");
        act(path, &undo).await.expect("undone");
        assert_eq!(glance(path).await.conflicts(), 2);

        run(path, &["merge", "--abort"]).await;
        stops(path, &["merge", "--quiet", "other"]).await;
        assert!(read(path, "a.txt").contains("<<<<<<<"), "a conflict again");
        assert_eq!(read(path, "b.txt"), "top\nb mine\nbottom\n");
    });
}

/// A rebase with `--update-refs` and `--rebase-merges` over two stacked branches, the first in
/// conflict: resolved, the rebase ends, moving both branches and deleting its label. Undo refuses while the stacked branch was moved since, before changing
/// anything; with the branch where the rebase left it, Undo puts back both branches, the label
/// and the rebase stopped on its conflict.
#[test]
fn undo_puts_back_the_branches_and_labels_a_rebase_moved() {
    let rt = rt();
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path();
    rt.block_on(async {
        if !repo(path).await {
            return;
        }
        settle(path, "[rerere]\n\tenabled = false\n");
        base(path, "base", "base").await;
        run(path, &["switch", "--quiet", "-c", "other"]).await;
        commit(path, [("a.txt", "theirs"), ("b.txt", "base")], "theirs").await;
        run(path, &["switch", "--quiet", "-c", "feature1", "main"]).await;
        commit(path, [("a.txt", "one"), ("b.txt", "base")], "one").await;
        run(path, &["switch", "--quiet", "-c", "feature2"]).await;
        commit(path, [("a.txt", "one"), ("b.txt", "two")], "two").await;
        let [one, two] = revs(path, ["feature1", "feature2"]).await;
        let args = ["rebase", "--update-refs", "--rebase-merges", "other"];
        stops(path, &args).await;
        let stopped = read(path, "a.txt");

        let (went, undo) = resolve(path, &["a.txt"]).await;
        went.expect("rebased");
        let [moved] = revs(path, ["feature1"]).await;
        assert_ne!(moved, one);
        run(path, &["branch", "--force", "feature1", "other"]).await;
        assert_eq!(
            act(path, &undo).await,
            Err(GitError::BranchMoved("feature1".into()))
        );
        assert!(!path.join(".git/rebase-merge").exists(), "nothing changed");
        run(path, &["branch", "--force", "feature1", &moved]).await;
        act(path, &undo).await.expect("undone");

        assert_eq!(read(path, "a.txt"), stopped);
        let refs = git(
            path,
            &[
                "for-each-ref",
                "--format=%(refname) %(objectname)",
                "refs/heads/feature1",
                "refs/heads/feature2",
                "refs/rewritten/",
            ],
            LOCAL,
        )
        .await
        .expect("refs");
        assert!(
            refs.contains(&format!("refs/heads/feature1 {one}")),
            "{refs}"
        );
        assert!(
            refs.contains(&format!("refs/heads/feature2 {two}")),
            "{refs}"
        );
        assert!(refs.contains("refs/rewritten/onto "), "{refs}");
        let s = glance(path).await;
        assert_eq!((s.operation, s.conflicts()), (Some(Operation::Rebase), 1));
    });
}

/// A rebase of two commits, each in conflict: the first resolved, the rebase goes on and stops
/// again on the second. Undo puts it back where it first stopped: the first conflict's file with
/// its markers, the second commit's file as the first stop left it (not the second conflict's
/// markers).
#[test]
fn undo_puts_back_a_rebase_that_stopped_again() {
    let rt = rt();
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path();
    rt.block_on(async {
        if !repo(path).await {
            return;
        }
        settle(path, "[rerere]\n\tenabled = false\n");
        base(path, "base", "base").await;
        run(path, &["switch", "--quiet", "-c", "other"]).await;
        commit(path, [("a.txt", "theirs"), ("b.txt", "theirs")], "theirs").await;
        run(path, &["switch", "--quiet", "main"]).await;
        commit(path, [("a.txt", "one"), ("b.txt", "base")], "one").await;
        commit(path, [("a.txt", "one"), ("b.txt", "two")], "two").await;
        stops(path, &["rebase", "other"]).await;
        let stopped = read(path, "a.txt");

        let (went, undo) = resolve(path, &["a.txt"]).await;
        assert!(went.is_err(), "stopped again on the second commit");
        assert!(read(path, "b.txt").contains("<<<<<<<"));
        act(path, &undo).await.expect("undone");

        assert_eq!(read(path, "a.txt"), stopped);
        assert_eq!(read(path, "b.txt"), "top\ntheirs\nbottom\n");
        let s = glance(path).await;
        assert_eq!((s.operation, s.conflicts()), (Some(Operation::Rebase), 1));
    });
}

/// A rebase with `--autostash` over a change the user had not committed: resolved, the rebase
/// ends, and git cannot apply the change again (it conflicts), so it keeps it in the stash list.
/// Undo puts the rebase back where it stopped, holding the change again, and takes its entry out
/// of the stash list: given up, the rebase brings the change back once, not twice.
#[test]
fn undo_takes_an_autostash_back_out_of_the_stash_list() {
    let rt = rt();
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path();
    rt.block_on(async {
        if !repo(path).await {
            return;
        }
        settle(path, "[rerere]\n\tenabled = false\n");
        base(path, "base", "base").await;
        run(path, &["switch", "--quiet", "-c", "other"]).await;
        commit(path, [("a.txt", "theirs"), ("b.txt", "theirs")], "theirs").await;
        run(path, &["switch", "--quiet", "main"]).await;
        commit(path, [("a.txt", "one"), ("b.txt", "base")], "one").await;
        write(path, "b.txt", "mine");
        stops(path, &["rebase", "--autostash", "other"]).await;

        let (went, undo) = resolve(path, &["a.txt"]).await;
        went.expect("rebased");
        let stash = || git(path, &["stash", "list"], LOCAL);
        assert!(!stash().await.expect("stash").is_empty(), "kept by git");
        act(path, &undo).await.expect("undone");

        assert!(stash().await.expect("stash").is_empty());
        assert_eq!(read(path, "b.txt"), "top\ntheirs\nbottom\n");
        run(path, &["rebase", "--abort"]).await;
        assert_eq!(read(path, "b.txt"), "top\nmine\nbottom\n");
    });
}
