//! The settings' dialog: the list of the sections, one per row; or a section's settings, one per
//! row, its title on the left and its value on the right, quiet. The keys under the rows.

use std::borrow::Cow;

use alpaa_engine::setting_list::{section_name, words};
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::text::{Line, Span};

use super::overlay::{Shown, dialog};
use super::{highlighted, hints};
use crate::app::{App, SettingsDialog};
use crate::port::Port;
use crate::{texts, theme, wrap};

const WIDTH: u16 = 76;

pub fn settings<P: Port>(f: &mut Frame, area: Rect, app: &App<P>, d: &SettingsDialog) -> Shown {
    // Each row's title and value (none on the list of the sections), and the keys under them.
    // Allocated for this drawing, as every dialog's lines are.
    let (title, rows, keys): (&str, Vec<(&str, Cow<'static, str>)>, _) = match d.section {
        None => (
            words::settings(),
            app.settings_sections()
                .into_iter()
                .map(|s| (section_name(s), Cow::Borrowed("")))
                .collect(),
            hints(&[
                (texts::key_enter(), texts::settings_open()),
                (texts::key_esc(), texts::settings_close()),
            ]),
        ),
        Some(s) => {
            let lines = app.settings_lines(s);
            // Enter where the line changes; a value alone, nothing.
            let act = lines
                .get(d.sel.min(lines.len().saturating_sub(1)))
                .and_then(|l| l.act);
            let mut keys = match act {
                Some(_) => hints(&[(texts::key_enter(), texts::settings_change())]),
                None => Vec::new(),
            };
            if !keys.is_empty() {
                keys.push(Span::raw("   "));
            }
            keys.extend(hints(&[(texts::key_esc(), texts::settings_to_sections())]));
            (
                section_name(s),
                lines.into_iter().map(|l| (l.title, l.value)).collect(),
                keys,
            )
        }
    };
    let room = dialog(f, area, WIDTH, rows.len() + 2, title);
    let w = room.area.width as usize;
    let sel = d.sel.min(rows.len().saturating_sub(1));
    // Where the rows do not all fit, a window around the highlighted one; the keys stay under.
    let fits = (room.area.height as usize).saturating_sub(2).max(1);
    let top = sel.saturating_sub(fits - 1);
    // Allocated: the dialog's lines, once per drawing.
    let mut lines: Vec<Line<'static>> = rows
        .iter()
        .enumerate()
        .skip(top)
        .take(fits)
        .map(|(k, (title, value))| {
            let row = setting_row(title, value, w);
            if k == sel { highlighted(row, w) } else { row }
        })
        .collect();
    lines.push(Line::raw(""));
    lines.push(Line::from(keys));
    super::draw_lines(f.buffer_mut(), room.area, &lines);
    let shown = (top..rows.len().min(top + fits))
        .map(|k| (room.area.y + (k - top) as u16, k))
        .collect();
    (room.rect, shown)
}

/// A setting's row on `w` cells: its title, its value quiet at the row's end (cut first; the
/// title takes the rest).
pub(super) fn setting_row(title: &str, value: &str, w: usize) -> Line<'static> {
    let value = wrap::truncate(value, w / 2);
    let room_for_title = w.saturating_sub(wrap::width(&value) + 2);
    let title = wrap::truncate(title, room_for_title);
    let pad = w.saturating_sub(wrap::width(&title) + wrap::width(&value));
    Line::from(vec![
        Span::styled(title, theme::text()),
        Span::raw(" ".repeat(pad)),
        Span::styled(value, theme::faint()),
    ])
}
