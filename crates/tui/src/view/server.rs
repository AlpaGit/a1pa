//! The server dialog (docs/CONNECTORS.md §1.3): the services, those on this machine marked so,
//! then the server being set up, its address, key and protocol, the keys that move between them.
//! On a screen too short for it all, the line with the keys alone.

use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::text::{Line, Span};

use alpaa_engine::config::Protocol;

use super::overlay::{Shown, dialog as frame, field};
use crate::app::{ServerDialog, ServerField, server_rows};
use crate::{texts, theme, wrap};

/// The dialog, as the services' list or as the server being set up.
pub fn dialog(f: &mut Frame, area: Rect, d: &ServerDialog) -> Shown {
    match &d.form {
        None => services(f, area, d),
        Some(form) => {
            let title = form.preset.map_or(texts::server_custom(), |p| p.name);
            let room = frame(f, area, 60, 6, title);
            let a = room.area;
            let key_label = if form.preset.is_some_and(|p| !p.local) {
                texts::server_key()
            } else {
                texts::server_key_optional()
            };
            let protocol = protocol_line(form.protocol, form.at == ServerField::Protocol);
            if a.height < 6 {
                // Too short for it all: the line with the keys, so what is typed shows.
                let at = Rect::new(a.x, a.y, a.width, 1);
                match form.at {
                    ServerField::Url => field(f, at, &form.url, texts::server_address()),
                    ServerField::Key => field(f, at, &form.key, key_label),
                    ServerField::Protocol => {
                        f.buffer_mut().set_line(a.x, a.y, &protocol, a.width);
                    }
                }
                return (room.rect, Vec::new());
            }
            let mut label = |y: u16, text: &str| {
                let line = Line::from(Span::styled(text.to_string(), theme::faint()));
                f.buffer_mut().set_line(a.x, a.y + y, &line, a.width);
            };
            label(0, texts::server_address());
            label(2, key_label);
            f.buffer_mut().set_line(a.x, a.y + 4, &protocol, a.width);
            let hint = match form.at {
                ServerField::Protocol => texts::server_hint_protocol(),
                _ => texts::server_hint(),
            };
            let hint = Line::from(Span::styled(
                wrap::truncate(hint, a.width as usize),
                theme::faint(),
            ));
            f.buffer_mut().set_line(a.x, a.y + 5, &hint, a.width);
            let url_at = Rect::new(a.x, a.y + 1, a.width, 1);
            let key_at = Rect::new(a.x, a.y + 3, a.width, 1);
            // The field with the keys is drawn last: it holds the cursor.
            if form.at == ServerField::Key {
                field(f, url_at, &form.url, texts::server_address());
                field(f, key_at, &form.key, key_label);
            } else {
                field(f, key_at, &form.key, key_label);
                field(f, url_at, &form.url, texts::server_address());
            }
            (room.rect, Vec::new())
        }
    }
}

/// The protocol's line: its name between the arrows that change it, raised while it has the keys.
fn protocol_line(p: Protocol, on: bool) -> Line<'static> {
    let name = match p {
        Protocol::Chat => texts::protocol_chat(),
        Protocol::Responses => texts::protocol_responses(),
        Protocol::Messages => texts::protocol_messages(),
    };
    let style = if on { theme::text() } else { theme::faint() };
    Line::from(vec![
        Span::styled(format!("{} ", texts::server_protocol()), theme::faint()),
        Span::styled(format!("\u{2039} {name} \u{203a}"), style),
    ])
}

/// The services, one a row; a server on this machine says so.
fn services(f: &mut Frame, area: Rect, d: &ServerDialog) -> Shown {
    let n = server_rows().count();
    let room = frame(f, area, 44, n, texts::server_title());
    let w = room.area.width as usize;
    let lines: Vec<Line<'static>> = server_rows()
        .enumerate()
        .map(|(k, p)| {
            let name = p.map_or(texts::server_custom(), |p| p.name);
            let mut spans = vec![
                Span::raw(" "),
                Span::styled(wrap::truncate(name, w.saturating_sub(2)), theme::text()),
            ];
            if p.is_some_and(|p| p.local) {
                spans.push(Span::styled(
                    format!("  {}", texts::server_local()),
                    theme::faint(),
                ));
            }
            let line = Line::from(spans);
            if k == d.sel {
                super::highlighted(line, w)
            } else {
                line
            }
        })
        .collect();
    // Scrolled so that the highlighted row shows, on a short screen.
    let height = room.area.height as usize;
    let first = d.sel.saturating_sub(height.saturating_sub(1));
    let shown: Vec<Line<'static>> = lines.into_iter().skip(first).take(height).collect();
    super::draw_lines(f.buffer_mut(), room.area, &shown);
    let rows = (0..shown.len())
        .map(|k| (room.area.y + k as u16, first + k))
        .collect();
    (room.rect, rows)
}
