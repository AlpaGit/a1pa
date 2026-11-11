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
use crate::app::{App, WorklistsDialog, Writes};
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
    let keys = key_lines(keys(list, several), cw);
    let Some(list) = list else {
        let mut lines = wrap::wrap(&[Span::styled(said::empty(), theme::faint())], cw, &[], &[]);
        let room = dialog(f, area, WIDTH, lines.len() + 2 + keys.len().max(1), &title);
        lines.push(Line::raw(""));
        let foot = room.area.y + lines.len() as u16;
        match &d.field {
            Some((writes, input)) => field(f, line_at(room.area, foot), input, hint_of(*writes)),
            None => lines.extend(keys),
        }
        super::draw_lines(f.buffer_mut(), room.area, &lines);
        return (room.rect, Vec::new());
    };
    let rows = &list.items;
    // The head, the rows (or what says there are none), a line of air, then the keys or the
    // field.
    let shown_rows = rows.len().max(1);
    let foot = if d.field.is_some() { 1 } else { keys.len() };
    let room = dialog(f, area, WIDTH, 2 + shown_rows + 1 + foot, &title);
    let w = room.area.width as usize;
    let mut lines: Vec<Line<'static>> = vec![head(list), Line::raw("")];
    let fits = (room.area.height as usize)
        .saturating_sub(lines.len() + 1 + foot)
        .max(1);
    let sel = d.sel.min(rows.len().saturating_sub(1));
    let top = sel.saturating_sub(fits - 1);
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
        lines.push(if k == sel { highlighted(row, w) } else { row });
    }
    lines.push(Line::raw(""));
    let foot_y = room.area.y + lines.len() as u16;
    match &d.field {
        Some((writes, input)) => field(f, line_at(room.area, foot_y), input, hint_of(*writes)),
        None => lines.extend(keys),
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
    let state = match (l.running, led(l)) {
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

/// Whether a1pa led the list once: a coordinator, or an item that went to a chat.
fn led(l: &List) -> bool {
    l.coordinator.is_some() || l.items.iter().any(|i| i.holder.is_some())
}

/// The keys of the dialog, those that apply: start or pause, add, a new list, the next one.
fn keys(list: Option<&List>, several: bool) -> Vec<(&'static str, &'static str)> {
    let mut out = Vec::new();
    if let Some(l) = list {
        let label = match (l.running, led(l)) {
            (true, _) => said::pause(),
            (false, true) => said::resume(),
            (false, false) => said::run(),
        };
        out.push(("S", label));
    }
    out.push(("A", said::key_add()));
    if list.is_some_and(|l| !l.items.is_empty()) {
        out.push((texts::key_enter(), said::open_holder()));
        out.push(("D", said::mark_done()));
        out.push(("V", said::mark_verified()));
        out.push(("R", said::release()));
        out.push((texts::key_delete(), said::drop()));
        out.push(("Alt+↑ ↓", said::moved_key()));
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
        Writes::List => said::name_hint(),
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
