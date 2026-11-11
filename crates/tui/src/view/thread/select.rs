//! A selection in the thread: where its ends are in the lines drawn now, the cells it covers on
//! a line, and its text as the screen shows it (the rendered Markdown, never its marks), each
//! line's decoration left out (the margin, a card's bar, a code block's gutter and language, a
//! wrapped line's indent, a quote's bars, a rule, a quiet line's mark), the lines cut for the
//! width joined again, a table's cells apart by a tab.

use ratatui::text::Line;

use super::super::INSET;
use super::Piece;
use crate::app::{Selection, Spot};
use crate::markdown::{Links, SEP};
use crate::wrap;

/// A selection's two ends as the thread's lines and cells, the first one first.
pub(super) type Ends = ((usize, u16), (usize, u16));

/// Where `spot` is among the lines drawn now: its piece's line, else the line it was at.
fn resolve(spot: &Spot, pieces: &[Piece<'_>], starts: &[usize]) -> (usize, u16) {
    let line = spot
        .piece
        .and_then(|key| pieces.iter().position(|(k, ..)| *k == Some(key)))
        .map_or(spot.at, |k| {
            starts[k] + spot.line.min(pieces[k].1.len().saturating_sub(1))
        });
    (line, spot.col)
}

/// The selection's ends among the lines drawn now.
pub(super) fn ends(sel: &Selection, pieces: &[Piece<'_>], starts: &[usize]) -> Ends {
    let (a, b) = (
        resolve(&sel.from, pieces, starts),
        resolve(&sel.to, pieces, starts),
    );
    if a <= b { (a, b) } else { (b, a) }
}

/// Where line `j` of a piece starts for a copy: its decoration left out (`Links::leads`, else the
/// margin); None: a line of decoration only.
pub(super) fn lead(links: &Links, j: usize) -> Option<u16> {
    match links.leads.iter().find(|(l, _)| *l == j).map(|(_, c)| *c) {
        Some(u16::MAX) => None,
        Some(cells) => Some(cells),
        None => Some(INSET as u16),
    }
}

/// The cells of thread line `at` the selection covers, from the thread's left; None: none.
pub(super) fn cells(((l0, c0), (l1, c1)): Ends, at: usize, width: u16) -> Option<(u16, u16)> {
    if at < l0 || at > l1 {
        return None;
    }
    let start = if at == l0 { c0 } else { 0 };
    let end = if at == l1 {
        c1.saturating_add(1)
    } else {
        width
    };
    let end = end.min(width);
    (start < end).then_some((start, end))
}

/// The selection's text, over all the lines it covers (shown or scrolled away), as `pieces`
/// draws them from `starts`.
pub(super) fn text(ends: Ends, pieces: &[Piece<'_>], starts: &[usize], width: u16) -> String {
    let ((from, _), (to, _)) = ends;
    // Allocated: the text copied, built once per copy.
    let mut out = String::new();
    // How the line before ends: cut for the width (after a space dropped, or inside a word),
    // else at its end.
    let mut before: Option<bool> = None;
    let mut first = true;
    for at in from..=to {
        let k = starts.partition_point(|s| *s <= at).saturating_sub(1);
        let piece = pieces.get(k).and_then(|(_, lines, links)| {
            Some((lines.get(at - starts[k])?, links, at - starts[k]))
        });
        let (piece_text, cut) = match piece {
            Some((line, links, j)) => {
                let Some(lead) = lead(links, j) else {
                    continue;
                };
                let Some((c0, c1)) = cells(ends, at, width) else {
                    continue;
                };
                let cut = links.cuts.iter().find(|c| c.line == j).map(|c| c.space);
                let mut text = match links.tabs.iter().find(|(l, _)| *l == j) {
                    Some((_, seps)) => cells_apart(line, (c0.max(lead), c1), seps),
                    None => slice(line, c0.max(lead), c1),
                };
                // Its padding goes; a space at a cut comes back as the cut says (`Cut::space`).
                let end = text.trim_end().len();
                text.truncate(end);
                (text, cut)
            }
            // The air between two pieces.
            None => (String::new(), None),
        };
        if !first {
            match before {
                Some(true) => out.push(' '),
                Some(false) => {}
                None => out.push('\n'),
            }
        }
        first = false;
        out.push_str(&piece_text);
        before = cut;
    }
    // The air around a selection that starts or ends between two pieces is no part of it.
    let end = out.trim_end_matches('\n').len();
    out.truncate(end);
    let start = out.len() - out.trim_start_matches('\n').len();
    out.drain(..start);
    out
}

/// A table's row from cell `from` to cell `to`, its cells apart by a tab instead of their
/// separators (which start at `seps`), each without the padding that lines up its column.
fn cells_apart(line: &Line<'_>, (from, to): (u16, u16), seps: &[u16]) -> String {
    // Allocated: the row's text, its cells one by one.
    let mut out = String::new();
    let mut start = from;
    for &sep in seps.iter().filter(|s| **s < to) {
        // Started on the separator itself: nothing before it to set apart.
        if sep > start {
            out.push_str(slice(line, start, sep).trim_end());
            out.push('\t');
        }
        start = start.max(sep.saturating_add(SEP));
    }
    if start < to {
        out.push_str(&slice(line, start, to));
    }
    out
}

/// The text of `line` from cell `from` to cell `to`, its characters whole (a wide one is taken
/// when it starts inside).
fn slice(line: &Line<'_>, from: u16, to: u16) -> String {
    use unicode_segmentation::UnicodeSegmentation;
    // Allocated: the piece of the line taken, a line at most.
    let mut out = String::new();
    let mut x = 0u16;
    for span in &line.spans {
        for g in span.content.graphemes(true) {
            if x >= to {
                return out;
            }
            if x >= from {
                out.push_str(g);
            }
            x = x.saturating_add(u16::try_from(wrap::width(g)).unwrap_or(u16::MAX));
        }
    }
    out
}
