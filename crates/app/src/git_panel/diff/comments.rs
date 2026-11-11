//! Review comments on the lines shown (`alpaa_engine::feedback`): a click in a line's margin or
//! on its numbers, or Enter on the line cursor, opens a field at the page's foot to comment that
//! line, or the lines picked (a click, Shift and a click, Shift and the arrows); the comments
//! show under the last line they are on (one whose line is gone, first), and the bar at the foot
//! sends them all to the agent in one message: to the conversation shown, or to another one at
//! work in the repository.
//!
//! What is typed is kept as it is typed (AGENTS.md §3: never lose what the user typed, even in a
//! crash); Escape closes the field and keeps it; a comment emptied is taken out, offered back.

mod editor;
mod pick;
mod send;

use std::path::{Path, PathBuf};

use alpaa_engine::feedback::{Comment, Side, Target, recipients};
use alpaa_engine::git::DiffRow;
use alpaa_ui::TextArea;
use gpui::{Context, Entity, SharedString, Subscription};

use super::draw::Row;
use super::{Body, DiffView};
use crate::strings as s;

/// A row of the list: a row of the lines read, or a comment under the last line it is on (one
/// whose line is gone: `true`). Copy: two small tags, read by value for each row drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Slot {
    Row(usize),
    Comment(u32, bool),
}

/// The field a comment is written in: the conversation and the file it is on (the page may
/// show another one meanwhile), the comment it is (None: nothing typed yet), its words before an
/// edit (offered back if it is emptied), where it goes, and what its head says.
pub(super) struct Editor {
    pub field: Entity<TextArea>,
    pub conv: String,
    pub root: PathBuf,
    pub path: String,
    pub n: Option<u32>,
    pub before: Option<String>,
    pub target: Target,
    pub head: SharedString,
    _sub: Subscription,
}

/// Where comment lines `from` to `to` on `side` are, said for the user ("Lines 10 to 12").
pub(super) fn lines_said(side: Side, from: u32, to: u32) -> String {
    let (one, many) = match side {
        Side::New => (s::comment_at_line(), s::comment_at_lines()),
        Side::Old => (s::comment_at_removed(), s::comment_at_removed_lines()),
    };
    // Allocated: the words, once per comment drawn or field opened.
    if from == to {
        one.replace("{n}", &from.to_string())
    } else {
        many.replace("{a}", &from.to_string())
            .replace("{b}", &to.to_string())
    }
}

/// The rows of the list: `drawn` (the rows of `rows`, the diff of `path` as read), each comment
/// of `comments` after the last line it is on (in its file of a new folder, in its part of a file
/// with both), in the order given; one whose line is no longer in the diff, first.
pub(super) fn slots(
    drawn: &[Row],
    rows: &[DiffRow],
    path: &str,
    comments: &[&Comment],
) -> Vec<Slot> {
    // Each line row with where it is: its file (a new folder's), its part, its numbers.
    let mut file = path;
    let mut part = None;
    // Built once per change: a place per row of the diff.
    let places: Vec<(&str, Option<bool>)> = rows
        .iter()
        .map(|r| {
            match r {
                DiffRow::File(f) => file = f.as_str(),
                DiffRow::Part(staged) => part = Some(*staged),
                _ => {}
            }
            (file, part)
        })
        .collect();
    // The row of the diff's line `to` on `side`, in the comment's file and part.
    let after = |c: &Comment| {
        drawn.iter().position(|r| match r {
            Row::Line { at, .. } => match (rows.get(*at), places.get(*at)) {
                (Some(DiffRow::Line(l)), Some(&(f, p))) => {
                    let n = match c.side {
                        Side::Old => l.old,
                        Side::New => l.new,
                    };
                    f == c.path && p == c.part && n == Some(c.to)
                }
                _ => false,
            },
            _ => false,
        })
    };
    // Built once per change: a slot per row, and one per comment.
    let mut out: Vec<Slot> = Vec::with_capacity(drawn.len() + comments.len());
    let mut placed: Vec<(usize, u32)> = Vec::with_capacity(comments.len());
    for c in comments {
        match after(c) {
            Some(k) => placed.push((k, c.n)),
            None => out.push(Slot::Comment(c.n, true)),
        }
    }
    // Stable: comments on one line keep their order.
    placed.sort_by_key(|p| p.0);
    let mut next = placed.iter().peekable();
    for k in 0..drawn.len() {
        out.push(Slot::Row(k));
        while let Some((_, n)) = next.next_if(|p| p.0 == k) {
            out.push(Slot::Comment(*n, false));
        }
    }
    out
}

impl DiffView {
    /// The conversation whose comments show here, and the repository and path of the file whose
    /// rows are drawn (a file being read next is not commented before its rows come).
    pub(super) fn commented(&self) -> Option<(&str, &Path, &str)> {
        let conv = self.asked.as_ref()?.conv.as_deref()?;
        let (root, path) = self.drawn_file.as_ref()?;
        Some((conv, root.as_path(), path.as_str()))
    }

    /// The comments of the file drawn, as the model holds them.
    pub(super) fn file_comments<'a>(&self, cx: &'a gpui::App) -> Vec<&'a Comment> {
        let Some((conv, root, path)) = self.commented() else {
            return Vec::new();
        };
        // Borrowed from the model: a handful, filtered once per placing.
        self.model
            .read(cx)
            .comments(conv)
            .iter()
            .filter(|c| c.on(root, path))
            .collect()
    }

    /// The rows of the list again: the lines read, each comment after the last line it is on;
    /// and the other conversations that work in the repository. Called when the lines, the
    /// comments or the list change, never per frame.
    pub(super) fn place(&mut self, cx: &mut Context<Self>) {
        self.others = self.read_others(cx);
        let comments = self.file_comments(cx);
        let slots = match (&self.body, &self.drawn_file) {
            (Body::Rows(drawn), Some((_, path))) => {
                let rows = self.last.as_ref().map(|d| d.rows.as_slice()).unwrap_or(&[]);
                slots(&drawn.rows, rows, path, &comments)
            }
            // No lines to show (the file has no changes left): its comments still do.
            _ => comments.iter().map(|c| Slot::Comment(c.n, true)).collect(),
        };
        self.slots = slots;
        cx.notify();
    }

    /// The other conversations the comments may go to (`feedback::recipients`): their ids and
    /// titles, and whether they are at work.
    fn read_others(&self, cx: &gpui::App) -> Vec<(String, String, bool)> {
        let Some((conv, root, _)) = self.commented() else {
            return Vec::new();
        };
        let m = self.model.read(cx);
        let at_work = |id: &str| m.threads.get(id).is_some_and(|t| t.at_work());
        // Borrowed: the repositories of the comments, a handful.
        let mut roots: Vec<&Path> = m.comments(conv).iter().map(|c| c.root.as_path()).collect();
        roots.push(root);
        roots.sort_unstable();
        roots.dedup();
        let now = chrono::Utc::now().timestamp_millis();
        recipients(&m.list, conv, &roots, now, at_work)
            .into_iter()
            // Owned: kept for the menu, until the list changes.
            .map(|r| (r.id.clone(), r.title.clone(), at_work(&r.id)))
            .collect()
    }

    /// The slot of row `k` of the lines read.
    fn slot_of(&self, k: usize) -> Option<usize> {
        self.slots.iter().position(|s| *s == Slot::Row(k))
    }

    /// Whether row `k` is a line of the diff (a comment's place).
    fn is_line(&self, k: usize) -> bool {
        matches!(&self.body, Body::Rows(d) if matches!(d.rows.get(k), Some(Row::Line { .. })))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alpaa_engine::git::{Diff, DiffLine, DiffMark};

    fn line(mark: DiffMark, old: Option<u32>, new: Option<u32>) -> DiffRow {
        DiffRow::Line(DiffLine {
            mark,
            old,
            new,
            text: "x".into(),
        })
    }

    fn comment(n: u32, path: &str, part: Option<bool>, side: Side, to: u32) -> Comment {
        Comment {
            n,
            root: "D:/p".into(),
            path: path.into(),
            part,
            side,
            from: to,
            to,
            body: "b".into(),
            passage: String::new(),
        }
    }

    /// Each comment comes after the last line it is on, those on one line in their order, a
    /// removed line found by its number before the change, in its own part; one whose line is
    /// gone, first.
    #[test]
    fn comments_show_under_their_last_line() {
        let _lang = crate::strings::tests::in_lang(alpaa_engine::lang::Lang::En);
        let diff = Diff {
            rows: vec![
                DiffRow::Part(true),
                DiffRow::Hunk("@@ -1,2 +1,2 @@".into()),
                line(DiffMark::Kept, Some(1), Some(1)),
                line(DiffMark::Removed, Some(2), None),
                line(DiffMark::Added, None, Some(2)),
                DiffRow::Part(false),
                DiffRow::Hunk("@@ -2 +2 @@".into()),
                line(DiffMark::Added, None, Some(2)),
            ],
            more_lines: 0,
            more_files: 0,
        };
        let drawn = super::super::draw::drawn(&diff);
        let row_of = |at: usize| {
            drawn
                .rows
                .iter()
                .position(|r| matches!(r, Row::Line { at: a, .. } if *a == at))
                .unwrap()
        };
        let (a, b, c, d, gone) = (
            comment(1, "a.rs", Some(true), Side::New, 2),
            comment(2, "a.rs", Some(true), Side::Old, 2),
            comment(3, "a.rs", Some(true), Side::New, 2),
            comment(4, "a.rs", Some(false), Side::New, 2),
            comment(5, "a.rs", Some(true), Side::New, 9),
        );
        let got = slots(&drawn.rows, &diff.rows, "a.rs", &[&a, &b, &c, &d, &gone]);
        let at = |slot: Slot| got.iter().position(|s| *s == slot).unwrap();
        assert_eq!(got[0], Slot::Comment(5, true));
        assert_eq!(at(Slot::Comment(2, false)), at(Slot::Row(row_of(3))) + 1);
        assert_eq!(at(Slot::Comment(1, false)), at(Slot::Row(row_of(4))) + 1);
        assert_eq!(at(Slot::Comment(3, false)), at(Slot::Row(row_of(4))) + 2);
        assert_eq!(at(Slot::Comment(4, false)), at(Slot::Row(row_of(7))) + 1);
    }

    /// In a new folder, a comment shows under the line of its own file.
    #[test]
    fn a_comment_in_a_new_folder_shows_in_its_file() {
        let diff = Diff {
            rows: vec![
                DiffRow::File("new/a.rs".into()),
                DiffRow::Hunk("@@ -0,0 +1 @@".into()),
                line(DiffMark::Added, None, Some(1)),
                DiffRow::File("new/b.rs".into()),
                DiffRow::Hunk("@@ -0,0 +1 @@".into()),
                line(DiffMark::Added, None, Some(1)),
            ],
            more_lines: 0,
            more_files: 0,
        };
        let drawn = super::super::draw::drawn(&diff);
        let b = comment(1, "new/b.rs", None, Side::New, 1);
        let got = slots(&drawn.rows, &diff.rows, "new/", &[&b]);
        let last = drawn
            .rows
            .iter()
            .rposition(|r| matches!(r, Row::Line { .. }))
            .unwrap();
        let at = got.iter().position(|s| *s == Slot::Row(last)).unwrap();
        assert_eq!(got[at + 1], Slot::Comment(1, false));
    }
}
