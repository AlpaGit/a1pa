//! The work lists' dialog: the list shown (its title on top), a line of where it stands, then
//! each item on a row (its number and title, its state, who holds it or what it waits for), the
//! highlighted one acted on by the keys under them; a field in their place while one is written.
//! With no list, what to do next.

use alpaa_engine::worklists::{List, said};
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::text::{Line, Span};

use super::overlay::{Shown, content_width, dialog, field};
use super::{highlighted, hint, spans_width};
use crate::app::{App, More, WorklistsDialog, Writes};
use crate::port::Port;
use crate::{texts, theme, wrap};

const WIDTH: u16 = 96;

pub fn worklists<P: Port>(f: &mut Frame, area: Rect, app: &App<P>, d: &WorklistsDialog) -> Shown {
    let cw = content_width(area, WIDTH);
    let list = app.worklist_shown(d);
    let several = app.worklists_here().len() > 1;
    // Allocated: the dialog's lines and keys, once per drawing, as every dialog's are.
    let title = list.map_or_else(
        || said::title().to_string(),
        |l| said::show_list().replace("{title}", &alpaa_engine::words::plain(&l.title)),
    );
    // With no live list, the lists of the project in the trash still come back by M.
    let restorable = list.is_some() || !app.more_rows(None).is_empty();
    let keys = key_lines(keys(list, several, restorable), cw);
    // The list's other actions, while they show: one line each, then their keys.
    let more = d.more.map(|at| (at, app.more_rows(list)));
    let Some(list) = list else {
        let mut lines = wrap::wrap(&[Span::styled(said::empty(), theme::faint())], cw, &[], &[]);
        let foot_rows = match &more {
            Some((_, rows)) => rows.len() + 1,
            None => keys.len().max(1),
        };
        let room = dialog(f, area, WIDTH, lines.len() + 2 + foot_rows, &title);
        lines.push(Line::raw(""));
        let foot = room.area.y + lines.len() as u16;
        let w = room.area.width as usize;
        match (&d.field, &more) {
            (Some((writes, input)), _) => {
                field(f, line_at(room.area, foot), input, hint_of(*writes))
            }
            (None, Some((at, rows))) => more_lines(app, None, rows, *at, w, cw, &mut lines),
            (None, None) => lines.extend(keys),
        }
        super::draw_lines(f.buffer_mut(), room.area, &lines);
        return (room.rect, Vec::new());
    };
    let rows = &list.items;
    // The head, the rows (or what says there are none), a line of air, then the keys, the
    // field, the item's texts being edited or the other actions.
    let shown_rows = rows.len().max(1);
    let foot = match (&d.field, &d.form, &more) {
        (Some(_), _, _) => 1,
        (None, Some(_), _) => FORM_ROWS + 1,
        (None, None, Some((_, more))) => more.len() + 1,
        (None, None, None) => keys.len(),
    };
    let room = dialog(f, area, WIDTH, 2 + shown_rows + 1 + foot, &title);
    let w = room.area.width as usize;
    let mut lines: Vec<Line<'static>> = vec![head(list), Line::raw("")];
    let fits = (room.area.height as usize)
        .saturating_sub(lines.len() + 1 + foot)
        .max(1);
    // The item being edited holds the highlight while its texts show, else the one the keys act on.
    let sel = match &d.form {
        Some(form) => rows
            .iter()
            .position(|i| i.id == form.item)
            .unwrap_or(rows.len()),
        None => d.row(list),
    };
    let top = sel
        .min(rows.len().saturating_sub(1))
        .saturating_sub(fits - 1);
    let first_row = room.area.y + lines.len() as u16;
    if rows.is_empty() {
        lines.push(Line::from(Span::styled(said::no_items(), theme::faint())));
    }
    let title_w = (w * 2 / 5).max(16);
    for (k, i) in rows.iter().enumerate().skip(top).take(fits) {
        let name = wrap::truncate(
            &format!("{}. {}", i.id, alpaa_engine::words::plain(&i.title)),
            title_w,
        );
        let pad = title_w.saturating_sub(wrap::width(&name)) + 2;
        let state = said::state(i.state);
        // Held while it is worked on; once finished, who did it (dropped: no one to name).
        let more = said::status(i).or_else(|| {
            let words = if i.state.finished() {
                said::done_by()
            } else {
                said::held_by()
            };
            i.holder
                .as_deref()
                .filter(|_| i.state != alpaa_engine::worklists::State::Dropped)
                .map(|h| words.replace("{title}", &holder_title(app, h)))
        });
        let rest = w.saturating_sub(title_w + 2 + wrap::width(state) + 2);
        let mut spans = vec![
            Span::styled(name, theme::text()),
            Span::raw(" ".repeat(pad)),
            Span::styled(
                state.to_string(),
                if i.state.finished() {
                    theme::faint()
                } else {
                    theme::text()
                },
            ),
        ];
        if let Some(more) = more {
            spans.push(Span::raw("  "));
            spans.push(Span::styled(wrap::truncate(&more, rest), theme::faint()));
        }
        let row = Line::from(spans);
        // While the list's other actions show, they hold the one highlight: they are the list's.
        lines.push(if k == sel && d.more.is_none() {
            highlighted(row, w)
        } else {
            row
        });
    }
    lines.push(Line::raw(""));
    let foot_y = room.area.y + lines.len() as u16;
    match (&d.field, &d.form, &more) {
        (Some((writes, input)), _, _) => {
            field(f, line_at(room.area, foot_y), input, hint_of(*writes))
        }
        (None, Some(form), _) => {
            // The labels and the fields not edited drawn here, the one with the keys after
            // (its cursor shows).
            let labels = [
                said::title_hint(),
                said::what_hint(),
                said::done_when_hint(),
            ];
            let label_w = labels.iter().map(|l| wrap::width(l)).max().unwrap_or(0) + 2;
            for (k, (label, input)) in labels.iter().zip(&form.fields).enumerate() {
                let pad = label_w.saturating_sub(wrap::width(label));
                let mut spans = vec![
                    Span::styled(label.to_string(), theme::faint()),
                    Span::raw(" ".repeat(pad)),
                ];
                if k != form.at {
                    // Where the field's mark would be: the texts line up, edited or not. A line
                    // break shown as a space, copied only when the text has one.
                    let room = w.saturating_sub(label_w + 2);
                    let text = match input.text.contains('\n') {
                        true => std::borrow::Cow::Owned(input.text.replace('\n', " ")),
                        false => std::borrow::Cow::Borrowed(input.text.as_str()),
                    };
                    spans.push(Span::raw("  "));
                    spans.push(Span::styled(wrap::truncate(&text, room), theme::text()));
                }
                lines.push(Line::from(spans));
            }
            lines.extend(key_lines(
                vec![
                    ("Tab", texts::hint_next_field()),
                    (texts::key_enter(), texts::hint_confirm()),
                    (texts::key_esc(), texts::close()),
                ],
                cw,
            ));
            let at = line_at(room.area, foot_y + form.at as u16);
            let at = Rect::new(
                at.x + label_w as u16,
                at.y,
                at.width.saturating_sub(label_w as u16),
                1,
            );
            super::draw_lines(f.buffer_mut(), room.area, &lines);
            field(f, at, &form.fields[form.at], labels[form.at]);
            return (room.rect, Vec::new());
        }
        (None, None, Some((at, rows))) => more_lines(app, Some(list), rows, *at, w, cw, &mut lines),
        (None, None, None) => lines.extend(keys),
    }
    super::draw_lines(f.buffer_mut(), room.area, &lines);
    let shown = (top..rows.len().min(top + fits))
        .map(|k| (first_row + (k - top) as u16, k))
        .collect();
    (room.rect, shown)
}

/// Where the list stands: its items by state, and whether a1pa leads the work.
fn head(l: &List) -> Line<'static> {
    let summary = said::summary(l);
    // Paused once a1pa led it; never started, nothing to say.
    let state = match (l.running, l.led()) {
        (true, _) => said::running(),
        (false, true) => said::paused(),
        (false, false) => "",
    };
    let mut spans = Vec::new();
    if !summary.is_empty() {
        spans.push(Span::styled(summary, theme::text()));
        spans.push(Span::raw("   "));
    }
    spans.push(Span::styled(state, theme::faint()));
    Line::from(spans)
}

/// The keys of the dialog, those that apply: start or pause, add, a new list, the next one. The
/// same whatever the highlighted item's state: the dialog keeps its height while the highlight
/// moves (a key that does not apply to it does nothing).
fn keys(list: Option<&List>, several: bool, restorable: bool) -> Vec<(&'static str, &'static str)> {
    let mut out = Vec::new();
    if let Some(l) = list {
        let label = match (l.running, l.led()) {
            (true, _) => said::pause(),
            (false, true) => said::resume(),
            (false, false) => said::run(),
        };
        out.push(("S", label));
    }
    out.push(("A", said::key_add()));
    if list.is_some_and(|l| !l.items.is_empty()) {
        out.push(("E", said::edit()));
        out.push((texts::key_enter(), said::open_holder()));
        out.push(("D", said::mark_done()));
        out.push(("V", said::mark_verified()));
        out.push(("R", said::release()));
        out.push((texts::key_delete(), said::drop()));
        out.push(("Alt+↑ ↓", said::moved_key()));
    }
    if restorable {
        out.push(("M", said::key_more()));
    }
    out.push(("N", said::key_new()));
    if several {
        out.push(("Tab", said::key_next_list()));
    }
    out
}

/// The keys laid on as many lines as `width` needs, three spaces between two.
fn key_lines(pairs: Vec<(&'static str, &'static str)>, width: usize) -> Vec<Line<'static>> {
    let mut lines = Vec::new();
    let mut line: Vec<Span<'static>> = Vec::new();
    for (key, what) in pairs {
        let h = hint(key, what);
        if !line.is_empty() && spans_width(&line) + 3 + spans_width(&h) > width {
            lines.push(Line::from(std::mem::take(&mut line)));
        }
        if !line.is_empty() {
            line.push(Span::raw("   "));
        }
        line.extend(h);
    }
    if !line.is_empty() {
        lines.push(Line::from(line));
    }
    lines
}

fn hint_of(writes: Writes) -> &'static str {
    match writes {
        Writes::Item => said::add_hint(),
        Writes::List | Writes::Rename => said::name_hint(),
        Writes::Rules => said::rules_field(),
        Writes::Export => said::export_field(),
    }
}

/// The fields of an item's texts: its title, what to do, when it is done.
const FORM_ROWS: usize = 3;

/// The rows of the list's other actions (`list`: None when the project has no live list), the
/// row `at` highlighted, then their keys.
fn more_lines<P: Port>(
    app: &App<P>,
    list: Option<&List>,
    rows: &[More],
    at: usize,
    w: usize,
    cw: usize,
    lines: &mut Vec<Line<'static>>,
) {
    for (k, row) in rows.iter().enumerate() {
        let line = Line::from(Span::styled(more_label(app, list, row), theme::text()));
        lines.push(if k == at { highlighted(line, w) } else { line });
    }
    // Left and Right only where a value turns.
    let mut keys = vec![(texts::key_enter(), texts::hint_choose())];
    if rows
        .iter()
        .any(|r| matches!(r, More::Parallel | More::Profile { .. }))
    {
        keys.push((texts::key_left_right(), texts::hint_change()));
    }
    keys.push((texts::key_esc(), texts::close()));
    lines.extend(key_lines(keys, cw));
}

/// What a row of the list's other actions says, with the value it turns.
fn more_label<P: Port>(app: &App<P>, list: Option<&List>, row: &More) -> String {
    // Allocated: the row's words, once per drawing, as every dialog's are.
    match (row, list) {
        (More::Parallel, Some(list)) => said::parallel().replace("{n}", &list.parallel.to_string()),
        (More::Profile { reviewer }, Some(list)) => {
            let (head, name, none) = if *reviewer {
                (said::reviewer(), &list.reviewer, said::reviewer_default())
            } else {
                (said::executor(), &list.executor, said::profile_default())
            };
            said::profile_line()
                .replace("{head}", head)
                .replace("{name}", name.as_deref().unwrap_or(none))
        }
        (More::Parallel | More::Profile { .. }, None) => String::new(),
        (More::Coordinator, _) => said::open_coordinator().to_string(),
        (More::Rules, _) => said::rules().to_string(),
        (More::Rename, _) => said::rename().to_string(),
        (More::Export, _) => said::export().to_string(),
        (More::Trash, _) => said::trash().to_string(),
        (More::Restore(id), _) => {
            let title = app.worklists.iter().find(|l| l.id == *id).map_or_else(
                || said::untitled().to_string(),
                |l| alpaa_engine::words::plain(&l.title),
            );
            said::restore_list().replace("{title}", &title)
        }
    }
}

/// The title of the conversation that holds an item, as the list shows it.
fn holder_title<P: Port>(app: &App<P>, id: &str) -> String {
    app.meta(id)
        .map(|m| m.title.as_str())
        .filter(|t| !t.is_empty())
        .map_or_else(
            || alpaa_engine::subchats::said::subchat_untitled().to_string(),
            alpaa_engine::words::plain,
        )
}

/// The one-line place at row `y` of `area`.
fn line_at(area: Rect, y: u16) -> Rect {
    Rect::new(
        area.x,
        y.min(area.y + area.height.saturating_sub(1)),
        area.width,
        1,
    )
}
