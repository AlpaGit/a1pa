//! A changed file's diff, read from a real repository in a temporary folder (no network). The
//! repositories are made with plain git, and each file's change is written as the panel lists it.

use super::*;
use crate::run::git;
use crate::tests::{repo, rt};

fn change(path: &str, kind: ChangeKind, staged: bool, from: Option<&str>) -> Change {
    Change {
        path: path.into(),
        kind,
        staged,
        added: None,
        removed: None,
        from: from.map(str::to_string),
    }
}

/// The lines of a diff as `git diff` draws them: their numbers, their sign, their text.
fn lines(diff: &Diff) -> Vec<String> {
    diff.rows
        .iter()
        .filter_map(|r| match r {
            DiffRow::Line(l) => {
                let sign = match l.mark {
                    DiffMark::Added => '+',
                    DiffMark::Removed => '-',
                    DiffMark::Kept => ' ',
                };
                let n = |n: Option<u32>| n.map_or("_".to_string(), |n| n.to_string());
                Some(format!("{} {} {sign}{}", n(l.old), n(l.new), l.text))
            }
            _ => None,
        })
        .collect()
}

/// Git in `path`, to its end.
async fn run(path: &Path, args: &[&str]) {
    git(path, args, LOCAL).await.expect("git");
}

/// The panel's look, a file's diff and a commit's input leave the index as it is, even with a
/// file touched but not changed: none of them ever replaces it under a git that reads it (a
/// sync's step, the user's own). A file added beside it makes the look count lines.
#[test]
fn reads_leave_the_index_as_it_is() {
    let rt = rt();
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path();
    rt.block_on(async {
        if !repo(path).await {
            return;
        }
        std::fs::write(path.join("b.txt"), "new\n").expect("write");
        run(path, &["add", "b.txt"]).await;
        // The same bytes, a later time: what a save that changes nothing leaves.
        std::fs::File::options()
            .write(true)
            .open(path.join("a.txt"))
            .and_then(|f| f.set_modified(std::time::SystemTime::now() + Duration::from_secs(2)))
            .expect("touched");
        let index = path.join(".git").join("index");
        let before = std::fs::read(&index).expect("the index");
        let Probe::Repo(look) = crate::probe(path).await else {
            panic!("a look");
        };
        let added = look.changes.iter().find(|c| c.path == "b.txt");
        assert_eq!(added.and_then(|c| c.added), Some(1), "its lines counted");
        let touched = change("a.txt", ChangeKind::Modified, false, None);
        file_diff(path, &touched).await.expect("a diff");
        crate::commit_input(path, 4096).await.expect("an input");
        assert!(std::fs::read(&index).expect("the index") == before);
    });
}

/// A file changed in place: its lines added and removed among the ones kept, numbered on each
/// side; staged and not, each part said, staged first (what the row counts). A rename with
/// changes is paired with its old name; a path with brackets is that path, not a pattern.
#[test]
fn a_change_reads_as_git_diff_draws_it() {
    let rt = rt();
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path();
    rt.block_on(async {
        if !repo(path).await {
            return;
        }
        std::fs::write(path.join("a.txt"), "one\ntwo\nthree\nfour\n").expect("write");
        std::fs::write(path.join("old.rs"), "1\n2\n3\n4\n5\n6\n").expect("write");
        std::fs::create_dir_all(path.join("app/[id]")).expect("dir");
        std::fs::create_dir_all(path.join("app/i")).expect("dir");
        std::fs::write(path.join("app/[id]/page.tsx"), "route\n").expect("write");
        std::fs::write(path.join("app/i/page.tsx"), "other\n").expect("write");
        run(path, &["add", "--all"]).await;
        run(path, &["commit", "--quiet", "-m", "files"]).await;
        std::fs::write(path.join("a.txt"), "one\n2\nthree\nfour\n").expect("write");
        run(path, &["add", "a.txt"]).await;
        std::fs::write(path.join("a.txt"), "one\n2\nthree\nfour\nfive\n").expect("write");
        run(path, &["mv", "old.rs", "new.rs"]).await;
        std::fs::write(path.join("new.rs"), "1\n2\n3\n4\n5\nsix\n").expect("write");
        run(path, &["add", "new.rs"]).await;
        std::fs::write(path.join("app/[id]/page.tsx"), "route changed\n").expect("write");
        std::fs::write(path.join("app/i/page.tsx"), "other changed\n").expect("write");

        let a = change("a.txt", ChangeKind::Modified, true, None);
        let diff = file_diff(path, &a).await.expect("diff");
        assert_eq!(diff.rows.first(), Some(&DiffRow::Part(true)));
        assert!(matches!(&diff.rows[1], DiffRow::Hunk(h) if h.starts_with("@@ -1,4 +1,4 @@")));
        assert!(diff.rows.contains(&DiffRow::Part(false)));
        assert_eq!(
            lines(&diff),
            [
                "1 1  one",
                "2 _ -two",
                "_ 2 +2",
                "3 3  three",
                "4 4  four",
                // What is not staged yet, after.
                "2 2  2",
                "3 3  three",
                "4 4  four",
                "_ 5 +five",
            ]
        );
        assert_eq!((diff.more_lines, diff.more_files), (0, 0));

        let moved = change("new.rs", ChangeKind::Renamed, true, Some("old.rs"));
        let diff = file_diff(path, &moved).await.expect("diff");
        assert_eq!(
            lines(&diff),
            ["3 3  3", "4 4  4", "5 5  5", "6 _ -6", "_ 6 +six"]
        );

        let route = change("app/[id]/page.tsx", ChangeKind::Modified, false, None);
        let diff = file_diff(path, &route).await.expect("diff");
        assert_eq!(lines(&diff), ["1 _ -route", "_ 1 +route changed"]);
    });
}

/// A new file is all added, a deleted one all removed, a binary file says so in a row, a
/// conflict shows git's markers as they stand.
#[test]
fn new_deleted_binary_and_conflicted_files() {
    let rt = rt();
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path();
    rt.block_on(async {
        if !repo(path).await {
            return;
        }
        std::fs::write(path.join("gone.txt"), "bye\n").expect("write");
        run(path, &["add", "--all"]).await;
        run(path, &["commit", "--quiet", "-m", "gone"]).await;
        run(path, &["switch", "--quiet", "-c", "other"]).await;
        std::fs::write(path.join("a.txt"), "theirs\n").expect("write");
        run(path, &["commit", "--quiet", "-am", "theirs"]).await;
        run(path, &["switch", "--quiet", "main"]).await;
        std::fs::write(path.join("a.txt"), "ours\n").expect("write");
        run(path, &["commit", "--quiet", "-am", "ours"]).await;
        assert!(
            git(path, &["merge", "--quiet", "other"], LOCAL)
                .await
                .is_err()
        );
        std::fs::remove_file(path.join("gone.txt")).expect("remove");
        std::fs::write(path.join("fresh.rs"), "fn main() {}\n").expect("write");
        std::fs::write(path.join("blob.bin"), [0u8, 159, 146, 150, 0]).expect("write");

        let fresh = change("fresh.rs", ChangeKind::Untracked, false, None);
        let diff = file_diff(path, &fresh).await.expect("diff");
        assert_eq!(lines(&diff), ["_ 1 +fn main() {}"]);
        let gone = change("gone.txt", ChangeKind::Deleted, false, None);
        let diff = file_diff(path, &gone).await.expect("diff");
        assert_eq!(lines(&diff), ["1 _ -bye"]);
        let blob = change("blob.bin", ChangeKind::Untracked, false, None);
        let diff = file_diff(path, &blob).await.expect("diff");
        assert_eq!(diff.rows, [DiffRow::Binary]);
        let both = change("a.txt", ChangeKind::Conflicted, false, None);
        let diff = file_diff(path, &both).await.expect("diff");
        let shown = lines(&diff);
        assert!(
            shown.iter().any(|l| l.ends_with("+<<<<<<< HEAD")),
            "{shown:?}"
        );
        assert!(shown.iter().any(|l| l.ends_with("+theirs")), "{shown:?}");
    });
}

/// A large change is read within bounds, cut at a line's end, the lines left out counted; a new
/// folder reads file by file, and a repository of its own in it says it cannot be read.
#[test]
fn a_large_change_is_cut_and_a_new_folder_reads_file_by_file() {
    let rt = rt();
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path();
    rt.block_on(async {
        if !repo(path).await {
            return;
        }
        let line = "x".repeat(99);
        let big: String = (0..4000).map(|_| format!("{line}\n")).collect();
        std::fs::write(path.join("big.txt"), &big).expect("write");
        std::fs::create_dir_all(path.join("src/inner")).expect("dir");
        std::fs::write(path.join("src/one.rs"), "1\n").expect("write");
        std::fs::write(path.join("src/two.rs"), "2\n").expect("write");
        run(&path.join("src/inner"), &["init", "--quiet"]).await;
        std::fs::write(path.join("src/inner/x.txt"), "x\n").expect("write");

        let big = change("big.txt", ChangeKind::Untracked, false, None);
        let diff = file_diff(path, &big).await.expect("diff");
        let shown = lines(&diff).len();
        assert!(shown > 2000 && shown < 4000, "{shown}");
        // Every line read is whole, and those left out are counted.
        assert!(lines(&diff).iter().all(|l| l.ends_with(&line)));
        assert_eq!(shown + diff.more_lines, 4000);

        let folder = change("src/", ChangeKind::Untracked, false, None);
        let diff = file_diff(path, &folder).await.expect("diff");
        let files = diff
            .rows
            .iter()
            .filter(|r| matches!(r, DiffRow::File(_)))
            .count();
        assert_eq!(files, 3, "{:?}", diff.rows);
        assert!(diff.rows.contains(&DiffRow::Unread), "{:?}", diff.rows);
        assert_eq!(lines(&diff), ["_ 1 +1", "_ 1 +2"]);
    });
}
