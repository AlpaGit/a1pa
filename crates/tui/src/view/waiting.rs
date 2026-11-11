//! The waiting line (`alpaa_engine::waiting`): while a turn waits for its first word, thinks, or
//! waits between two steps, the turn's verb and how long it has run, where the reply will be
//! written. No mark before the verb (a terminal draws no picture, and a symbol is no mark,
//! AGENTS.md §4): its letters are lit in turn by 24-bit colors, a letter per frame; the verb
//! stays still on a terminal's named colors and when the system asks for no animations. A long
//! turn keeps its duration under the reply that ended it (`took`).

use std::collections::BTreeMap;

use alpaa_engine::waiting::{at_work, elapsed, shimmer, shimmer_at, verb};
use alpaa_engine::{Began, Root};
use ratatui::style::Style;
use ratatui::text::{Line, Span};

use super::INSET;
use crate::theme;

/// The line for the turn at work in `conversation`, begun when the engine says (`began`), at
/// `now_ms`, the shimmer at `frame` (`still`: it does not move).
pub(super) fn line(
    conversation: &str,
    roots: &BTreeMap<u64, Root>,
    began: Option<Began>,
    now_ms: i64,
    frame: usize,
    still: bool,
) -> Vec<Line<'static>> {
    let Some((opener, since)) = at_work(began, roots) else {
        return Vec::new();
    };
    let word = verb(conversation, opener);
    // A dozen spans, built once per frame while the line shows; each letter borrows the verb's
    // static text, nothing copied; the indent, a few spaces.
    let mut spans = vec![Span::raw(" ".repeat(INSET))];
    match theme::shimmer_ends().filter(|_| !still) {
        Some((base, lit)) => {
            let at = shimmer_at(frame, word.chars().count());
            for (k, (from, c)) in word.char_indices().enumerate() {
                let color = base.mix(lit, shimmer(k, at)).color();
                let letter: &'static str = &word[from..from + c.len_utf8()];
                spans.push(Span::styled(letter, Style::new().fg(color)));
            }
        }
        None => spans.push(Span::styled(word, theme::waiting())),
    }
    spans.push(Span::raw("  "));
    spans.push(Span::styled(elapsed(now_ms - since), theme::faint()));
    vec![Line::from(spans)]
}

/// The quiet line under a reply that ended a long turn: how long the turn ran.
pub(super) fn took(ms: i64) -> Line<'static> {
    // Two spans, once per reply drawn (its lines are kept).
    Line::from(vec![
        Span::raw(" ".repeat(INSET)),
        Span::styled(elapsed(ms), theme::faint()),
    ])
}
