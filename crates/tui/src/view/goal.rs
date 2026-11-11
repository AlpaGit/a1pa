//! The goal's dialog: the whole objective, who set it and where it stands, the rounds, the
//! reviewer's last word and next step; then its rows (the user's limit, the one action its state
//! calls for, Edit, Clear), the row the keys move highlighted; under them, the keys.

use alpaa_engine::goal::said;
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::text::{Line, Span};

use super::highlighted;
use super::overlay::{Shown, content_width, dialog};
use crate::app::{App, GoalDialog, GoalRow};
use crate::port::Port;
use crate::{texts, theme, wrap};

const WIDTH: u16 = 72;

pub fn goal<P: Port>(f: &mut Frame, area: Rect, app: &App<P>, d: &GoalDialog) -> Shown {
    let (Some(id), Some(goal)) = (app.current.as_deref(), app.goal_shown()) else {
        return Shown::default();
    };
    let cw = content_width(area, WIDTH);
    let turn = app.threads.get(id).and_then(|t| t.turn.as_ref());
    let shown = said::shown(goal, turn, app.approvals_waiting() > 0);
    let state = said::line_state(goal, shown, said::clock);
    // Every line, with the row it chooses (None: words). Allocated for this drawing, as every
    // dialog's lines are.
    let mut lines: Vec<(Option<usize>, Line<'static>)> = Vec::new();
    let mut words = |text: &str, style| {
        for l in wrap::wrap_plain(text, style, cw, &[], &[]) {
            lines.push((None, l));
        }
    };
    words(&goal.text, theme::text());
    // Who set it, then where it stands, each on its line (the state carries the reviewer's
    // own words when it is blocked).
    words(said::by(goal), theme::faint());
    // At work, its rounds say it all (the line under).
    // Blocked, its reason follows under "Last review": the state is said alone.
    match shown {
        said::Shown::On { .. } => {}
        said::Shown::Blocked => words(said::goal_blocked_plain(), theme::faint()),
        _ if !state.is_empty() => words(&state, theme::faint()),
        _ => {}
    }
    let rounds = if goal.round == 1 {
        said::goal_round_so_far().to_string()
    } else {
        said::goal_rounds_so_far().replace("{n}", &goal.round.to_string())
    };
    words(&rounds, theme::faint());
    for (label, text) in [
        (said::goal_last_word(), goal.why.as_deref()),
        (said::goal_next_step(), goal.next.as_deref()),
    ] {
        if let Some(text) = text.map(str::trim).filter(|w| !w.is_empty()) {
            words("", theme::text());
            words(label, theme::faint());
            words(&alpaa_engine::words::plain(text), theme::text());
        }
    }
    lines.push((None, Line::raw("")));
    for (k, row) in app.goal_rows().into_iter().enumerate() {
        let line = match row {
            GoalRow::Limit => {
                // Allocated: the row's spans, once per drawing.
                let mut spans = vec![
                    Span::raw("  "),
                    Span::styled(said::goal_limit_title(), theme::faint()),
                ];
                for l in said::LIMITS {
                    spans.push(Span::raw("  "));
                    let style = if l == goal.limit {
                        theme::strong()
                    } else {
                        theme::faint()
                    };
                    spans.push(Span::styled(said::limit_words(l), style));
                }
                Line::from(spans)
            }
            GoalRow::Act(a) => row_line(said::action_words(a)),
            GoalRow::Edit => row_line(said::goal_edit()),
            GoalRow::Clear => row_line(said::goal_clear()),
        };
        lines.push((
            Some(k),
            if k == d.sel {
                highlighted(line, cw)
            } else {
                line
            },
        ));
    }
    lines.push((None, Line::raw("")));
    lines.push((
        None,
        Line::from(super::hints(&[
            (texts::key_enter(), texts::hint_choose()),
            ("←→", texts::hint_limit()),
        ])),
    ));
    let room = dialog(f, area, WIDTH, lines.len(), said::goal_title());
    // Cloned: the frame draws its own copy of the lines, as every dialog's.
    let drawn: Vec<Line<'static>> = lines.iter().map(|(_, l)| l.clone()).collect();
    super::draw_lines(f.buffer_mut(), room.area, &drawn);
    let shown = lines
        .iter()
        .take(room.area.height as usize)
        .enumerate()
        .filter_map(|(y, (k, _))| k.map(|k| (room.area.y + y as u16, k)))
        .collect();
    (room.rect, shown)
}

/// A row of a gesture, set in as the others.
fn row_line(words: &'static str) -> Line<'static> {
    Line::from(vec![Span::raw("  "), Span::styled(words, theme::text())])
}
