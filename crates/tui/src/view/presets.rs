//! The presets' dialog: each preset, one row (its name, then what it runs in the engine's words,
//! a removed connector said so), the highlighted one's note under the rows and its keys under
//! that; with none, how to make one. While one is changed, its two lines (the name, the note)
//! with their labels, the keys that move and keep under them.

use alpaa_engine::presets::{self as said, Preset};
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::text::{Line, Span};

use super::overlay::{Shown, content_width, dialog, field};
use super::{highlighted, hint};
use crate::app::{App, PresetEdit, PresetsDialog};
use crate::port::Port;
use crate::{texts, theme, wrap};

const WIDTH: u16 = 76;
/// How many lines a note shows at most (the window's note field holds three).
const NOTE_LINES: usize = 3;

pub fn presets<P: Port>(f: &mut Frame, area: Rect, app: &App<P>, d: &PresetsDialog) -> Shown {
    if let Some(e) = &d.edit {
        return editing(f, area, e);
    }
    let rows = &app.order.presets;
    let cw = content_width(area, WIDTH);
    // The keys under the rows; with none, the one that saves. Allocated for this drawing, as
    // every dialog's lines are.
    let mut keys: Vec<Span<'static>> = Vec::new();
    if rows.is_empty() {
        let body = wrap::wrap(
            &[Span::styled(said::presets_empty(), theme::faint())],
            cw,
            &[],
            &[],
        );
        let room = dialog(f, area, WIDTH, body.len() + 2, said::presets_title());
        let mut lines = body;
        lines.push(Line::raw(""));
        lines.push(Line::from(hint("N", said::preset_new_alone())));
        super::draw_lines(f.buffer_mut(), room.area, &lines);
        return (room.rect, Vec::new());
    }
    let sel = d.sel.min(rows.len() - 1);
    let usable = |p: &Preset| app.connectors.iter().any(|v| v.config.id == p.connector);
    if usable(&rows[sel]) {
        keys.extend(hint(texts::key_enter(), said::preset_apply()));
        keys.push(Span::raw("   "));
    }
    keys.extend(hint("E", said::preset_change()));
    keys.push(Span::raw("   "));
    keys.extend(hint(texts::key_delete(), said::preset_drop()));
    keys.push(Span::raw("   "));
    keys.extend(hint("N", said::preset_new()));
    // The highlighted one's note under the rows, in a room as tall as the longest note needs
    // (three lines at most, the last cut): the keys stay where they are from row to row.
    let wrapped = |p: &Preset| wrap::wrap_plain(p.when.trim(), theme::faint(), cw, &[], &[]);
    let note_room = rows
        .iter()
        .filter(|p| !p.when.trim().is_empty())
        .map(|p| wrapped(p).len().min(NOTE_LINES))
        .max()
        .unwrap_or(0);
    // Allocated: the note's lines, a few, once per drawing.
    let mut note_lines = wrapped(&rows[sel]);
    if note_lines.len() > NOTE_LINES {
        note_lines.truncate(NOTE_LINES);
        if let Some(last) = note_lines.last_mut() {
            last.spans.push(Span::styled("…", theme::faint()));
        }
    }
    note_lines.resize(note_room, Line::raw(""));
    let extra = 2 + if note_room == 0 { 0 } else { note_room + 1 };
    let room = dialog(f, area, WIDTH, rows.len() + extra, said::presets_title());
    let w = room.area.width as usize;
    let name_w = (cw / 3).max(12);
    // Where the rows do not all fit, a window around the highlighted one; the keys stay under.
    let fits = (room.area.height as usize).saturating_sub(extra).max(1);
    let top = sel.saturating_sub(fits - 1);
    // Allocated: the dialog's lines, once per drawing.
    let mut lines: Vec<Line<'static>> = rows
        .iter()
        .enumerate()
        .skip(top)
        .take(fits)
        .map(|(k, p)| {
            // The user's own words, as typed.
            let name = wrap::truncate(&p.name, name_w);
            let pad = name_w.saturating_sub(wrap::width(&name)) + 2;
            let what = said::summary(p, &app.connectors, crate::app::mode_label);
            let what = wrap::truncate(&what, w.saturating_sub(name_w + 2));
            let row = Line::from(vec![
                Span::styled(name, theme::text()),
                Span::raw(" ".repeat(pad)),
                Span::styled(what, theme::faint()),
            ]);
            if k == sel { highlighted(row, w) } else { row }
        })
        .collect();
    if note_room > 0 {
        lines.push(Line::raw(""));
        lines.extend(note_lines);
    }
    lines.push(Line::raw(""));
    lines.push(Line::from(keys));
    super::draw_lines(f.buffer_mut(), room.area, &lines);
    let shown = (top..rows.len().min(top + fits))
        .map(|k| (room.area.y + (k - top) as u16, k))
        .collect();
    (room.rect, shown)
}

/// A preset changed: its name and its note, each under its label, the keys under them; the line
/// with the keys drawn last (it holds the cursor). On a screen too short for it all, that line
/// alone.
fn editing(f: &mut Frame, area: Rect, e: &PresetEdit) -> Shown {
    let room = dialog(f, area, WIDTH, 6, said::presets_title());
    let a = room.area;
    let (at, other) = match e.at_when {
        true => (
            (&e.when, said::preset_when_hint(), 3),
            (&e.name, said::preset_name_hint(), 1),
        ),
        false => (
            (&e.name, said::preset_name_hint(), 1),
            (&e.when, said::preset_when_hint(), 3),
        ),
    };
    if a.height < 6 {
        field(f, Rect::new(a.x, a.y, a.width, 1), at.0, at.1);
        return (room.rect, Vec::new());
    }
    for (y, label) in [
        (0, said::preset_name_label()),
        (2, said::preset_when_label()),
    ] {
        let text = Line::from(Span::styled(
            wrap::truncate(label, a.width as usize),
            theme::faint(),
        ));
        f.buffer_mut().set_line(a.x, a.y + y, &text, a.width);
    }
    let keys = Line::from(super::hints(&[
        ("Tab", texts::hint_next_field()),
        (texts::key_enter(), texts::hint_confirm()),
        (texts::key_esc(), said::preset_back()),
    ]));
    f.buffer_mut().set_line(a.x, a.y + 5, &keys, a.width);
    // The other line as plain text from its start, after the mark's room: only the line with
    // the keys carries the mark and the cursor.
    let other_text = match other.0.text.is_empty() {
        true => Span::styled(other.1, theme::faint()),
        false => Span::styled(other.0.text.replace('\n', " "), theme::text()),
    };
    let width = (a.width as usize).saturating_sub(2);
    let other_line = Line::from(vec![
        Span::raw("  "),
        Span::styled(wrap::truncate(&other_text.content, width), other_text.style),
    ]);
    f.buffer_mut()
        .set_line(a.x, a.y + other.2, &other_line, a.width);
    field(f, Rect::new(a.x, a.y + at.2, a.width, 1), at.0, at.1);
    (room.rect, Vec::new())
}
