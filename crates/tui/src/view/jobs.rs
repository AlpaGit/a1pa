//! The dock's lines for the background work of the conversation shown (`alpaa_engine::jobs`):
//! one quiet line each, three at most (more: one line counts them), and, just above the line of
//! the job the palette opened, the end of its output (the same order as the window's, where the
//! line that opened it stays put).

use alpaa_engine::jobs::{self, said};
use ratatui::text::{Line, Span};

use super::{BAR, INSET};
use crate::app::App;
use crate::port::Port;
use crate::{theme, wrap};

/// Lines shown one by one; more are counted in one line.
const SHOWN: usize = 3;
/// The lines of an output shown: its end (fewer than the window's 8, on a smaller screen).
const TAIL_LINES: usize = 6;

/// A quiet line of the dock, its words cut to `width`.
fn quiet(words: &str, indent: usize, width: usize) -> Line<'static> {
    let room = width.saturating_sub(INSET + 1 + indent);
    Line::from(vec![
        Span::styled(BAR, theme::edge()),
        Span::raw(" ".repeat(INSET - 1 + indent)),
        Span::styled(wrap::truncate(words, room), theme::faint()),
    ])
}

/// The dock's lines for that work: none while none runs. Counted, the job whose output the
/// palette opened still shows, with its output, above the line that counts them.
pub(super) fn lines<P: Port>(app: &App<P>, width: usize) -> Vec<Line<'static>> {
    // Allocated: the work shown, a few, copied for `jobs::line`, which counts a slice of jobs; a
    // subagent of the CLI's shows in the track instead.
    let list: Vec<alpaa_core::Job> = (app.jobs_shown().iter())
        .filter(|j| j.agent.is_none())
        .cloned()
        .collect();
    let counted = list.len() > SHOWN;
    // Allocated: a few lines, drawn once a frame while work runs.
    let mut out = Vec::new();
    for j in &list {
        let open = app
            .jobs
            .open
            .as_ref()
            .is_some_and(|(c, id)| app.current.as_deref() == Some(c.as_str()) && *id == j.id);
        if counted && !open {
            continue;
        }
        if open {
            output(app, width, &mut out);
        }
        let what = alpaa_engine::words::plain(&j.what);
        let words = format!(
            "{}, {}",
            said::one_job()
                .replace("{kind}", jobs::kind(j.kind))
                .replace("{what}", &what),
            jobs::ran(j.since, app.now_ms)
        );
        out.push(quiet(&words, 0, width));
    }
    if counted {
        out.push(quiet(&jobs::line(&list), 0, width));
    }
    out
}

/// The end of the open job's output, as lines of the dock.
fn output<P: Port>(app: &App<P>, width: usize, out: &mut Vec<Line<'static>>) {
    match &app.jobs.out {
        None => out.push(quiet(said::reading(), 2, width)),
        Some(None) => out.push(quiet(said::output_gone(), 2, width)),
        Some(Some(text)) if text.trim().is_empty() => {
            out.push(quiet(said::no_output(), 2, width));
        }
        Some(Some(text)) => {
            let end = jobs::tail(text, TAIL_LINES);
            out.extend(end.lines().map(|l| quiet(l, 2, width)));
        }
    }
}
