//! A diff's rows made ready to draw, once per read: each row's texts as drawn (numbers padded,
//! the sign before the line), so a frame only lays out the rows in view.

use alpaa_engine::activity::unfold::sign;
use alpaa_engine::changes::Mark;
use alpaa_engine::git::{Diff, DiffRow};
use alpaa_ui::{StyledExt, TextSize, Theme, space};
use gpui::{IntoElement, ParentElement, SharedString, Styled, div};

use crate::strings as s;

/// A row of the list.
#[derive(Debug, PartialEq)]
pub(super) enum Row {
    /// Room between two hunks, two parts, two files.
    Gap,
    /// What follows is staged, or not.
    Part(&'static str),
    /// A file of a new folder.
    File(SharedString),
    /// A hunk's header, as git writes it.
    Hunk(SharedString),
    /// A line: its row in the diff read (a comment's target is found there), its numbers
    /// before and after, padded to the widest, and its sign and text.
    Line {
        at: usize,
        mark: Mark,
        numbers: SharedString,
        text: SharedString,
    },
    /// A sentence of a1pa's in the list (a binary file, a missing line end, lines left out).
    Note(SharedString),
}

/// The rows of a read, and the widest of them (the list's width is measured on it).
#[derive(Debug, PartialEq)]
pub(super) struct Drawn {
    pub rows: Vec<Row>,
    pub widest: usize,
}

/// The rows of `diff`, ready to draw.
pub(super) fn drawn(diff: &Diff) -> Drawn {
    // The widest number on either side: every line's numbers take its width.
    let most = diff
        .rows
        .iter()
        .filter_map(|r| match r {
            DiffRow::Line(l) => Some(l.old.max(l.new).unwrap_or(0)),
            _ => None,
        })
        .max()
        .unwrap_or(0);
    let width = most.to_string().len();
    // Built once per read: a row per line of the diff, and a few more.
    let mut rows = Vec::with_capacity(diff.rows.len() + 2);
    // Gaps go between groups, never first.
    let gap = |rows: &mut Vec<Row>| {
        if !rows.is_empty() {
            rows.push(Row::Gap);
        }
    };
    for (at, r) in diff.rows.iter().enumerate() {
        match r {
            DiffRow::Part(staged) => {
                gap(&mut rows);
                rows.push(Row::Part(if *staged {
                    s::diff_part_staged()
                } else {
                    s::diff_part_loose()
                }));
            }
            DiffRow::File(path) => {
                gap(&mut rows);
                // Copied once per read: the row is drawn in many frames.
                rows.push(Row::File(path.clone().into()));
            }
            DiffRow::Hunk(header) => {
                // Right under a part's or a file's name, no room.
                if !matches!(rows.last(), Some(Row::Part(_) | Row::File(_))) {
                    gap(&mut rows);
                }
                // Copied once per read.
                rows.push(Row::Hunk(header.clone().into()));
            }
            DiffRow::Line(l) => {
                let mark = Mark::from(l.mark);
                rows.push(Row::Line {
                    at,
                    mark,
                    // Made once per read, drawn in every frame that shows the line.
                    numbers: format!("{:>width$} {:>width$}", Num(l.old), Num(l.new)).into(),
                    text: format!("{} {}", sign(mark), l.text).into(),
                });
            }
            DiffRow::NoNewline => rows.push(Row::Note(s::diff_no_newline().into())),
            DiffRow::Binary => rows.push(Row::Note(s::diff_binary().into())),
            DiffRow::Unread => rows.push(Row::Note(s::diff_unread().into())),
        }
    }
    let more = [
        match diff.more_lines {
            0 => None,
            1 => Some(s::preview_more_line().to_string()),
            n => Some(s::preview_more_lines().replace("{n}", &n.to_string())),
        },
        match diff.more_files {
            0 => None,
            1 => Some(s::diff_more_file().to_string()),
            n => Some(s::diff_more_files().replace("{n}", &n.to_string())),
        },
    ];
    for line in more.into_iter().flatten() {
        gap(&mut rows);
        rows.push(Row::Note(line.into()));
    }
    let widest = rows
        .iter()
        .enumerate()
        .max_by_key(|(_, r)| match r {
            Row::Line { numbers, text, .. } => cells(numbers) + cells(text),
            Row::File(t) | Row::Hunk(t) | Row::Note(t) => cells(t),
            Row::Part(t) => cells(t),
            Row::Gap => 0,
        })
        .map_or(0, |(k, _)| k);
    Drawn { rows, widest }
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

/// The cells a text takes in a monospace font, near enough: a wide character (CJK, an emoji,
/// three bytes or more) takes two.
fn cells(text: &str) -> usize {
    text.chars()
        .map(|c| 1 + usize::from(c.len_utf8() >= 3))
        .sum()
}

/// A row as drawn: on one line whatever its width (the list scrolls sideways), at the height of
/// every row. The font and size are set on each row: the list measures its widest row alone. A
/// line's gutter (`gutter`) lies over its left side, where every row has room.
pub(super) fn row(row: &Row, theme: &Theme, gutter: Option<gpui::AnyElement>) -> gpui::AnyElement {
    let line = div()
        .relative()
        .h(TextSize::Sm.line_height())
        .flex()
        .items_center()
        .gap(space::S4)
        .px(space::S6)
        .children(gutter)
        .whitespace_nowrap()
        // A share of the theme's font name.
        .font_family(theme.font_mono.clone())
        .text_scale(TextSize::Sm);
    // Shares of the texts made when the diff was read: no copy per frame.
    match row {
        Row::Gap => line,
        Row::Part(word) => line
            .font_family(theme.font_ui.clone())
            .text_color(theme.text)
            .child(*word),
        Row::File(path) => line.text_color(theme.text).child(path.clone()),
        Row::Hunk(header) => line.text_color(theme.text_faint).child(header.clone()),
        Row::Line {
            mark,
            numbers,
            text,
            ..
        } => line
            .child(
                div()
                    .flex_none()
                    .text_color(theme.text_faint)
                    .child(numbers.clone()),
            )
            .child(
                div()
                    .flex_none()
                    .text_color(match mark {
                        Mark::Added => theme.success,
                        Mark::Removed => theme.danger,
                        Mark::Kept => theme.text_muted,
                    })
                    .child(text.clone()),
            ),
        Row::Note(said) => line
            .font_family(theme.font_ui.clone())
            .text_color(theme.text_faint)
            .child(said.clone()),
    }
    .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;
    use alpaa_engine::git::{DiffLine, DiffMark};

    fn line(mark: DiffMark, old: Option<u32>, new: Option<u32>, text: &str) -> DiffRow {
        DiffRow::Line(DiffLine {
            mark,
            old,
            new,
            text: text.into(),
        })
    }

    /// Each line with its numbers at one width and its sign; room between hunks and parts (none
    /// first, none under a part's name); what was left out said at the end; the widest row known.
    #[test]
    fn a_diff_reads_as_rows() {
        let _lang = crate::strings::tests::in_lang(alpaa_engine::lang::Lang::En);
        let diff = Diff {
            rows: vec![
                DiffRow::Part(true),
                DiffRow::Hunk("@@ -9,2 +9,2 @@".into()),
                line(DiffMark::Kept, Some(9), Some(9), "a"),
                line(DiffMark::Removed, Some(10), None, "b"),
                line(DiffMark::Added, None, Some(10), "a much longer line"),
                DiffRow::Hunk("@@ -120 +120 @@".into()),
                line(DiffMark::Kept, Some(120), Some(120), "z"),
            ],
            more_lines: 3,
            more_files: 0,
        };
        let d = drawn(&diff);
        let texts: Vec<String> = d
            .rows
            .iter()
            .map(|r| match r {
                Row::Gap => "|".to_string(),
                Row::Part(p) => format!("[{p}]"),
                Row::File(t) | Row::Hunk(t) | Row::Note(t) => t.to_string(),
                Row::Line { numbers, text, .. } => format!("{numbers}  {text}"),
            })
            .collect();
        assert_eq!(
            texts,
            [
                "[Staged]",
                "@@ -9,2 +9,2 @@",
                "  9   9    a",
                " 10      \u{2212} b",
                "     10  + a much longer line",
                "|",
                "@@ -120 +120 @@",
                "120 120    z",
                "|",
                "3 more lines, not shown here",
            ]
        );
        assert_eq!(d.widest, 9);
    }
}
