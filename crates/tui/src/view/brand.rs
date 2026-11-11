//! a1pa's mark, drawn with half blocks (three rows, the "1" in the signature color), and the
//! empty states that carry it: what to do next, in a sentence (AGENTS.md §3). With no connector,
//! the account CLIs on the machine: each one's state, then the palette's action that adds it,
//! or the command that installs it.

use alpaa_engine::detect::{Cli, Found, KINDS, install_command};

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::text::{Line, Span};

use crate::{texts, theme, wrap};

/// The mark, row by row: "a", "1", "p", "a", a cell apart.
const MARK: [[&str; 4]; 3] = [
    ["▄▄▄ ", "▄█ ", "▄▄▄▄", "▄▄▄ "],
    ["▄▄▄█", " █ ", "█▄▄█", "▄▄▄█"],
    ["█▄▄█", "▄█▄", "█   ", "█▄▄█"],
];

/// The mark's lines.
pub fn mark() -> Vec<Line<'static>> {
    MARK.iter()
        .map(|row| {
            let mut spans = Vec::new();
            for (k, glyph) in row.iter().enumerate() {
                if k > 0 {
                    spans.push(Span::raw(" "));
                }
                let style = if k == 1 {
                    theme::signature()
                } else {
                    theme::text()
                };
                spans.push(Span::styled(glyph.to_string(), style));
            }
            Line::from(spans)
        })
        .collect()
}

/// The name in a line of text, the "1" in the signature color.
pub fn name() -> Line<'static> {
    Line::from(vec![
        Span::styled("a", theme::strong()),
        Span::styled("1", theme::signature().patch(theme::strong())),
        Span::styled("pa", theme::strong()),
    ])
}

/// A conversation with nothing in it yet: the mark when there is room, then what to do; with no
/// connector, the CLIs `found` (None: still looked for).
pub fn empty_state(buf: &mut Buffer, area: Rect, no_connector: bool, found: Option<&[Cli]>) {
    let (title, body) = if no_connector {
        (texts::no_connector_title(), texts::no_connector_body())
    } else {
        (texts::empty_title(), texts::empty_body())
    };
    let w = (area.width as usize).min(64);
    let mut text = vec![
        Line::styled(title.to_string(), theme::strong()),
        Line::default(),
    ];
    text.extend(wrap::wrap_plain(body, theme::faint(), w, &[], &[]));
    if no_connector {
        text.extend(found_lines(found, w));
    }
    let mut lines = Vec::new();
    if area.height as usize >= text.len() + 6 {
        lines.extend(mark());
        lines.push(Line::default());
        lines.push(Line::default());
    }
    lines.extend(text);
    centered(buf, area, lines);
}

/// Each account CLI, as found: its state, then the palette's action or the install command, in
/// the place the answer takes while it is looked for (nothing moves when it comes).
fn found_lines(found: Option<&[Cli]>, w: usize) -> Vec<Line<'static>> {
    let mut out = Vec::new();
    for kind in KINDS {
        let cli = texts::cli_name(kind);
        out.push(Line::default());
        let state = found.and_then(|f| f.iter().find(|c| c.kind == kind));
        let Some(state) = state else {
            out.push(Line::styled(
                texts::found_looking().replace("{cli}", cli),
                theme::faint(),
            ));
            out.push(Line::default());
            continue;
        };
        let said = match state.found {
            Found::SignedIn => texts::found_signed_in(),
            Found::SignedOut => texts::found_signed_out(),
            Found::Missing => texts::found_missing(),
        };
        out.extend(wrap::wrap_plain(
            &said.replace("{cli}", cli),
            theme::text(),
            w,
            &[],
            &[],
        ));
        let then = match state.found {
            Found::SignedIn => texts::action_use_account(),
            Found::SignedOut => texts::action_sign_in_cli(),
            Found::Missing => {
                // Wrapped, never cut: it is copied from the screen.
                if let Some(command) = install_command(kind) {
                    out.extend(wrap::wrap_plain(command, theme::inline_code(), w, &[], &[]));
                }
                continue;
            }
        };
        out.push(Line::from(crate::view::hint(
            "Ctrl+K",
            &then.replace("{cli}", cli),
        )));
    }
    out
}

/// `lines` in the middle of `area`, each one centered.
pub fn centered(buf: &mut Buffer, area: Rect, lines: Vec<Line<'static>>) {
    let h = lines.len() as u16;
    let y = area.y + area.height.saturating_sub(h) / 2;
    for (k, line) in lines.iter().enumerate() {
        let lw = line.width() as u16;
        let x = area.x + area.width.saturating_sub(lw) / 2;
        if y + (k as u16) < area.y + area.height {
            buf.set_line(x, y + k as u16, line, area.width);
        }
    }
}
