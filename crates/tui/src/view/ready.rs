//! The ready-made agents' dialog (`app::ready`): what they are in a sentence, then the four, one
//! row each (its name, what it takes now, quiet), the highlighted one's note under them in a room
//! as tall as the longest note needs, the keys under that; one opened, its lines (their title,
//! their value quiet at the row's end); a line opened, its choices (a mark on the one in force,
//! what each says beside it; the models under their connector, found by the words typed in the
//! field above them), or the note's field.

use alpaa_engine::ready::{Agent, said};
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::text::{Line, Span};

use super::overlay::{Shown, content_width, dialog, field as line_field, list, row, split};
use super::settings::setting_row;
use super::{highlighted, hints};
use crate::app::{App, ReadyChoice, ReadyDialog, ReadyField, ReadyOpen};
use crate::composer::Composer;
use crate::port::Port;
use crate::{texts, theme, wrap};

const WIDTH: u16 = 76;
/// How many lines a note shows at most under the rows (the window's note field holds three).
const NOTE_LINES: usize = 3;

pub fn ready<P: Port>(f: &mut Frame, area: Rect, app: &App<P>, d: &ReadyDialog) -> Shown {
    let Some(agent) = d.agent else {
        return listed(f, area, app, d.sel);
    };
    match &d.open {
        None => lines(f, area, app, agent, d.sel),
        Some(ReadyOpen::Choices { field, sel, filter }) => {
            choices(f, area, app, agent, *field, *sel, filter)
        }
        Some(ReadyOpen::Note(note)) => writing(f, area, agent, note),
    }
}

/// The four, one row each, the highlighted one's note under them.
fn listed<P: Port>(f: &mut Frame, area: Rect, app: &App<P>, sel: usize) -> Shown {
    let cw = content_width(area, WIDTH);
    let sel = sel.min(Agent::ALL.len() - 1);
    // Allocated for this drawing, as every dialog's lines are.
    let about = wrap::wrap_plain(said::ready_about(), theme::faint(), cw, &[], &[]);
    let note = |a: Agent| wrap::wrap_plain(&app.ready_note_words(a), theme::faint(), cw, &[], &[]);
    // As tall as the longest note needs (three lines at most, the last cut): the keys stay where
    // they are from row to row.
    let note_room = Agent::ALL
        .into_iter()
        .map(|a| note(a).len().min(NOTE_LINES))
        .max()
        .unwrap_or(0);
    let mut note_lines = note(Agent::ALL[sel]);
    if note_lines.len() > NOTE_LINES {
        note_lines.truncate(NOTE_LINES);
        if let Some(last) = note_lines.last_mut() {
            last.spans.push(Span::styled("…", theme::faint()));
        }
    }
    note_lines.resize(note_room, Line::raw(""));
    let top = about.len() + 1;
    let room = dialog(
        f,
        area,
        WIDTH,
        top + Agent::ALL.len() + 1 + note_room + 2,
        said::ready_title(),
    );
    let w = room.area.width as usize;
    let name_w = Agent::ALL
        .into_iter()
        .map(|a| wrap::width(said::name(a)))
        .max()
        .unwrap_or(0)
        + 3;
    let mut lines = about;
    lines.push(Line::raw(""));
    for (k, a) in Agent::ALL.into_iter().enumerate() {
        let name = said::name(a);
        let now = wrap::truncate(&app.ready_now(a), w.saturating_sub(name_w));
        let row = Line::from(vec![
            Span::styled(name, theme::text()),
            Span::raw(" ".repeat(name_w.saturating_sub(wrap::width(name)))),
            Span::styled(now, theme::faint()),
        ]);
        lines.push(if k == sel { highlighted(row, w) } else { row });
    }
    lines.push(Line::raw(""));
    lines.extend(note_lines);
    lines.push(Line::raw(""));
    lines.push(Line::from(hints(&[
        (texts::key_enter(), texts::settings_open()),
        (texts::key_esc(), texts::settings_close()),
    ])));
    super::draw_lines(f.buffer_mut(), room.area, &lines);
    let shown = (0..Agent::ALL.len())
        .filter(|k| top + k < room.area.height as usize)
        .map(|k| (room.area.y + (top + k) as u16, k))
        .collect();
    (room.rect, shown)
}

/// An agent opened: its lines, each with its value.
fn lines<P: Port>(f: &mut Frame, area: Rect, app: &App<P>, agent: Agent, sel: usize) -> Shown {
    // Its lines are allocated for this drawing, as every dialog's are.
    let fields = app.ready_fields(agent);
    let sel = sel.min(fields.len() - 1);
    let room = dialog(f, area, WIDTH, fields.len() + 2, said::name(agent));
    let w = room.area.width as usize;
    // Where the rows do not all fit, a window around the highlighted one; the keys stay under.
    let fits = (room.area.height as usize).saturating_sub(2).max(1);
    let top = sel.saturating_sub(fits - 1);
    // Back to default stays in its place, quiet and inert while nothing changed.
    let back = app.ready_back_offered(agent);
    let inert = |field: ReadyField| field == ReadyField::Back && !back;
    // Allocated: the dialog's lines, once per drawing.
    let mut lines: Vec<Line<'static>> = fields
        .iter()
        .enumerate()
        .skip(top)
        .take(fits)
        .map(|(k, field)| {
            let mut row = setting_row(field.title(), &app.ready_value(agent, *field), w);
            if inert(*field) {
                // On each part: a part's own style would win over the line's.
                for span in &mut row.spans {
                    span.style = span.style.patch(theme::faint());
                }
            }
            if k == sel { highlighted(row, w) } else { row }
        })
        .collect();
    lines.push(Line::raw(""));
    // Allocated: the keys under the rows, two at most, once per drawing.
    let mut keys = vec![(texts::key_esc(), said::ready_title())];
    if !inert(fields[sel]) {
        keys.insert(0, (texts::key_enter(), texts::settings_change()));
    }
    lines.push(Line::from(hints(&keys)));
    super::draw_lines(f.buffer_mut(), room.area, &lines);
    let shown = (top..fields.len().min(top + fits))
        .map(|k| (room.area.y + (k - top) as u16, k))
        .collect();
    (room.rect, shown)
}

/// A line opened: its choices, the one in force marked, what each says beside it; the models
/// under their connector, the field that finds them above.
fn choices<P: Port>(
    f: &mut Frame,
    area: Rect,
    app: &App<P>,
    agent: Agent,
    which: ReadyField,
    sel: usize,
    filter: &Composer,
) -> Shown {
    let cw = content_width(area, WIDTH);
    // Each row and what it chooses: allocated for this drawing.
    let mut lines: Vec<(Line<'static>, Option<usize>)> = Vec::new();
    let mut k = 0;
    for choice in app.ready_choices(agent, which, &filter.text) {
        match choice {
            ReadyChoice::Heading(at) => {
                if !lines.is_empty() {
                    lines.push((Line::default(), None));
                }
                let name = app
                    .connectors
                    .get(at)
                    .map_or("", |v| v.config.name.as_str());
                let head = wrap::truncate(name, cw);
                lines.push((
                    Line::styled(head, theme::faint().patch(theme::strong())),
                    None,
                ));
            }
            ReadyChoice::Value(value, on) => {
                let (words, beside) = app.ready_choice_words(agent, &value);
                let here = k == sel;
                // On the highlighted row, the mark takes the row's colors.
                let mark_style = if here { theme::text() } else { theme::accent() };
                let room = cw.saturating_sub(2);
                let words = wrap::truncate(&words, room);
                let beside = wrap::truncate(&beside, room.saturating_sub(wrap::width(&words) + 2));
                let left = vec![
                    Span::styled(if on { "* " } else { "  " }, mark_style),
                    Span::styled(words, theme::text()),
                ];
                let right = vec![Span::styled(beside, theme::faint())];
                lines.push((row(split(left, right, cw), here, cw), Some(k)));
                k += 1;
            }
        }
    }
    if k == 0 {
        lines.push((Line::styled(texts::picker_nothing(), theme::faint()), None));
    }
    if which == ReadyField::Model {
        let room = dialog(f, area, WIDTH, lines.len() + 2, which.title());
        line_field(f, room.area, filter, texts::picker_placeholder());
        return (room.rect, list(f, &room, lines, sel));
    }
    // A few rows, no field: the keys under them.
    lines.push((Line::default(), None));
    lines.push((
        Line::from(hints(&[
            (texts::key_enter(), texts::hint_choose()),
            (texts::key_esc(), said::name(agent)),
        ])),
        None,
    ));
    let room = dialog(f, area, WIDTH, lines.len(), which.title());
    let bottom = room.area.y + room.area.height;
    let shown = lines
        .iter()
        .enumerate()
        .filter_map(|(j, (_, k))| k.map(|k| (room.area.y + j as u16, k)))
        .filter(|(y, _)| *y < bottom)
        .collect();
    // Allocated: the lines as drawn, once per drawing.
    let drawn: Vec<Line<'static>> = lines.into_iter().map(|(l, _)| l).collect();
    super::draw_lines(f.buffer_mut(), room.area, &drawn);
    (room.rect, shown)
}

/// Its note being written: the line's title over the field, a1pa's note in it while empty, the
/// keys under. On a screen too short for it all, the field alone.
fn writing(f: &mut Frame, area: Rect, agent: Agent, note: &Composer) -> Shown {
    // Its lines are allocated for this drawing, as every dialog's are.
    let room = dialog(f, area, WIDTH, 4, said::name(agent));
    let a = room.area;
    if a.height < 4 {
        line_field(f, Rect::new(a.x, a.y, a.width, 1), note, said::note(agent));
        return (room.rect, Vec::new());
    }
    let title = Line::from(Span::styled(
        wrap::truncate(said::field_when(), a.width as usize),
        theme::faint(),
    ));
    f.buffer_mut().set_line(a.x, a.y, &title, a.width);
    let keys = Line::from(hints(&[
        (texts::key_enter(), texts::hint_confirm()),
        (texts::key_esc(), said::name(agent)),
    ]));
    f.buffer_mut().set_line(a.x, a.y + 3, &keys, a.width);
    // Drawn last: it holds the cursor.
    line_field(
        f,
        Rect::new(a.x, a.y + 1, a.width, 1),
        note,
        said::note(agent),
    );
    (room.rect, Vec::new())
}
