//! The dialog of what is left to do (`app::unfinished`): each TEMP marker of the conversation
//! shown's folders on its own row, its place (the folder's name first when there are several),
//! then what is left and what it waits for, cut to the dialog's width; the keys at its foot.

use alpaa_engine::unfinished::said;
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::text::{Line, Span};

use super::highlighted;
use super::overlay::{Shown, dialog};
use crate::app::UnfinishedList;
use crate::{theme, wrap};

/// Wide enough for a marker and what it waits for on a wide terminal; a narrow one cuts them.
const WIDTH: u16 = 112;

pub fn dialog_of(f: &mut Frame, area: Rect, d: &UnfinishedList) -> Shown {
    let count = d.rows.len() + d.more;
    // Allocated: the title's words, once per drawing.
    let title = said::fill(said::title_count(), count, "");
    // One row per marker, then the keys (and what past a1pa's bound is counted).
    let room = dialog(f, area, WIDTH, d.rows.len() + 2, &title);
    let w = room.area.width as usize;
    let fit = (room.area.height as usize).saturating_sub(2).max(1);
    let first = d.sel.saturating_sub(fit - 1);
    // Allocated for this drawing, as every dialog's lines are.
    let mut lines: Vec<Line<'static>> = d
        .rows
        .iter()
        .enumerate()
        .skip(first)
        .take(fit)
        .map(|(k, (folder, mark))| {
            // Allocated: the row's words, once per row drawn; its folder named only when the
            // conversation has several.
            let place = match d.named {
                true => {
                    let name = folder.file_name().unwrap_or_default().to_string_lossy();
                    format!("{name}/{}  ", mark.place())
                }
                false => format!("{}  ", mark.place()),
            };
            let words = match &mark.waits {
                Some(w) => format!("{} ({})", mark.text, said::fill(said::waits(), 0, w)),
                None => mark.text.clone(),
            };
            // The place keeps its end (a file is told apart by its name), the words what fits.
            let place = wrap::truncate_start(&place, w / 2);
            let rest = w.saturating_sub(place.chars().count());
            let line = Line::from(vec![
                Span::styled(place, theme::faint()),
                Span::styled(wrap::truncate(&words, rest), theme::text()),
            ]);
            if k == d.sel {
                highlighted(line, w)
            } else {
                line
            }
        })
        .collect();
    let rows_drawn = lines.len();
    lines.push(Line::raw(""));
    let mut foot = said::keys().to_string();
    if d.more > 0 {
        foot.push_str("  ");
        foot.push_str(&said::fill(said::more(), d.more, ""));
    }
    lines.push(Line::styled(wrap::truncate(&foot, w), theme::faint()));
    super::draw_lines(f.buffer_mut(), room.area, &lines);
    // Owned: the rows a click picks, as every dialog's.
    let rows = (0..rows_drawn)
        .map(|k| (room.area.y + k as u16, first + k))
        .collect();
    (room.rect, rows)
}
