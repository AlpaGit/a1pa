//! The tasks' dialog: each scheduled task, one row (its name, then when it runs and its state, in
//! the engine's words), the highlighted one acted on by its keys under them; with none, how to
//! make one.

use alpaa_engine::schedules::said;
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::text::{Line, Span};

use super::overlay::{Shown, content_width, dialog};
use super::{highlighted, hint};
use crate::app::App;
use crate::port::Port;
use crate::{texts, theme, wrap};

const WIDTH: u16 = 76;

pub fn tasks<P: Port>(f: &mut Frame, area: Rect, app: &App<P>, sel: usize) -> Shown {
    let rows = &app.schedules;
    let cw = content_width(area, WIDTH);
    // The keys under the rows; with none, how to make one. Allocated for this drawing, as every
    // dialog's lines are.
    let mut keys: Vec<Span<'static>> = Vec::new();
    if rows.is_empty() {
        let line = room_lines(cw, said::schedules_empty());
        let room = dialog(f, area, WIDTH, line.len() + 2, said::schedules_title());
        let mut lines = line;
        lines.push(Line::raw(""));
        lines.push(Line::from(Span::styled(
            said::schedule_example(),
            theme::faint(),
        )));
        super::draw_lines(f.buffer_mut(), room.area, &lines);
        return (room.rect, Vec::new());
    }
    // Enter opens the latest run, where the highlighted task has one.
    let has_runs = rows
        .get(sel)
        .is_some_and(|t| !alpaa_engine::schedules::runs_of(&app.list, &t.id).is_empty());
    if has_runs {
        keys.extend(hint(texts::key_enter(), said::schedule_open_run()));
        keys.push(Span::raw("   "));
    }
    keys.extend(hint("R", said::schedule_run_now()));
    keys.push(Span::raw("   "));
    let paused = rows.get(sel).is_some_and(|t| t.paused);
    keys.extend(hint(
        "P",
        if paused {
            said::schedule_resume()
        } else {
            said::schedule_pause()
        },
    ));
    keys.push(Span::raw("   "));
    keys.extend(hint(texts::key_delete(), said::schedule_remove()));
    let room = dialog(f, area, WIDTH, rows.len() + 2, said::schedules_title());
    let w = room.area.width as usize;
    let sel = sel.min(rows.len().saturating_sub(1));
    let name_w = (cw / 3).max(12);
    // Where the rows do not all fit, a window around the highlighted one; the keys stay under.
    let fits = (room.area.height as usize).saturating_sub(2).max(1);
    let top = sel.saturating_sub(fits - 1);
    // Allocated: the dialog's lines, once per drawing.
    let mut lines: Vec<Line<'static>> = rows
        .iter()
        .enumerate()
        .skip(top)
        .take(fits)
        .map(|(k, t)| {
            let name = wrap::truncate(&alpaa_engine::words::plain(&t.name), name_w);
            let pad = name_w.saturating_sub(wrap::width(&name)) + 2;
            let owner = alpaa_engine::schedules::owner_of(
                t,
                &app.list,
                alpaa_engine::subchats::said::subchat_untitled(),
            );
            let line = wrap::truncate(&said::line(t, owner), w.saturating_sub(name_w + 2));
            let style = if t.runs() {
                theme::text()
            } else {
                theme::faint()
            };
            let row = Line::from(vec![
                Span::styled(name, theme::text()),
                Span::raw(" ".repeat(pad)),
                Span::styled(line, style),
            ]);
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

/// `text` wrapped to `width`, one line each.
fn room_lines(width: usize, text: &'static str) -> Vec<Line<'static>> {
    wrap::wrap(&[Span::styled(text, theme::faint())], width, &[], &[])
}
