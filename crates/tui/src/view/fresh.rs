//! A fresh start's dialog: the brief in a field of several lines (the cursor's line always
//! shows), a quiet line for the brief being written or why none came, else what the field is
//! for, and the keys. As tall as the screen lets it be, so what is written never moves the keys.
//! Its words are the engine's (`fresh::said`), the same in every interface; the keys' verbs are
//! the terminal's.

use alpaa_engine::fresh::said as w;
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::text::{Line, Span};

use super::overlay::{Shown, dialog};
use super::{hints, spans_width};
use crate::app::{App, FreshDialog};
use crate::port::Port;
use crate::{texts, theme, wrap};

/// The dialog's width at most: a reading column.
const WIDTH: u16 = 84;

pub fn dialog_of<P: Port>(f: &mut Frame, area: Rect, app: &App<P>, d: &FreshDialog) -> Shown {
    let brief = app.fresh_brief();
    // The conversation it starts from, named in the title.
    let named = app
        .meta(&d.id)
        .map(|m| m.title.trim())
        .filter(|t| !t.is_empty())
        .map_or(std::borrow::Cow::Borrowed(w::fresh_untitled()), |t| {
            std::borrow::Cow::Owned(alpaa_engine::words::plain(t))
        });
    // Allocated: the title's words, once per drawing.
    let title = w::fresh_title().replace("{title}", &named);
    let room = dialog(f, area, WIDTH, usize::from(area.height), &title);
    let area = room.area;
    if area.height < 5 {
        return (room.rect, Vec::new());
    }
    // The bottom rows: two for the state, one for the keys; a line of air above them.
    let keys_y = area.y + area.height - 1;
    let state_y = keys_y - 2;
    let field_h = usize::from(state_y.saturating_sub(area.y + 1)).max(1);
    // One cell stays free after the text for the cursor.
    let width = usize::from(area.width).saturating_sub(1).max(1);
    d.width.set(width);
    let rows = d.input.rows(width);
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
    // Under the field, on two lines at most: what is happening (the new conversation asked for,
    // the brief prepared, why none came), else what the user can do with it.
    let state = match (d.starting, d.missed) {
        (Some(_), _) => std::borrow::Cow::Borrowed(texts::fresh_starting()),
        (None, true) => std::borrow::Cow::Borrowed(texts::fresh_not_made()),
        (None, false) => brief
            .and_then(|b| b.said())
            .unwrap_or(std::borrow::Cow::Borrowed(w::fresh_hint())),
    };
    let lines = wrap::wrap_plain(&state, theme::faint(), usize::from(area.width), &[], &[]);
    for (k, line) in lines.iter().take(2).enumerate() {
        f.buffer_mut()
            .set_line(area.x, state_y + k as u16, line, area.width);
    }
    // The keys that do something now, one line.
    let mut pairs = Vec::new();
    if !d.input.is_empty() {
        pairs.push((texts::key_enter(), texts::fresh_start_key()));
    }
    pairs.push((texts::key_shift_enter(), texts::new_line()));
    if brief.is_none_or(|b| b.again(d.holds_typed())) {
        pairs.push(("Ctrl+R", texts::fresh_again_key()));
    }
    // A first Escape stops a brief being written, a second closes.
    let writing = brief.is_some_and(alpaa_engine::fresh::Brief::writing) && d.starting.is_none();
    pairs.push((
        "Esc",
        match writing {
            true => texts::stop(),
            false => texts::close(),
        },
    ));
    let mut keys: Vec<Span> = hints(&pairs);
    // Narrow, the new line's key gives way: it is the composer's own.
    if spans_width(&keys) > usize::from(area.width) {
        pairs.retain(|(k, _)| *k != texts::key_shift_enter());
        keys = hints(&pairs);
    }
    f.buffer_mut()
        .set_line(area.x, keys_y, &Line::from(keys), area.width);
    (room.rect, Vec::new())
}
