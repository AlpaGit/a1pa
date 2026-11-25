//! Browser metadata is always read from the PC; no browser process belongs to this view.

use super::overlay::{Shown, dialog};
use crate::app::browser::BrowserDialog;
use crate::{theme, wrap};
use alpaa_engine::browser::said;
use ratatui::{Frame, layout::Rect, text::Line};

pub fn render(f: &mut Frame, area: Rect, state: &BrowserDialog) -> Shown {
    // Allocated once per draw, as the other terminal dialogs' display lines.
    let mut lines = Vec::new();
    // Key instructions wrap as words, so the import action remains readable at minimum width.
    lines.extend(wrap::wrap_plain(
        said::browser_import_keys(),
        theme::faint(),
        usize::from(area.width.saturating_sub(8).min(72)),
        &[],
        &[],
    ));
    // Which browser serves, as the window's panel says it.
    if let Some(serving) = &state.serving {
        lines.extend(wrap::wrap_plain(
            serving,
            theme::faint(),
            usize::from(area.width.saturating_sub(8).min(72)),
            &[],
            &[],
        ));
    }
    if let Some(profiles) = &state.profiles {
        for (at, profile) in profiles.iter().enumerate() {
            // The line keeps this borrowed label only for the current draw.
            lines.push(Line::styled(
                profile.label.as_str(),
                if state.profile_at == at {
                    theme::selected()
                } else {
                    theme::text()
                },
            ));
        }
    }
    if let Some(status) = &state.import_status {
        // Wrapped status owns its draw lines; counts and recovery text must remain readable.
        lines.extend(wrap::wrap_plain(
            status,
            theme::faint(),
            usize::from(area.width.saturating_sub(8).min(72)),
            &[],
            &[],
        ));
    }
    if let Some(progress) = state.installing {
        lines.push(Line::styled(said::installation(progress), theme::faint()));
    }
    match &state.tabs {
        None => lines.push(Line::styled(
            if state.waiting {
                said::browser_loading()
            } else {
                said::browser_unavailable()
            },
            theme::faint(),
        )),
        Some(tabs) if tabs.is_empty() => {
            lines.push(Line::styled(said::browser_empty(), theme::faint()))
        }
        Some(tabs) => {
            for tab in tabs {
                // Owned display line: it joins the browser's title and its current status.
                lines.push(Line::styled(
                    format!("{}: {}", tab.number, tab.title),
                    theme::text(),
                ));
                lines.push(Line::styled(tab.url.clone(), theme::faint()));
                lines.push(Line::styled(
                    if tab.controlled {
                        said::browser_user()
                    } else if tab.loading {
                        said::browser_loading()
                    } else {
                        said::browser_shared()
                    },
                    theme::faint(),
                ));
                lines.push(Line::default());
            }
        }
    }
    let room = dialog(f, area, 76, lines.len(), said::browser_title());
    let top = state
        .top
        .min(lines.len().saturating_sub(usize::from(room.area.height)));
    // The view owns the lines until drawing; borrowed source lines cannot survive this wrapping.
    let visible: Vec<Line<'static>> = lines
        .into_iter()
        .skip(top)
        .take(usize::from(room.area.height))
        .map(|line| {
            Line::styled(
                wrap::truncate(&line.to_string(), room.area.width as usize),
                line.style,
            )
        })
        .collect();
    super::draw_lines(f.buffer_mut(), room.area, &visible);
    (room.rect, Vec::new())
}
