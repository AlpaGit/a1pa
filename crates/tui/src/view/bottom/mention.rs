//! The conversations an `@` finds (`app::mention`), in the queue's place above the field: as many
//! as fit, the one chosen always among them, each after an `@` as it will be written.

use ratatui::text::{Line, Span};

use super::{BAR, INSET, on_surface};
use crate::app::mention::Found;
use crate::{theme, wrap};

/// The lines of the list, `room` at most.
pub(super) fn lines(found: &Found, sel: usize, room: usize, width: usize) -> Vec<Line<'static>> {
    let n = found.rows.len();
    let sel = sel.min(n.saturating_sub(1));
    let fit = room.max(1).min(n);
    let bar = Span::styled(BAR, theme::edge());
    // Allocated: the room before the names, once for every line.
    let pad = " ".repeat(INSET - 1);
    found
        .rows
        .iter()
        .enumerate()
        .skip(sel.saturating_sub(fit.saturating_sub(1)))
        .take(fit)
        .map(|(k, (_, title))| {
            let style = match k == sel {
                true => theme::selected(),
                false => theme::text(),
            };
            // Allocated: the line's words, once per line drawn; the bar and the room are styled
            // spans each line holds a copy of (two short strings).
            let name = format!(
                "@{}",
                wrap::truncate(title, width.saturating_sub(INSET + 5))
            );
            let spans = vec![
                bar.clone(),
                Span::raw(pad.clone()),
                Span::styled(name, style),
            ];
            on_surface(Line::from(spans), width, theme::panel())
        })
        .collect()
}
