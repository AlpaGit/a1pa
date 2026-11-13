//! The agent's own list of what it does in the turn at work (`alpaa_core::todos`): a discreet
//! card under what it writes, its steps checked as they go (`[*]` the step at work). Folded, its
//! count and the step at work, and the key that unfolds it; unfolded (Ctrl+O), a few steps and
//! the count of the others (`alpaa_engine::todos::shown`, the same in each interface).

use alpaa_core::{Todo, TodoState};
use alpaa_engine::todos::{said, shown};
use ratatui::text::{Line, Span};

use super::INSET;
use crate::{theme, wrap};

/// The card's margin, as wide as the thread's (`INSET`).
const LEAD: &str = "   ";

/// The card's lines (none without a list). Allocated: a few lines, once per drawing while a
/// list shows.
pub fn lines(todos: &[Todo], open: bool, width: usize) -> Vec<Line<'static>> {
    if todos.is_empty() {
        return Vec::new();
    }
    debug_assert_eq!(LEAD.len(), INSET);
    let done = todos.iter().filter(|t| t.state == TodoState::Done).count();
    let head = said::todos_head()
        .replace("{done}", &done.to_string())
        .replace("{all}", &todos.len().to_string());
    let mut first = vec![Span::raw(LEAD), Span::styled(head, theme::faint())];
    if !open {
        first.push(Span::styled("  Ctrl+O", theme::faint()));
    }
    let mut out = vec![Line::from(first)];
    let (range, more) = shown(todos, open);
    let room = width.saturating_sub(INSET + 4);
    for t in &todos[range] {
        let (mark, style) = match t.state {
            TodoState::Done => ("[x] ", theme::faint()),
            TodoState::Doing => ("[*] ", theme::strong()),
            TodoState::Pending => ("[ ] ", theme::text()),
        };
        out.push(Line::from(vec![
            Span::raw(LEAD),
            Span::styled(mark, theme::faint()),
            Span::styled(wrap::truncate(t.words(), room), style),
        ]));
    }
    if more > 0 {
        let more = said::todos_more().replace("{n}", &more.to_string());
        out.push(Line::from(vec![
            Span::raw(LEAD),
            Span::raw("    "),
            Span::styled(more, theme::faint()),
        ]));
    }
    out
}
