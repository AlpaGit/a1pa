//! The history's dialog (`app::recall`): its filter, then a row per text found, its excerpt with
//! the words found in bold and, against the row's end, the conversation it was sent in (or that
//! it was cleared from the field); the dialog's last line says when the search is catching up.

use alpaa_engine::history::said;
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::text::{Line, Span};

use super::overlay::{Shown, dialog, field, list, row, snippet};
use crate::app::{App, RecallDialog};
use crate::port::Port;
use crate::{items, theme, wrap};

const WIDTH: u16 = 76;

pub fn dialog_of<P: Port>(f: &mut Frame, area: Rect, app: &App<P>, d: &RecallDialog) -> Shown {
    let w = super::overlay::content_width(area, WIDTH);
    // Allocated: the dialog's lines, one per text found (thirty at most), as every dialog's.
    let mut lines: Vec<(Line<'static>, Option<usize>)> = Vec::new();
    match &d.found {
        None => lines.push((Line::styled(said::recall_reading(), theme::faint()), None)),
        Some(found) if found.items.is_empty() => {
            // Nothing found while the search catches up: honest, more may come.
            let said = match (found.partial, d.filter.text.trim().is_empty()) {
                (true, _) => said::recall_partial(),
                (false, true) => said::recall_none(),
                (false, false) => said::recall_nothing(),
            };
            lines.push((Line::styled(said, theme::faint()), None));
        }
        Some(found) => {
            for (k, r) in found.items.iter().enumerate() {
                // Where it was sent, against the row's end, a third of the row at most (nothing
                // for a conversation gone since). Owned: one shape for both.
                let from = match &r.from {
                    Some(id) => app.meta(id).map(items::title),
                    None => Some(said::recall_cleared().to_string()),
                };
                let from = from.as_deref().unwrap_or("");
                let from = wrap::truncate(from, w / 3);
                let fw = wrap::width(&from);
                let mut line = snippet(&r.snippet, &r.found, w.saturating_sub(fw + 2));
                let used = line.width();
                // Allocated: the gap to the row's end, a few spaces once per row drawn.
                line.spans
                    .push(Span::raw(" ".repeat(w.saturating_sub(used + fw).max(1))));
                line.spans.push(Span::styled(from, theme::faint()));
                lines.push((row(line, k == d.sel, w), Some(k)));
            }
            if found.partial {
                lines.push((Line::default(), None));
                lines.push((Line::styled(said::recall_partial(), theme::faint()), None));
            }
        }
    }
    let room = dialog(f, area, WIDTH, lines.len() + 2, said::recall_title());
    field(f, room.area, &d.filter, said::recall_filter());
    (room.rect, list(f, &room, lines, d.sel))
}
