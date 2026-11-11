//! The passage of a diff a comment is on, as the agent reads it: the hunk's header, a few lines
//! before and after, and the lines commented marked `>`, each with its numbers before and after
//! the change and its sign, as `git diff` shows them.

use std::fmt::Write;

use serde::{Deserialize, Serialize};

use crate::git::{DiffMark, DiffRow};

/// Lines of the diff shown around those commented, on each side, within their hunk.
const AROUND: usize = 3;
/// Past this many lines commented, the passage keeps their first and last halves and counts the
/// rest: a comment on a whole new file would carry the file twice (it is in the folder).
const LONGEST: usize = 100;
/// Characters of a line kept in a passage: its start says which line it is.
const LINE_CHARS: usize = 500;

/// Which numbering a comment's lines are named by: the file before the change (lines removed
/// only), or as it is now. Copy: a plain tag, read by value.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Side {
    Old,
    New,
}

/// Where a comment goes in a diff: the file of a new folder its lines are in (None: the file
/// shown), the part they are in when the file has a staged one and one that is not (`true`:
/// staged, numbered as HEAD and the index; `false`: not staged, as the index and the working
/// tree), its side, its first and last line there, and its passage.
#[derive(Debug, PartialEq, Eq)]
pub struct Target {
    pub file: Option<String>,
    pub part: Option<bool>,
    pub side: Side,
    pub from: u32,
    pub to: u32,
    pub passage: String,
}

/// The target of a comment on rows `first` to `last` of `rows` (a file's diff as read): None
/// when no line of the diff is among them (a hunk's header, a note), or when they are not rows.
pub fn target(rows: &[DiffRow], first: usize, last: usize) -> Option<Target> {
    let (first, last) = (first.min(last), first.max(last));
    if first >= rows.len() {
        return None;
    }
    let last = last.min(rows.len() - 1);
    let picked = || {
        rows[first..=last].iter().filter_map(|r| match r {
            DiffRow::Line(l) => Some(l),
            _ => None,
        })
    };
    picked().next()?;
    // Removed lines alone are named as the file was; anything else as it is now.
    let side = if picked().all(|l| l.mark == DiffMark::Removed) {
        Side::Old
    } else {
        Side::New
    };
    let number = |l: &crate::git::DiffLine| match side {
        Side::Old => l.old,
        Side::New => l.new,
    };
    let from = picked().find_map(number)?;
    let to = picked().filter_map(number).next_back()?;
    // The file and the part the first line is in: the nearest of each above it.
    let file = rows[..=first].iter().rev().find_map(|r| match r {
        // Owned: the comment keeps its file's path.
        DiffRow::File(f) => Some(f.clone()),
        _ => None,
    });
    let part = rows[..=first].iter().rev().find_map(|r| match r {
        DiffRow::Part(staged) => Some(*staged),
        _ => None,
    });
    Some(Target {
        file,
        part,
        side,
        from,
        to,
        passage: passage(rows, first, last),
    })
}

/// The passage of rows `first` to `last`: the header of the hunk they start in, `AROUND` lines
/// before and after them within it, those commented marked; the header of each other hunk they
/// run into, in its place.
fn passage(rows: &[DiffRow], first: usize, last: usize) -> String {
    // The hunk's lines run back to its header, and on to the next row that is no line.
    let header = rows[..=first].iter().rposition(|r| !is_line(r));
    let start = header.map_or(0, |h| h + 1);
    let end = rows[last..]
        .iter()
        .position(|r| !is_line(r))
        .map_or(rows.len(), |p| last + p);
    let from = first.saturating_sub(AROUND).max(start);
    let to = (last + AROUND + 1).min(end);
    // The widest number shown: every line's numbers take its width.
    let width = rows[from..to]
        .iter()
        .filter_map(|r| match r {
            DiffRow::Line(l) => l.old.max(l.new),
            _ => None,
        })
        .max()
        .and_then(|n| n.checked_ilog10())
        .map_or(1, |d| d as usize + 1);
    // Allocated: the passage, once per comment written.
    let mut out = String::new();
    if let Some(DiffRow::Hunk(h)) = header.map(|h| &rows[h]) {
        out.push_str(h);
        out.push('\n');
    }
    let picked = last + 1 - first;
    for (k, row) in rows.iter().enumerate().take(to).skip(from) {
        let l = match row {
            DiffRow::Line(l) => l,
            // Another hunk the lines run into: its header says where they jump to.
            DiffRow::Hunk(h) => {
                out.push_str(h);
                out.push('\n');
                continue;
            }
            _ => continue,
        };
        let inside = (first..=last).contains(&k);
        // A long range keeps its two ends, the middle counted once.
        if inside && picked > LONGEST {
            let at = k - first;
            if at == LONGEST / 2 {
                let _ = writeln!(out, "  [{} lines]", picked - LONGEST);
            }
            if at >= LONGEST / 2 && at < picked - LONGEST / 2 {
                continue;
            }
        }
        let sign = match l.mark {
            DiffMark::Added => '+',
            DiffMark::Removed => '-',
            DiffMark::Kept => ' ',
        };
        // A line of minified code can weigh KiB: its start says which it is.
        let cut = l.text.char_indices().nth(LINE_CHARS).map(|(i, _)| i);
        let text = cut.map_or(l.text.as_str(), |i| &l.text[..i]);
        let _ = writeln!(
            out,
            "{} {:>width$} {:>width$} {sign}{text}{}",
            if inside { '>' } else { ' ' },
            Num(l.old),
            Num(l.new),
            if cut.is_some() { "\u{2026}" } else { "" },
        );
    }
    out
}

fn is_line(row: &DiffRow) -> bool {
    matches!(row, DiffRow::Line(_) | DiffRow::NoNewline)
}

/// A line number on its side, or room for one (padded by the format's width).
struct Num(Option<u32>);

impl std::fmt::Display for Num {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self.0 {
            Some(n) => std::fmt::Display::fmt(&n, f),
            None => f.pad(""),
        }
    }
}
