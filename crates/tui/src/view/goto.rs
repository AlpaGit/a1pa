//! The dialogs of `app::goto`. The messages to go to: their filter, then a row per message, its
//! excerpt (or its files, its pictures) with the words found in bold and, against the row's end,
//! when it was sent; under them, when the search is catching up or that older ones may hold the
//! words, then the keys. The edit of one: its words in a field of several lines (the cursor's line
//! always shows), the files that go with it, what sending does, and the keys.

use alpaa_engine::goto::said;
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::text::{Line, Span};

use super::hints;
use super::overlay::{Shown, dialog, field, list, row, snippet};
use crate::app::{App, EditDialog, GotoDialog, Missed};
use crate::port::Port;
use crate::{texts, theme, wrap};

const WIDTH: u16 = 76;
/// The edit's width at most: a reading column.
const EDIT_WIDTH: u16 = 84;

pub fn goto_of<P: Port>(f: &mut Frame, area: Rect, app: &App<P>, d: &GotoDialog) -> Shown {
    let w = super::overlay::content_width(area, WIDTH);
    let now = app.now_ms;
    let edits = app.edits_in(&d.id);
    // Allocated: the dialog's lines, one per message found (a hundred at most), as every
    // dialog's.
    let mut lines: Vec<(Line<'static>, Option<usize>)> = Vec::new();
    let searched = d.searched();
    match &d.found {
        None => lines.push((Line::styled(said::goto_reading(), theme::faint()), None)),
        Some((found, _)) if found.items.is_empty() => {
            // Nothing found while the search catches up: honest, more may come.
            let said = match (found.partial, searched) {
                (true, _) => said::goto_partial(),
                (false, false) => said::goto_none(),
                (false, true) => said::goto_nothing(),
            };
            lines.push((Line::styled(said, theme::faint()), None));
        }
        Some((found, _)) => {
            for (k, m) in found.items.iter().enumerate() {
                // When it was sent, against the row's end.
                let when = said::when(now, m.date, texts::duration);
                let ww = wrap::width(&when);
                let mut line = snippet(&said::row(m), &m.found, w.saturating_sub(ww + 2));
                let used = line.width();
                // Allocated: the gap to the row's end, a few spaces once per row drawn.
                line.spans
                    .push(Span::raw(" ".repeat(w.saturating_sub(used + ww).max(1))));
                line.spans.push(Span::styled(when, theme::faint()));
                lines.push((row(line, k == d.sel, w), Some(k)));
            }
            let said = match (found.partial, found.older, searched) {
                (true, _, _) => Some(said::goto_partial()),
                (false, true, false) => Some(said::goto_older()),
                (false, true, true) => Some(said::goto_more()),
                (false, false, _) => None,
            };
            if let Some(said) = said {
                lines.push((Line::default(), None));
                lines.push((Line::styled(said, theme::faint()), None));
            }
            lines.push((Line::default(), None));
            let mut keys = vec![
                (texts::key_enter(), texts::goto_go_key()),
                ("Ctrl+C", texts::goto_copy_key()),
            ];
            if edits {
                keys.push(("Ctrl+E", texts::goto_edit_key()));
            }
            lines.push((Line::from(hints(&keys)), None));
        }
    }
    let room = dialog(f, area, WIDTH, lines.len() + 2, said::goto_action());
    field(f, room.area, &d.filter, said::goto_filter());
    (room.rect, list(f, &room, lines, d.sel))
}

pub fn edit_of(f: &mut Frame, area: Rect, d: &EditDialog) -> Shown {
    let width = usize::from(EDIT_WIDTH.min(area.width.saturating_sub(4))).max(1);
    // One cell stays free after the text for the cursor.
    d.width.set(width.saturating_sub(1).max(1));
    let rows = d.input.rows(d.width.get());
    // The field as tall as its lines, five at least; under it the files, two lines of words and
    // the keys.
    let files = usize::from(!d.names.is_empty()) * 2;
    let field_h = rows.len().clamp(5, 16);
    let room = dialog(
        f,
        area,
        EDIT_WIDTH,
        field_h + 4 + files,
        texts::edit_title(),
    );
    let area = room.area;
    if area.height < 4 {
        return (room.rect, Vec::new());
    }
    let keys_y = area.y + area.height - 1;
    let state_y = keys_y - 2;
    let files_y = state_y.saturating_sub(files as u16);
    let field_h = usize::from(files_y.saturating_sub(area.y + 1)).max(1);
    let (row, col) = d.input.cursor_at(&rows);
    // The cursor's line shows: the field scrolls with it.
    let first = row
        .saturating_sub(field_h - 1)
        .min(rows.len().saturating_sub(field_h));
    for (k, &(start, end)) in rows.iter().skip(first).take(field_h).enumerate() {
        // Allocated: the line's words, once per row drawn.
        let line = Line::styled(d.input.text[start..end].to_string(), theme::text());
        f.buffer_mut()
            .set_line(area.x, area.y + k as u16, &line, area.width);
    }
    f.set_cursor_position((area.x + col as u16, area.y + (row - first) as u16));
    if !d.names.is_empty() {
        // Allocated: the files' names on one line, once per drawing.
        let names = said::goto_files().replace("{names}", &d.names.join(", "));
        let line = Line::styled(
            wrap::truncate(&names, usize::from(area.width)),
            theme::faint(),
        );
        f.buffer_mut().set_line(area.x, files_y, &line, area.width);
    }
    let state = match (d.sending, d.missed) {
        (Some(_), _) => texts::edit_sending(),
        (None, Some(Missed::NoAnswer)) => texts::edit_missed(),
        (None, Some(Missed::Refused)) => texts::edit_refused(),
        (None, None) => texts::edit_hint(),
    };
    let lines = wrap::wrap_plain(state, theme::faint(), usize::from(area.width), &[], &[]);
    for (k, line) in lines.iter().take(2).enumerate() {
        f.buffer_mut()
            .set_line(area.x, state_y + k as u16, line, area.width);
    }
    let mut pairs = vec![
        (texts::key_enter(), texts::edit_send_key()),
        (texts::key_shift_enter(), texts::new_line()),
        (texts::key_esc(), texts::close()),
    ];
    let mut keys = hints(&pairs);
    // Narrow, the new line's key gives way: it is the composer's own.
    if super::spans_width(&keys) > usize::from(area.width) {
        pairs.remove(1);
        keys = hints(&pairs);
    }
    f.buffer_mut()
        .set_line(area.x, keys_y, &Line::from(keys), area.width);
    (room.rect, Vec::new())
}
