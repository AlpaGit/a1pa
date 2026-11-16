//! App desktop metadata stays readable in terminals with no image protocol.
use super::overlay::{Shown, dialog};
use crate::{
    app::{App, Overlay, bench::Writes},
    port::Port,
    theme, wrap,
};
use alpaa_engine::bench::said;
use ratatui::{Frame, layout::Rect, text::Line};

pub fn render<P: Port>(f: &mut Frame, area: Rect, app: &App<P>) -> Shown {
    let Some(Overlay::Bench(state)) = &app.overlay else {
        return (Rect::default(), Vec::new());
    };
    // This frame owns its display lines; metadata itself stays borrowed.
    let mut lines = Vec::new();
    let width = usize::from(area.width.saturating_sub(8).min(70));
    for text in [said::terminal_view(), said::compatibility()] {
        lines.extend(wrap::wrap_plain(text, theme::faint(), width, &[], &[]));
    }
    lines.push(Line::default());
    if let Some(error) = &app.bench.error {
        lines.extend(wrap::wrap_plain(error, theme::alert(), width, &[], &[]));
    }
    if app.bench.windows.is_empty() {
        lines.push(Line::styled(
            if app.bench.pending {
                said::loading()
            } else if !app.bench.available {
                said::unavailable()
            } else {
                said::empty()
            },
            theme::faint(),
        ));
    }
    let mut selected = 0;
    for window in &app.bench.windows {
        let current = state.selected == Some(window.id);
        if current {
            selected = lines.len();
        }
        // A display row joins its capture dimensions once per draw.
        let title = format!(
            "{} ({}, {})",
            if window.title.is_empty() {
                said::untitled()
            } else {
                &window.title
            },
            window.width,
            window.height
        );
        lines.push(Line::styled(
            wrap::truncate(&title, width),
            if current {
                theme::selected()
            } else {
                theme::text()
            },
        ));
        if window.waiting {
            lines.push(Line::styled(said::waiting(), theme::faint()));
        }
    }
    lines.push(Line::default());
    match &state.field {
        Some((writes, field)) => {
            let label = match writes {
                Writes::Text => said::text(),
                Writes::Key => said::key(),
                Writes::Click => said::coordinates(),
            };
            lines.extend(wrap::wrap_plain(label, theme::text(), width, &[], &[]));
            selected = lines.len();
            lines.push(Line::styled(
                wrap::truncate(&field.text, width),
                theme::selected(),
            ));
            lines.extend(wrap::wrap_plain(
                said::enter_sends(),
                theme::faint(),
                width,
                &[],
                &[],
            ));
        }
        None => lines.extend(wrap::wrap_plain(
            said::terminal_hint(),
            theme::faint(),
            width,
            &[],
            &[],
        )),
    }
    let room = dialog(f, area, 76, lines.len(), said::title());
    let top = selected
        .saturating_add(3)
        .saturating_sub(usize::from(room.area.height));
    // Draw only the visible rows, retaining the selected field near the bottom on small screens.
    let visible: Vec<_> = lines
        .into_iter()
        .skip(top)
        .take(usize::from(room.area.height))
        .collect();
    super::draw_lines(f.buffer_mut(), room.area, &visible);
    (room.rect, Vec::new())
}
