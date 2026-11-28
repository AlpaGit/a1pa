//! What turns left heavy, and an unusual commit taken back, against real repositories in a
//! temporary folder (no network). Sizes come from files made long without writing them.
use super::tests::{configure, empty_repo, repo, rev, rt, with_remote};
use super::*;
use crate::run::git;

/// A file of `bytes`, made at once (its length set, nothing written).
fn sized(path: &Path, bytes: u64) {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).expect("dir");
    }
    std::fs::File::create(path)
        .and_then(|f| f.set_len(bytes))
        .expect("sized");
}

/// The heavy entries git does not follow, the heaviest first: a large file whatever its name, a
/// journal, an ignored cache of archives, a copy of a repository; a small journal, a build's own
/// folder, a worktree git knows and what git follows (a rename staged) stay out.
#[test]
fn heavy_leftovers_are_found() {
    let rt = rt();
    let dir = tempfile::tempdir().expect("tempdir");
    let root = dir.path().join("work");
    rt.block_on(async {
        if !repo(&root).await {
            return;
        }
        std::fs::write(root.join(".gitignore"), ".cache/\ntarget/\n").expect("write");
        sized(&root.join("weights.gguf"), LARGE);
        sized(&root.join("gc.log"), 2 << 20);
        sized(&root.join("small.log"), 10);
        sized(&root.join(".cache/evidence.tar.gz"), 3 << 20);
        sized(&root.join("target/debug/a1pa.exe"), LARGE * 2);
        sized(&root.join("clone/.git/HEAD"), 10);
        sized(&root.join("clone/data.bin"), (5 << 20) / 2);
        git(&root, &["worktree", "add", "-q", "live"], LOCAL)
            .await
            .expect("worktree");
        sized(&root.join("live/data.bin"), (5 << 20) / 2);
        git(&root, &["mv", "a.txt", "b.txt"], LOCAL)
            .await
            .expect("mv");
        let found = untracked(&root)
            .await
            .expect("listed")
            .weigh()
            .await
            .expect("looked");
        let rows: Vec<(&str, HeavyKind, bool)> = found
            .rows
            .iter()
            .map(|h| (h.path.as_str(), h.kind, h.ignored))
            .collect();
        assert_eq!(
            rows,
            vec![
                ("weights.gguf", HeavyKind::Large, false),
                (".cache/", HeavyKind::Archive, true),
                ("clone/", HeavyKind::RepoCopy, false),
                ("gc.log", HeavyKind::Log, false),
            ]
        );
        assert!(found.rows.iter().all(|h| h.changed > 0 && !h.more));
        assert_eq!(found.rows[1].bytes, 3 << 20);
    });
}

/// An entry put aside goes at once and is listed as waiting; brought back, it is there again, and
/// never brought over what took its place; an entry git follows, or a path out of the
/// repository, is never put aside.
#[test]
fn an_entry_put_aside_waits_and_comes_back() {
    let rt = rt();
    let dir = tempfile::tempdir().expect("tempdir");
    let root = dir.path().join("work");
    rt.block_on(async {
        if !repo(&root).await {
            return;
        }
        sized(&root.join(".cache/evidence.tar.gz"), 3 << 20);
        let aside = |path: &str, stamp: u64| Op::SetAside {
            path: path.into(),
            stamp,
        };
        act(&root, &aside(".cache/", 7)).await.expect("put aside");
        let kept = aside_at(&root, ".cache/", 7).await.expect("waiting");
        assert!(!root.join(".cache").exists() && kept.join("evidence.tar.gz").exists());
        let left = left_aside(&root, true).await;
        let a = &left[0];
        assert!(left.len() == 1 && a.stamp == 7 && a.path == kept);
        assert!(!a.kept && !a.sent && !a.played);
        assert!(a.from.as_deref().is_some_and(|f| f.ends_with(".cache")));
        let back = Op::BringBack {
            path: ".cache/".into(),
            stamp: 7,
        };
        act(&root, &back).await.expect("brought back");
        assert!(root.join(".cache/evidence.tar.gz").exists());
        assert!(left_aside(&root, true).await.is_empty());
        assert_eq!(
            act(&root, &back).await.err(),
            Some(GitError::PlaceTaken),
            "there"
        );

        for path in ["a.txt", "../x", ".git/", "clone/../a.txt"] {
            assert!(act(&root, &aside(path, 8)).await.is_err(), "{path}");
        }
        assert!(root.join("a.txt").exists());
    });
}

fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("time")
        .as_secs() as i64
}

/// `FILES` files under `out/`, a byte each.
fn many(at: &Path) {
    std::fs::create_dir_all(at.join("out")).expect("dir");
    for k in 0..FILES {
        std::fs::write(at.join(format!("out/{k}.txt")), "x").expect("write");
    }
}

/// A recent commit of many files is unusual, weighed once for its id.
#[test]
fn a_commit_of_many_files_is_unusual() {
    let rt = rt();
    let dir = tempfile::tempdir().expect("tempdir");
    let work = dir.path().join("work");
    rt.block_on(async {
        if !repo(&work).await {
            return;
        }
        many(&work);
        commit_all(&work).await;
        let (big, carried) = unusual(&work, now(), None).await;
        let big = big.expect("unusual");
        assert_eq!(
            (big.files, big.bytes, big.pushed),
            (FILES, u64::from(FILES), false)
        );
        // A sync that read HEAD there takes the same weighing again, while the commit is recent.
        let at = crate::unusual::unusual_at(&work, now(), &big.oid).await;
        assert_eq!(at.as_ref(), Some(&big));
        let later = now() + 2 * 24 * 3600;
        assert_eq!(
            crate::unusual::unusual_at(&work, later, &big.oid).await,
            None
        );
        // Weighed once for its id: what the last look found is taken again while HEAD stays.
        let small = Carried {
            files: 1,
            ..carried.expect("carried")
        };
        assert_eq!(
            unusual(&work, now(), Some(small.clone())).await,
            (None, Some(small))
        );
    });
}

/// While no remote has it, a commit is taken off the branch (its files stay, no longer added,
/// what else is staged stays staged, a version of its own staged since included) and put back
/// as it was. A commit made since is never
/// touched, nor a commit at a detached HEAD.
#[test]
fn an_unusual_commit_is_taken_off_the_branch_and_put_back() {
    let rt = rt();
    let dir = tempfile::tempdir().expect("tempdir");
    let work = dir.path().join("work");
    rt.block_on(async {
        if !repo(&work).await {
            return;
        }
        many(&work);
        commit_all(&work).await;
        let big = rev(&work, "HEAD").await;
        std::fs::write(work.join("extra.txt"), "x").expect("write");
        std::fs::write(work.join("out/0.txt"), "y").expect("write");
        git(&work, &["add", "extra.txt", "out/0.txt"], LOCAL)
            .await
            .expect("add");
        act(&work, &Op::Uncommit(big.clone()))
            .await
            .expect("taken off");
        assert_ne!(rev(&work, "HEAD").await, big);
        assert!(work.join("out/1.txt").exists());
        assert_eq!(
            listed(&work).await,
            "out/0.txt\n",
            "no longer added, but what was staged since"
        );
        act(&work, &Op::Recommit(big.clone()))
            .await
            .expect("put back");
        assert_eq!(
            changes(&work).await,
            "A  extra.txt\nM  out/0.txt\n",
            "as committed, with what was staged since"
        );

        std::fs::write(work.join("a.txt"), "later\n").expect("write");
        commit_all(&work).await;
        assert_eq!(
            act(&work, &Op::Uncommit(big.clone())).await,
            Err(GitError::Moved)
        );
        let later = rev(&work, "HEAD").await;
        git(&work, &["checkout", "--quiet", "--detach"], LOCAL)
            .await
            .expect("detach");
        assert_eq!(
            act(&work, &Op::Uncommit(later.clone())).await,
            Err(GitError::Moved)
        );
        assert_eq!(rev(&work, "HEAD").await, later, "a detached HEAD stays");
    });
}

/// A commit the remote has is undone by a commit of its own, never rewritten; its Undo takes
/// that commit away again.
#[test]
fn a_pushed_commit_is_undone_by_a_commit() {
    let rt = rt();
    let dir = tempfile::tempdir().expect("tempdir");
    rt.block_on(async {
        let Some((work, _)) = with_remote(dir.path()).await else {
            return;
        };
        many(&work);
        commit_all(&work).await;
        let oid = rev(&work, "HEAD").await;
        git(&work, &["push", "--quiet", "origin", "main"], LOCAL)
            .await
            .expect("push");
        act(&work, &Op::Uncommit(oid.clone()))
            .await
            .expect("undone");
        assert_eq!(rev(&work, "HEAD^").await, oid, "a commit that undoes it");
        assert!(!work.join("out/0.txt").exists());
        std::fs::write(work.join("extra.txt"), "x").expect("write");
        git(&work, &["add", "extra.txt"], LOCAL).await.expect("add");
        act(&work, &Op::Recommit(oid.clone()))
            .await
            .expect("its undoing goes");
        assert_eq!(rev(&work, "HEAD").await, oid);
        assert!(work.join("out/0.txt").exists());
        assert_eq!(changes(&work).await, "A  extra.txt\n", "still staged");
    });
}

/// A first commit taken back leaves its branch unborn, its files there and no longer added; put
/// back, it is the branch's commit again.
#[test]
fn a_first_commit_taken_back_leaves_the_branch_unborn() {
    let rt = rt();
    let dir = tempfile::tempdir().expect("tempdir");
    let first = dir.path().join("first");
    rt.block_on(async {
        if !empty_repo(&first).await {
            return;
        }
        configure(
            &first.join(".git"),
            "[user]\n\tname = T\n\temail = t@example.com\n",
        );
        many(&first);
        commit_all(&first).await;
        let oid = rev(&first, "HEAD").await;
        act(&first, &Op::Uncommit(oid.clone()))
            .await
            .expect("taken off");
        assert!(
            git(&first, &["rev-parse", "--verify", "--quiet", "HEAD"], LOCAL)
                .await
                .is_err(),
            "unborn"
        );
        assert_eq!(listed(&first).await, "", "no longer added");
        act(&first, &Op::Recommit(oid.clone()))
            .await
            .expect("put back");
        assert_eq!(rev(&first, "HEAD").await, oid);
    });
}

/// What git follows under `out/` (one process: the tests here count them).
async fn listed(at: &Path) -> String {
    git(at, &["ls-files", "out"], LOCAL)
        .await
        .expect("ls-files")
}

/// What git sees changed, in short.
async fn changes(at: &Path) -> String {
    git(at, &["status", "--porcelain"], LOCAL)
        .await
        .expect("status")
}

/// Everything committed, by plain git (two processes).
async fn commit_all(at: &Path) {
    git(at, &["add", "--all"], LOCAL).await.expect("add");
    git(at, &["commit", "--quiet", "--message", "c"], LOCAL)
        .await
        .expect("commit");
}

/// A folder's files for an `@`: those git follows first, then those it would add, never one its
/// rules leave out; `most` at most, git stopped there.
#[test]
fn a_folders_files_come_followed_first_within_the_most() {
    let rt = rt();
    let dir = tempfile::tempdir().expect("tempdir");
    let root = dir.path().join("work");
    rt.block_on(async {
        if !repo(&root).await {
            return;
        }
        std::fs::write(root.join(".gitignore"), "skip.txt\n").expect("write");
        std::fs::write(root.join("new.txt"), "x").expect("write");
        std::fs::write(root.join("skip.txt"), "x").expect("write");
        let all = files_in(&root, 100).await.expect("listed");
        assert_eq!(all.first().map(String::as_str), Some("a.txt"), "{all:?}");
        assert!(all.iter().any(|f| f == "new.txt"), "{all:?}");
        assert!(!all.iter().any(|f| f == "skip.txt"), "{all:?}");
        assert_eq!(files_in(&root, 2).await.map(|f| f.len()), Some(2));
    });
}
