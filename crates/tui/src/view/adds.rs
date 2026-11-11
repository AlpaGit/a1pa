//! The dialogs of what the window's "+" menu adds (`app::adds`): another conversation's
//! context (the conversations found by the words typed, then its two forms), and the folders
//! the conversation works in (its own, the first marked, the recent ones, adding one by its
//! path, untying one).

use alpaa_engine::plus::folders::name;
use alpaa_engine::plus::{
    context_filter, context_nothing, context_points, context_points_body, context_view,
    context_view_body, folder_recent, folder_remove, folder_title, folder_typed, plus_context,
};
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::text::{Line, Span};

use super::overlay::{Shown, dialog, field, list, row};
use crate::app::App;
use crate::app::adds::{ContextPick, FolderRow, Folders};
use crate::port::Port;
use crate::{theme, wrap};

/// Another conversation's context: its list under the filter, or its forms once picked.
pub fn context<P: Port>(f: &mut Frame, area: Rect, app: &App<P>, p: &ContextPick) -> Shown {
    let width = 64;
    let w = super::overlay::content_width(area, width);
    match &p.from {
        None => {
            let rows = app.context_rows(p);
            // Allocated: the dialog's lines, one per conversation (forty at most).
            let mut lines: Vec<(Line<'static>, Option<usize>)> = Vec::new();
            if rows.is_empty() {
                lines.push((Line::styled(context_nothing(), theme::faint()), None));
            }
            for (k, (_, title)) in rows.into_iter().enumerate() {
                let line = Line::styled(wrap::truncate(&title, w), theme::text());
                lines.push((row(line, k == p.sel, w), Some(k)));
            }
            let room = dialog(f, area, width, lines.len() + 2, plus_context());
            field(f, room.area, &p.filter, context_filter());
            (room.rect, list(f, &room, lines, p.sel))
        }
        Some(id) => {
            let title = app.meta(id).map(|m| m.title.as_str()).unwrap_or_default();
            let forms = [
                (context_points(), context_points_body()),
                (context_view(), context_view_body()),
            ];
            // Allocated: the dialog's lines, the conversation's title then two forms.
            let mut lines: Vec<Line<'static>> =
                vec![Line::styled(wrap::truncate(title, w), theme::faint())];
            for (k, (label, body)) in forms.into_iter().enumerate() {
                let line = Line::from(vec![
                    Span::styled(label.to_string(), theme::text()),
                    Span::raw("  "),
                    Span::styled(
                        wrap::truncate(body, w.saturating_sub(wrap::width(label) + 2)),
                        theme::faint(),
                    ),
                ]);
                lines.push(row(line, k == p.sel, w));
            }
            let room = dialog(f, area, width, lines.len(), plus_context());
            super::draw_lines(f.buffer_mut(), room.area, &lines);
            // The forms, on the rows after the title.
            let rows = (0..2)
                .filter(|k| k + 1 < room.area.height as usize)
                .map(|k| (room.area.y + 1 + k as u16, k))
                .collect();
            (room.rect, rows)
        }
    }
}

/// The folders the conversation works in, and what can be done with them.
pub fn folders(f: &mut Frame, area: Rect, d: &Folders) -> Shown {
    let width = 64;
    let w = super::overlay::content_width(area, width);
    // Allocated: the dialog's lines, one per row and its group's name.
    let mut lines: Vec<(Line<'static>, Option<usize>)> = Vec::new();
    let mut recent_said = false;
    for (k, r) in d.rows.iter().enumerate() {
        let line = match r {
            FolderRow::Linked(folder, first) => {
                let mark = if *first { "* " } else { "  " };
                Line::from(vec![
                    Span::styled(mark, theme::accent()),
                    Span::styled(name(folder), theme::text()),
                    Span::raw("  "),
                    Span::styled(
                        wrap::truncate(&folder.display().to_string(), w / 2),
                        theme::faint(),
                    ),
                ])
            }
            FolderRow::Recent(folder) => {
                if !recent_said {
                    recent_said = true;
                    lines.push((Line::styled(folder_recent(), theme::faint()), None));
                }
                Line::from(vec![
                    Span::raw("  "),
                    Span::styled(name(folder), theme::text()),
                    Span::raw("  "),
                    Span::styled(
                        wrap::truncate(&folder.display().to_string(), w / 2),
                        theme::faint(),
                    ),
                ])
            }
            FolderRow::Remove(folder) => Line::styled(
                format!("  {}", folder_remove().replace("{name}", &name(folder))),
                theme::text(),
            ),
        };
        lines.push((row(line, k == d.sel, w), Some(k)));
    }
    // Why the path typed was not taken, under the rows until the next key.
    if let Some(miss) = &d.miss {
        // Copied: the line owns its words for the frame.
        lines.push((Line::styled(miss.clone(), theme::faint()), None));
    }
    let room = dialog(f, area, width, lines.len() + 2, folder_title());
    // A folder's path typed over the rows (the terminal has no folder picker).
    field(f, room.area, &d.input, folder_typed());
    (room.rect, list(f, &room, lines, d.sel))
}
