use std::path::{Path, PathBuf};

use super::*;
use crate::git::{DiffLine, DiffMark, DiffRow};

fn line(mark: DiffMark, old: Option<u32>, new: Option<u32>, text: &str) -> DiffRow {
    DiffRow::Line(DiffLine {
        mark,
        old,
        new,
        text: text.into(),
    })
}

/// A hunk of ten kept lines around a line changed: removed 10, added 10.
fn hunk() -> Vec<DiffRow> {
    let mut rows = vec![DiffRow::Hunk("@@ -4,12 +4,12 @@ fn main".into())];
    for n in 4..10 {
        rows.push(line(DiffMark::Kept, Some(n), Some(n), "k"));
    }
    rows.push(line(DiffMark::Removed, Some(10), None, "let b = 2;"));
    rows.push(line(DiffMark::Added, None, Some(10), "let b = 3;"));
    for n in 11..16 {
        rows.push(line(DiffMark::Kept, Some(n), Some(n), "k"));
    }
    rows
}

/// One line commented: named as the file is now, its hunk's header first, three lines around it
/// in the hunk, itself marked; the numbers at one width.
#[test]
fn a_line_commented_carries_its_hunk_around_it() {
    let rows = hunk();
    // Row 8 is line 10, added.
    let t = target(&rows, 8, 8).unwrap();
    assert_eq!((t.side, t.from, t.to), (Side::New, 10, 10));
    assert_eq!(
        t.passage,
        "@@ -4,12 +4,12 @@ fn main\n   8  8  k\n   9  9  k\n  10    -let b = 2;\n>    10 +let b = \
         3;\n  11 11  k\n  12 12  k\n  13 13  k\n"
    );
}

/// Removed lines alone are named as the file was; a range with any other line, as it is now;
/// a header alone is no target.
#[test]
fn the_side_follows_the_lines_commented() {
    let rows = hunk();
    let removed = target(&rows, 7, 7).unwrap();
    assert_eq!(
        (removed.side, removed.from, removed.to),
        (Side::Old, 10, 10)
    );
    let both = target(&rows, 8, 7).unwrap();
    assert_eq!((both.side, both.from, both.to), (Side::New, 10, 10));
    let wide = target(&rows, 5, 10).unwrap();
    assert_eq!((wide.side, wide.from, wide.to), (Side::New, 8, 12));
    assert_eq!(wide.passage.matches("\n>").count(), 6, "{}", wide.passage);
    assert_eq!(target(&rows, 0, 0), None);
}

/// A long range keeps its two ends and counts its middle once.
#[test]
fn a_long_range_keeps_its_ends() {
    let mut rows = vec![DiffRow::Hunk("@@ -0,0 +1,300 @@".into())];
    for n in 1..=300 {
        rows.push(line(DiffMark::Added, None, Some(n), "x"));
    }
    let t = target(&rows, 1, 300).unwrap();
    assert_eq!((t.from, t.to), (1, 300));
    assert_eq!(target(&rows, 400, 500), None, "no rows there");
    assert!(t.passage.contains("  [200 lines]\n"), "{}", t.passage);
    assert_eq!(t.passage.lines().count(), 1 + 100 + 1);
    assert!(t.passage.ends_with(">     300 +x\n"), "{}", t.passage);
}

fn meta(id: &str, updated: i64, folders: &[&str], trashed: bool) -> Meta {
    let mut m: Meta = serde_json::from_value(serde_json::json!({
        "id": id, "created": 1, "updated": updated,
    }))
    .expect("a meta");
    m.folders = folders.iter().map(PathBuf::from).collect();
    m.trashed = trashed.then_some(5);
    m
}

/// In a new folder, the file a line is in; in a file with both parts, the part it is in; a
/// range across two hunks, each one's header in the passage.
#[test]
fn a_target_knows_its_file_and_its_part() {
    let rows = vec![
        DiffRow::Part(true),
        DiffRow::Hunk("@@ -1 +1 @@".into()),
        line(DiffMark::Added, None, Some(1), "a"),
        DiffRow::Part(false),
        DiffRow::Hunk("@@ -1,2 +1,2 @@".into()),
        line(DiffMark::Kept, Some(1), Some(1), "a"),
        DiffRow::Hunk("@@ -40 +40 @@".into()),
        line(DiffMark::Added, None, Some(40), "z"),
    ];
    let staged = target(&rows, 2, 2).unwrap();
    assert_eq!((staged.file, staged.part), (None, Some(true)));
    let loose = target(&rows, 5, 7).unwrap();
    assert_eq!(loose.part, Some(false));
    assert!(
        loose.passage.contains("@@ -40 +40 @@\n>"),
        "{}",
        loose.passage
    );
    let folder = vec![
        DiffRow::File("new/a.rs".into()),
        DiffRow::Hunk("@@ -0,0 +1 @@".into()),
        line(DiffMark::Added, None, Some(1), "x"),
        DiffRow::File("new/b.rs".into()),
        DiffRow::Hunk("@@ -0,0 +1 @@".into()),
        line(DiffMark::Added, None, Some(1), "y"),
    ];
    assert_eq!(
        target(&folder, 5, 5).unwrap().file.as_deref(),
        Some("new/b.rs")
    );
}

/// Besides the conversation shown, those that work in the repository now: at work, or written
/// in within a day, neither settled, snoozed nor only imported; at work first. Never the trash,
/// never one whose folder holds the repository or is elsewhere.
#[test]
fn others_that_work_in_the_repository_are_offered() {
    let now = 100 * 3_600_000;
    let hours_ago = |h: i64| now - h * 3_600_000;
    let mut list = vec![
        meta("here", hours_ago(1), &["D:/proj"], false),
        meta("old", hours_ago(30), &["D:/proj"], false),
        meta("busy", hours_ago(30), &["D:/proj"], false),
        meta("sub", hours_ago(2), &["D:/proj/crates/a"], false),
        meta("recent", hours_ago(1), &["D:/proj"], false),
        meta("gone", hours_ago(1), &["D:/proj"], true),
        meta("home", hours_ago(1), &["D:/"], false),
        meta("else", hours_ago(1), &["D:/other"], false),
        meta("settled", hours_ago(1), &["D:/proj"], false),
        meta("imported", hours_ago(1), &["D:/proj"], false),
    ];
    list[8].settled = true;
    list[9].src = serde_json::from_value(serde_json::json!(["k", 1, 1])).ok();
    assert!(list[9].src.is_some(), "an import's source");
    let to = recipients(&list, "here", &[Path::new("D:/proj")], now, |id| {
        id == "busy"
    });
    let ids: Vec<&str> = to.iter().map(|m| m.id.as_str()).collect();
    assert_eq!(ids, ["busy", "recent", "sub"]);
}

fn comment(n: u32, root: &str, path: &str, side: Side, from: u32, to: u32) -> Comment {
    Comment {
        n,
        root: root.into(),
        path: path.into(),
        part: None,
        side,
        from,
        to,
        body: format!("  note {n}\n"),
        passage: "@@ -1 +1 @@\n> 1 1  ```x\n".into(),
    }
}

/// Files in their order, comments by their lines; removed lines named as the file was; the
/// repository named in each heading when there are several; a fence longer than the passage's.
#[test]
fn the_file_names_each_comment_where_it_is() {
    let one = text(&[
        comment(1, "D:/p", "b.rs", Side::New, 2, 4),
        comment(2, "D:/p", "a.rs", Side::Old, 7, 7),
    ]);
    assert!(one.starts_with("Review comments from the user on the changes in D:/p."));
    let a =
        one.find("## a.rs, removed line 7 (numbered before the change)\n\nnote 2\n\n````diff\n");
    let b = one.find("## b.rs, lines 2 to 4\n\nnote 1\n");
    assert!(a.unwrap() < b.unwrap(), "{one}");
    let two = text(&[
        comment(1, "D:/p", "a.rs", Side::New, 1, 1),
        comment(2, "D:/q", "a.rs", Side::New, 1, 1),
    ]);
    assert!(two.contains("## a.rs, line 1 (in D:/q)"), "{two}");
    let mut staged = comment(3, "D:/p", "a.rs", Side::New, 5, 5);
    staged.part = Some(true);
    let said = text(&[staged]);
    assert!(said.contains("line 5, in the staged changes"), "{said}");
    assert!(said.contains("Address each comment"), "{said}");
}

/// What is kept beside the conversation reads back as it was; none, its file goes.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_draft_is_kept_beside_its_chat() {
    let dir = tempfile::tempdir().unwrap();
    let engine = crate::plans::tests::engine(dir.path());
    let meta = engine.create();
    let draft = [comment(3, "D:/p", "a.rs", Side::New, 1, 2)];
    engine.keep_feedback(&meta.id, &draft);
    engine.inner.saver.flush();
    assert_eq!(engine.feedback(&meta.id).await, draft);
    engine.keep_feedback(&meta.id, &[]);
    engine.inner.saver.flush();
    assert!(!path(&engine.inner, &meta.id).exists());
    assert!(engine.feedback(&meta.id).await.is_empty());
}
