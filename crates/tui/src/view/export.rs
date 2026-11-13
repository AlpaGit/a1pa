//! The export's dialog (`app::export`): the two formats, the one chosen marked as the mode in
//! force is, the tool steps ticked or not, then copy and save (where the file goes, named).

use alpaa_engine::export::{Format, said};
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::text::{Line, Span};

use super::overlay::{Shown, dialog, row};
use crate::app::{App, ExportDialog, ExportRow};
use crate::port::Port;
use crate::{theme, wrap};

const WIDTH: u16 = 64;

pub fn dialog_of<P: Port>(f: &mut Frame, area: Rect, app: &App<P>, d: &ExportDialog) -> Shown {
    let w = super::overlay::content_width(area, WIDTH);
    // The conversation's title, as the dialog and the file name say it. Owned: a title read
    // once per frame, a few words.
    let title = app
        .current
        .as_deref()
        .and_then(|id| app.meta(id))
        .map(|m| alpaa_engine::words::plain(m.title.trim()))
        .filter(|t| !t.is_empty())
        .unwrap_or_else(|| said::export_untitled().to_string());
    // Where a saved export goes: the folder read when the dialog opened, under the title.
    // Allocated: the path as text, once per frame.
    let file = d.file(&title).display().to_string();
    // Allocated: the dialog's five lines, as every dialog's.
    let lines: Vec<Line<'static>> = crate::app::export::ROWS
        .iter()
        .enumerate()
        .map(|(k, r)| {
            let spans = match r {
                ExportRow::Format(format) => {
                    let mark = if *format == d.format { "* " } else { "  " };
                    let name = match format {
                        Format::Markdown => said::export_markdown(),
                        Format::Json => said::export_json(),
                    };
                    vec![
                        Span::styled(mark, theme::accent()),
                        Span::styled(name, theme::text()),
                    ]
                }
                ExportRow::Steps => vec![
                    Span::styled(if d.steps { "[x] " } else { "[ ] " }, theme::accent()),
                    Span::styled(said::export_steps(), theme::text()),
                ],
                ExportRow::Copy => vec![Span::styled(said::export_copy(), theme::text())],
                ExportRow::Save => vec![
                    Span::styled(said::export_save_here(), theme::text()),
                    Span::raw("  "),
                    Span::styled(
                        wrap::truncate_start(
                            &file,
                            w.saturating_sub(wrap::width(said::export_save_here()) + 2),
                        ),
                        theme::faint(),
                    ),
                ],
            };
            row(Line::from(spans), k == d.sel, w)
        })
        .collect();
    let heading = said::export_title().replace("{title}", &title);
    let room = dialog(f, area, WIDTH, lines.len(), &heading);
    super::draw_lines(f.buffer_mut(), room.area, &lines);
    // Owned: the rows a click picks, as every dialog's.
    let rows = (0..lines.len())
        .filter(|k| *k < room.area.height as usize)
        .map(|k| (room.area.y + k as u16, k))
        .collect();
    (room.rect, rows)
}
