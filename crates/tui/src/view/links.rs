//! Links that open on a click, where the terminal can (OSC 8, `look::links`): each piece of a
//! link a line holds is drawn by its first cell, between the link's opening and closing
//! sequences, at the piece's width (the sequences take no column; the diff then skips the
//! piece's other cells), so a piece drawn again alone still opens it, and each piece carries
//! the address once. A link cut over several lines is one link: its pieces share one id, and a
//! terminal shows them together under the pointer. Elsewhere the text stays as it is, its
//! address in brackets after it when the two differ (`markdown`).

use std::num::NonZeroU16;
use std::sync::Arc;

use ratatui::buffer::{Buffer, CellDiffOption, CellWidth};
use ratatui::layout::{Position, Rect};

use crate::markdown::Links;

/// The keys of what has no message of its own (`paint`), out of any message's reach: the reply
/// being written, and the side question's dialog.
pub(super) const LIVE_KEY: u64 = u64::MAX;
pub(super) const SIDE_KEY: u64 = u64::MAX - 1;

/// Answers where the pieces of `links` that landed on line `line` are on screen row `y` (from
/// column `x0`, up to column `right`), with their target, for a click; with `draw`, makes them
/// open it in the terminal too. `key` tells this text's links from others' on screen (an item's
/// first message).
pub(super) fn paint<'l>(
    buf: &mut Buffer,
    (x0, y, right): (u16, u16, u16),
    links: &'l Links,
    (line, key): (usize, u64),
    draw: bool,
) -> Vec<(Rect, &'l Arc<str>)> {
    // Owned: where the pieces are, a few a line.
    let mut spots = Vec::new();
    for place in links.places.iter().filter(|p| p.line == line) {
        let Some(url) = links.urls.get(usize::from(place.tag)) else {
            continue;
        };
        let start = x0.saturating_add(place.x);
        let end = start.saturating_add(place.w).min(right);
        // The piece's cells as the buffer laid them out; a wide character that would cross the
        // piece's end (what is drawn over it, the screen's edge) stays out of it.
        let mut x = start;
        while let Some(cell) = buf.cell(Position::new(x, y)).filter(|_| x < end) {
            let w = cell.symbol().cell_width().max(1);
            if x.saturating_add(w) > end {
                break;
            }
            x += w;
        }
        let Some(width) = NonZeroU16::new(x - start) else {
            continue;
        };
        spots.push((Rect::new(start, y, width.get(), 1), url));
        if draw {
            open(buf, (start, x, y), (key, place.tag), url);
        }
    }
    spots
}

/// Makes the cells from `start` to `end` on row `y` open `url`, run by run of one style: each
/// run is drawn by its first cell between the link's sequences (the terminal prints the run in
/// that cell's style), at the run's width.
fn open(buf: &mut Buffer, (start, end, y): (u16, u16, u16), (key, tag): (u64, u16), url: &str) {
    let mut x = start;
    while let Some(style) = buf.cell((x, y)).filter(|_| x < end).map(|c| c.style()) {
        // Allocated: the run's text between its sequences, made each frame the link shows (the
        // diff sends it only when it changed).
        let mut text = format!("\x1b]8;id={key}.{tag};{url}\x1b\\");
        let mut to = x;
        while let Some(cell) = buf.cell((to, y)).filter(|c| to < end && c.style() == style) {
            text.push_str(cell.symbol());
            to += cell.symbol().cell_width().max(1);
        }
        text.push_str("\x1b]8;;\x1b\\");
        let (Some(forced), Some(first)) = (NonZeroU16::new(to - x), buf.cell_mut((x, y))) else {
            return;
        };
        first
            .set_symbol(&text)
            .set_diff_option(CellDiffOption::ForcedWidth(forced));
        x = to;
    }
}

#[cfg(test)]
mod tests {
    use ratatui::buffer::Buffer;
    use ratatui::layout::Rect;

    use super::*;
    use crate::markdown;

    /// A link written in Markdown, cut over two lines, opens from each piece, under one id; the
    /// text around it is left as it is.
    #[test]
    fn a_link_cut_over_lines_opens_from_each_piece() {
        let md = "Read [the notes](https://example.com/a) now";
        let (lines, links) = markdown::render_linked(md, 12);
        let mut buf = Buffer::empty(Rect::new(0, 0, 12, lines.len() as u16));
        let mut spots = Vec::new();
        for (k, line) in lines.iter().enumerate() {
            buf.set_line(0, k as u16, line, 12);
            spots.extend(paint(&mut buf, (0, k as u16, 12), &links, (k, 7), true));
        }
        let open = "\x1b]8;id=7.0;https://example.com/a\x1b\\";
        let close = "\x1b]8;;\x1b\\";
        // "Read the" on the first line: "the" opens the link, "Read " does not.
        assert_eq!(buf[(0, 0)].symbol(), "R");
        assert_eq!(buf[(5, 0)].symbol(), format!("{open}the{close}"));
        assert_eq!(
            buf[(5, 0)].diff_option,
            CellDiffOption::ForcedWidth(NonZeroU16::new(3).unwrap())
        );
        // "notes" goes on below, the same link; a click there finds it.
        assert_eq!(buf[(0, 1)].symbol(), format!("{open}notes{close}"));
        assert!(
            spots
                .iter()
                .any(|(r, u)| *r == Rect::new(0, 1, 5, 1) && &***u == "https://example.com/a")
        );
    }

    /// What the terminal gets: each piece once, its address once, its cells never sent again
    /// one by one.
    #[test]
    fn the_terminal_gets_each_piece_once() {
        use ratatui::backend::{Backend, CrosstermBackend};
        let (lines, links) = markdown::render_linked("[ab](https://x.y) c", 30);
        let area = Rect::new(0, 0, 30, 1);
        let mut buf = Buffer::empty(area);
        buf.set_line(0, 0, &lines[0], 30);
        paint(&mut buf, (0, 0, 30), &links, (0, 1), true);
        let mut bytes: Vec<u8> = Vec::new();
        CrosstermBackend::new(&mut bytes)
            .draw(Buffer::empty(area).diff(&buf).into_iter())
            .unwrap();
        let out = String::from_utf8(bytes).unwrap();
        let open = "\x1b]8;id=1.0;https://x.y\x1b\\";
        assert!(out.contains(&format!("{open}ab\x1b]8;;\x1b\\")), "{out:?}");
        // The label's piece and the address's piece open it; the address shows once as text.
        assert_eq!(out.matches("https://x.y").count(), 3, "{out:?}");
    }
}
