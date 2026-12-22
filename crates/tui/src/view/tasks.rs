//! The tasks' dialog: each scheduled task, one row (its name, then when it runs and its state, in
//! the engine's words), then each conversation's wake-up, one row (its name, then its cadence,
//! state, next time and conversation), the highlighted one acted on by its keys under them; with
//! none, what they are and how to make a task.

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
    // Borrowed: the list's own metas, gathered once per drawing.
    let wakes = alpaa_engine::wake::all(&app.list);
    let cw = content_width(area, WIDTH);
    // The keys under the rows; with none, how to make one. Allocated for this drawing, as every
    // dialog's lines are.
    let mut keys: Vec<Span<'static>> = Vec::new();
    if rows.is_empty() && wakes.is_empty() {
        let mut line = room_lines(cw, said::schedules_empty());
        line.push(Line::raw(""));
        line.extend(room_lines(cw, alpaa_engine::wake::said::wakes_empty()));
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
    let n = rows.len() + wakes.len();
    let sel = sel.min(n.saturating_sub(1));
    match sel.checked_sub(rows.len()).and_then(|k| wakes.get(k)) {
        // A wake-up's keys: its conversation opened, its pause, its stop.
        Some((_, w)) => {
            use alpaa_engine::wake::said as wake;
            keys.extend(hint(texts::key_enter(), wake::wake_open_chat()));
            keys.push(Span::raw("   "));
            let pause = if w.paused {
                wake::wake_resume()
            } else {
                wake::wake_pause()
            };
            keys.extend(hint("P", pause));
            keys.push(Span::raw("   "));
            keys.extend(hint(texts::key_delete(), wake::wake_stop()));
        }
        None => {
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
        }
    }
    let room = dialog(f, area, WIDTH, n + 2, said::schedules_title());
    let w = room.area.width as usize;
    // As wide as the longest name, a third of the dialog at most: short names leave their lines
    // the room.
    let longest = rows
        .iter()
        .map(|t| wrap::width(&t.name))
        .chain(wakes.iter().map(|(_, w)| wrap::width(&w.name)))
        .max()
        .unwrap_or(0);
    let name_w = longest.clamp(8, (cw / 3).max(12));
    // Where the rows do not all fit, a window around the highlighted one; the keys stay under.
    let fits = (room.area.height as usize).saturating_sub(2).max(1);
    let top = sel.saturating_sub(fits - 1);
    // Allocated: the dialog's lines, once per drawing.
    let untitled = alpaa_engine::subchats::said::subchat_untitled();
    // Each row's name, line and whether it runs: the tasks', then the wake-ups'.
    let row_of = |k: usize| -> (String, String, bool) {
        match rows.get(k) {
            Some(t) => {
                let owner = alpaa_engine::schedules::owner_of(t, &app.list, untitled);
                (
                    alpaa_engine::words::plain(&t.name),
                    said::line(t, owner),
                    t.runs(),
                )
            }
            None => {
                let (m, wake) = wakes[k - rows.len()];
                let title = if m.title.is_empty() {
                    untitled
                } else {
                    &m.title
                };
                (
                    alpaa_engine::words::plain(&wake.name),
                    alpaa_engine::wake::said::listed(
                        wake,
                        alpaa_engine::wake::said::moment,
                        &alpaa_engine::words::plain(title),
                    ),
                    !wake.paused,
                )
            }
        }
    };
    let mut lines: Vec<Line<'static>> = (0..n)
        .skip(top)
        .take(fits)
        .map(|k| {
            let (name, line, runs) = row_of(k);
            let name = wrap::truncate(&name, name_w);
            let pad = name_w.saturating_sub(wrap::width(&name)) + 2;
            let line = wrap::truncate(&line, w.saturating_sub(name_w + 2));
            let style = if runs { theme::text() } else { theme::faint() };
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
    let shown = (top..n.min(top + fits))
        .map(|k| (room.area.y + (k - top) as u16, k))
        .collect();
    (room.rect, shown)
}

/// `text` wrapped to `width`, one line each.
fn room_lines(width: usize, text: &'static str) -> Vec<Line<'static>> {
    wrap::wrap(&[Span::styled(text, theme::faint())], width, &[], &[])
}
