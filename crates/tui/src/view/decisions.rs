//! The agent's questions: their dialog (each question waiting with its choices, the one the keys
//! are on highlighted, and what the agent does meanwhile; those answered with "Change" and
//! "Always"; the next step, "Accept all", the "Auto decisions" switch; the keys), and the card
//! under the thread that says they wait.

use alpaa_engine::questions::{Set, said};
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::text::{Line, Span};

use super::cards::card;
use super::highlighted;
use super::overlay::{Shown, content_width, dialog, field};
use crate::app::{App, DecisionRow, DecisionsDialog};
use crate::markdown::Links;
use crate::port::Port;
use crate::{texts, theme, wrap};

const WIDTH: u16 = 76;

pub fn decisions<P: Port>(f: &mut Frame, area: Rect, app: &App<P>, d: &DecisionsDialog) -> Shown {
    let cw = content_width(area, WIDTH);
    let sets = app.questions_shown();
    let open = alpaa_engine::questions::open(sets);
    let title = match open {
        0 => said::decisions_done().to_string(),
        n => said::decisions_title().replace("{n}", &n.to_string()),
    };
    // Every line, with the row it chooses (None: words), and where the field goes. Allocated
    // for this drawing, as every dialog's lines are.
    let mut lines: Vec<(Option<usize>, Line<'static>)> = Vec::new();
    let mut field_at = None;
    for (k, row) in app.decision_rows().into_iter().enumerate() {
        let on = k == d.sel;
        let mark = |line: Line<'static>| if on { highlighted(line, cw) } else { line };
        match row {
            DecisionRow::Waiting(key) => {
                let Some(q) = app.question(key) else {
                    continue;
                };
                for l in
                    wrap::wrap_plain(&q.text, theme::text().patch(theme::strong()), cw, &[], &[])
                {
                    lines.push((Some(k), mark(l)));
                }
                // Its tag, and whether the agent waits on it; then why it asks.
                let head = [
                    q.head.as_str(),
                    if q.blocks {
                        said::decisions_blocks()
                    } else {
                        ""
                    },
                ]
                .into_iter()
                .filter(|t| !t.is_empty())
                .collect::<Vec<_>>()
                .join(", ");
                // What the agent does meanwhile, as the tool told it.
                let meanwhile = sets
                    .iter()
                    .find(|s| s.n == key.0)
                    .and_then(|s| said::meanwhile(s, q))
                    .unwrap_or_default();
                for text in [head.as_str(), q.context.as_str(), meanwhile.as_str()] {
                    if text.is_empty() {
                        continue;
                    }
                    for l in wrap::wrap_plain(text, theme::faint(), cw, &[], &[]) {
                        lines.push((Some(k), l));
                    }
                }
                for l in choices_lines(app, d, key, on, cw) {
                    lines.push((Some(k), l));
                }
                if on && d.own.is_some() {
                    field_at = Some(lines.len());
                    lines.push((Some(k), Line::raw("")));
                }
                lines.push((None, Line::raw("")));
            }
            DecisionRow::Taken(key) => {
                for l in wrap::wrap_plain(&taken(sets, key), theme::faint(), cw, &[], &[]) {
                    lines.push((Some(k), mark(l)));
                }
                // "Change", then "Always" where it is offered; the one the keys are on chosen.
                let pill = |words: &str, c: usize| {
                    let style = if on && d.choice == c {
                        theme::chosen()
                    } else {
                        theme::faint()
                    };
                    Span::styled(format!(" {words} "), style)
                };
                let mut row = vec![Span::raw("  "), pill(said::decisions_change(), 0)];
                if app.always_offered(key) {
                    row.push(Span::raw(" "));
                    row.push(pill(said::decisions_always(), 1));
                }
                lines.push((Some(k), Line::from(row)));
            }
            DecisionRow::GoOn => {
                let text =
                    said::decisions_continue().replace("{next}", app.next_step().unwrap_or(""));
                lines.push((
                    Some(k),
                    mark(Line::styled(wrap::truncate(&text, cw), theme::text())),
                ));
            }
            DecisionRow::AcceptAll => {
                let line = Line::styled(said::decisions_accept_all(), theme::accent());
                lines.push((Some(k), mark(line)));
            }
            DecisionRow::Auto => {
                let state = match app.auto_answers_shown() {
                    true => said::decisions_on(),
                    false => said::decisions_off(),
                };
                let line = Line::styled(
                    said::decisions_auto_is().replace("{state}", state),
                    theme::text(),
                );
                lines.push((Some(k), mark(line)));
            }
        }
    }
    lines.push((None, Line::raw("")));
    lines.push((
        None,
        Line::from(super::hints(&[
            ("↑ ↓ ← →", texts::hint_choose()),
            (said::decisions_key_space(), said::decisions_hint_space()),
            (texts::key_enter(), texts::hint_confirm()),
        ])),
    ));
    let room = dialog(f, area, WIDTH, lines.len(), &title);
    // Cloned: the frame draws its own copy of the lines, as every dialog's.
    let drawn: Vec<Line<'static>> = lines.iter().map(|(_, l)| l.clone()).collect();
    super::draw_lines(f.buffer_mut(), room.area, &drawn);
    if let (Some(y), Some(own)) = (field_at, d.own.as_ref())
        && (y as u16) < room.area.height
    {
        let at = Rect::new(room.area.x, room.area.y + y as u16, room.area.width, 1);
        field(f, at, own, said::decisions_own_hint());
    }
    let shown = lines
        .iter()
        .take(room.area.height as usize)
        .enumerate()
        .filter_map(|(y, (k, _))| k.map(|k| (room.area.y + y as u16, k)))
        .collect();
    (room.rect, shown)
}

/// A question's choices, as many on a line as fit: the one the keys are on chosen, those
/// picked of one that takes several marked, the recommended said, then "Other…".
fn choices_lines<P: Port>(
    app: &App<P>,
    d: &DecisionsDialog,
    key: (u32, usize),
    on: bool,
    width: usize,
) -> Vec<Line<'static>> {
    let Some(q) = app.question(key) else {
        return Vec::new();
    };
    // Copied: the places picked, a few, read once per drawing.
    let picked = d
        .picks
        .get(&key)
        .cloned()
        .unwrap_or_else(|| q.recommended());
    let n = q.choices.len();
    // Allocated: each choice's words and style, then the lines they flow into, once per drawing.
    let mut pills: Vec<Span<'static>> = q
        .choices
        .iter()
        .enumerate()
        .map(|(c, choice)| {
            let box_ = match (q.multi, picked.contains(&c)) {
                (true, true) => "[x] ",
                (true, false) => "[ ] ",
                _ => "",
            };
            let rec = match choice.recommended {
                true => format!(" ({})", said::decisions_recommended().to_lowercase()),
                false => String::new(),
            };
            let style = if on && d.choice == c {
                theme::chosen()
            } else {
                theme::text()
            };
            Span::styled(format!(" {box_}{}{rec} ", choice.label), style)
        })
        .collect();
    let other = if on && d.choice >= n {
        theme::chosen()
    } else {
        theme::faint()
    };
    // With no choice to take, the field is the answer.
    let open_words = match n {
        0 => said::decisions_answer(),
        _ => said::decisions_other(),
    };
    pills.push(Span::styled(format!(" {open_words} "), other));
    let mut lines: Vec<Line<'static>> = Vec::new();
    let mut row: Vec<Span<'static>> = vec![Span::raw("  ")];
    for pill in pills {
        let used = super::spans_width(&row);
        if used > 2 && used + 1 + wrap::width(&pill.content) > width {
            lines.push(Line::from(std::mem::replace(
                &mut row,
                vec![Span::raw("  ")],
            )));
        } else if used > 2 {
            row.push(Span::raw(" "));
        }
        row.push(pill);
    }
    lines.push(Line::from(row));
    lines
}

/// A question answered, in one line (a secret's answer hidden).
fn taken(sets: &[Set], key: (u32, usize)) -> String {
    sets.iter()
        .find(|s| s.n == key.0)
        .and_then(|s| s.questions.get(key.1))
        .map(said::taken_line)
        .unwrap_or_default()
}

/// The card under the thread while the conversation has questions: how many wait and how to
/// reach them, each question in a line, those answered, and the next step.
pub fn card_lines(sets: &[Set], width: usize) -> (Vec<Line<'static>>, Links) {
    let w = super::cards::room(width);
    let open = alpaa_engine::questions::open(sets);
    let title = match open {
        0 => said::decisions_done().to_string(),
        n => said::decisions_title().replace("{n}", &n.to_string()),
    };
    // Allocated: the card's lines, made when its conversation's questions change.
    let mut head = vec![Span::styled(title, theme::text().patch(theme::strong()))];
    let reach = said::decisions_reach();
    let used = super::spans_width(&head);
    // Tab reaches the questions waiting: none, no hint.
    if open > 0 && used + 2 + wrap::width(reach) <= w {
        head.push(Span::raw(" ".repeat(w - used - wrap::width(reach))));
        head.push(Span::styled(reach, theme::faint()));
    }
    let mut body = vec![Line::from(head)];
    for s in sets {
        for (k, q) in s.questions.iter().enumerate() {
            let (text, style) = match &q.answer {
                Some(_) => (taken(sets, (s.n, k)), theme::faint()),
                // Cloned: the card's line owns its words, made when the questions change.
                None => (q.question.text.clone(), theme::text()),
            };
            body.extend(wrap::wrap_plain(&text, style, w, &[], &[]));
        }
    }
    if let Some(next) = sets.iter().rev().find_map(|s| s.next.as_deref()) {
        let text = said::decisions_continue().replace("{next}", next);
        body.extend(wrap::wrap_plain(&text, theme::faint(), w, &[], &[]));
    }
    let lines = card(body, width, theme::accent());
    let links = super::cards::air(lines.len());
    (lines, links)
}
