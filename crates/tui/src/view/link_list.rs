//! The links dialog: each link the thread shows, on its own row, cut to the dialog's width
//! (its start kept: an address reads from its start); Enter opens the one highlighted.

use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::text::Line;

use super::highlighted;
use super::overlay::{Shown, dialog};
use crate::app::LinkList;
use crate::{texts, theme, wrap};

const WIDTH: u16 = 76;

pub fn dialog_of(f: &mut Frame, area: Rect, d: &LinkList) -> Shown {
    let room = dialog(f, area, WIDTH, d.urls.len(), texts::links_title());
    let w = room.area.width as usize;
    // The rows that fit, the one highlighted among them: the list scrolls with it.
    let fit = (room.area.height as usize).max(1);
    let first = d.sel.saturating_sub(fit - 1);
    // Allocated for this drawing, as every dialog's lines are.
    let lines: Vec<Line<'static>> = d
        .urls
        .iter()
        .enumerate()
        .skip(first)
        .take(fit)
        .map(|(k, url)| {
            let line = Line::styled(wrap::truncate(url, w), theme::text());
            if k == d.sel {
                highlighted(line, w)
            } else {
                line
            }
        })
        .collect();
    super::draw_lines(f.buffer_mut(), room.area, &lines);
    // Owned: the rows a click picks, as every dialog's.
    let rows = (0..lines.len())
        .map(|k| (room.area.y + k as u16, first + k))
        .collect();
    (room.rect, rows)
}
