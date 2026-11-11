//! The ACP registry's dialog (docs/CONNECTORS.md §1.4): the filter, then each agent the registry
//! has for this computer, its name, version and what it says of itself, the keys under; while it
//! is read, or once it could not be, one line says so.

use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::text::{Line, Span};

use super::overlay::{Shown, dialog as frame, field};
use crate::app::RegistryDialog;
use crate::{texts, theme, wrap};

pub fn dialog(f: &mut Frame, area: Rect, d: &RegistryDialog) -> Shown {
    let shown = d.shown();
    // The filter, a line of air, the rows (one at least), the keys.
    let rows = shown.len().max(1);
    let room = frame(f, area, 72, rows + 3, texts::action_registry());
    let a = room.area;
    field(
        f,
        Rect::new(a.x, a.y, a.width, 1),
        &d.filter,
        texts::registry_filter(),
    );
    let w = a.width as usize;
    let say = |text: String| Line::from(Span::styled(wrap::truncate(&text, w), theme::faint()));
    // Allocated: the rows drawn, once a drawing (some forty at most).
    let lines: Vec<Line<'static>> = match &d.list {
        None => vec![say(texts::registry_reading().to_string())],
        Some(Err(why)) => vec![say(texts::registry_failed().replace("{why}", why))],
        // Nothing for this computer, or nothing the filter keeps.
        Some(Ok(all)) if shown.is_empty() => vec![say(match all.is_empty() {
            true => texts::registry_empty().to_string(),
            false => texts::registry_none_match().to_string(),
        })],
        Some(Ok(_)) => shown
            .iter()
            .enumerate()
            .map(|(k, l)| {
                // Allocated: each row's words, written plainly (AGENTS.md §4).
                let about = l
                    .about
                    .as_deref()
                    .map(alpaa_engine::words::plain)
                    .unwrap_or_default();
                let head = format!(" {} {}", l.name, l.version);
                let rest = w.saturating_sub(wrap::width(&head) + 2);
                let line = Line::from(vec![
                    Span::styled(format!(" {}", l.name), theme::text()),
                    Span::styled(format!(" {}", l.version), theme::faint()),
                    Span::styled(
                        format!("  {}", wrap::truncate(&about, rest)),
                        theme::faint(),
                    ),
                ]);
                if k == d.sel {
                    super::highlighted(line, w)
                } else {
                    line
                }
            })
            .collect(),
    };
    // Scrolled so that the highlighted row shows, on a short screen.
    let height = (a.height as usize).saturating_sub(3).max(1);
    let first = d.sel.saturating_sub(height.saturating_sub(1));
    let shown_lines: Vec<Line<'static>> = lines.into_iter().skip(first).take(height).collect();
    let list_at = Rect::new(a.x, a.y + 2, a.width, height as u16);
    super::draw_lines(f.buffer_mut(), list_at, &shown_lines);
    let hint = Line::from(Span::styled(
        wrap::truncate(texts::registry_hint(), w),
        theme::faint(),
    ));
    if a.height > 3 {
        f.buffer_mut()
            .set_line(a.x, a.y + a.height - 1, &hint, a.width);
    }
    let rows = (0..shown_lines.len())
        .map(|k| (list_at.y + k as u16, first + k))
        .collect();
    (room.rect, rows)
}
