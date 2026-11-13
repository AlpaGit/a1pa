//! What an `@` finds (`app::mention`), in the queue's place above the field: the files of the
//! conversation's folders, then the other conversations, as many as fit, the one chosen always
//! among them, each after an `@` as it will be written (a path cut at its start: its end tells it
//! apart).

use ratatui::text::{Line, Span};

use super::{BAR, INSET, on_surface};
use crate::app::mention::Found;
use crate::{theme, wrap};

/// The lines of the list, `room` at most.
pub(super) fn lines(found: &Found, sel: usize, room: usize, width: usize) -> Vec<Line<'static>> {
    let n = found.lines();
    let sel = sel.min(n.saturating_sub(1));
    let fit = room.max(1).min(n);
    let bar = Span::styled(BAR, theme::edge());
    // Allocated: the room before the names, once for every line.
    let pad = " ".repeat(INSET - 1);
    let most = width.saturating_sub(INSET + 5);
    // A file by its path, cut at its start; a conversation by its title.
    let files = found
        .files
        .iter()
        .map(|(p, _)| wrap::truncate_start(p, most));
    let titles = found.rows.iter().map(|(_, t)| wrap::truncate(t, most));
    files
        .chain(titles)
        .enumerate()
        .skip(sel.saturating_sub(fit.saturating_sub(1)))
        .take(fit)
        .map(|(k, name)| {
            let style = match k == sel {
                true => theme::selected(),
                false => theme::text(),
            };
            // The bar and the room are styled spans each line holds a copy of (two short
            // strings); allocated: the line's words, once per line drawn.
            let spans = vec![
                bar.clone(),
                Span::raw(pad.clone()),
                Span::styled(format!("@{name}"), style),
            ];
            on_surface(Line::from(spans), width, theme::panel())
        })
        .collect()
}
