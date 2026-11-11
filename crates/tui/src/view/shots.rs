//! The screens the tests draw, kept as they look: when `A1PA_TUI_SHOTS` names a folder, each
//! screen a test shows is written there as JSON (every cell: its text, colors and attributes,
//! and the cursor), for `tools/tui-shots.ps1` to paint into an image on a dark and a light
//! terminal palette. Nothing is written otherwise. `A1PA_TUI_THEME` picks the theme they are
//! drawn with (`theme::Theme::named`).

use std::cell::RefCell;
use std::fmt::Write as _;

use ratatui::buffer::Buffer;
use ratatui::style::{Color, Modifier};

/// A screen drawn, and its cursor.
type Shot = (Buffer, Option<(u16, u16)>);

thread_local! {
    /// The last screen drawn on this thread.
    static LAST: RefCell<Option<Shot>> = const { RefCell::new(None) };
}

/// The theme the tests draw with.
pub fn theme() -> crate::theme::Theme {
    let name = std::env::var("A1PA_TUI_THEME").unwrap_or_default();
    crate::theme::Theme::named(&name)
}

pub fn keep(buffer: &Buffer, cursor: Option<(u16, u16)>) {
    LAST.with(|l| *l.borrow_mut() = Some((buffer.clone(), cursor)));
}

/// The last screen drawn, written as `name` if shots are asked for.
pub fn save(name: &str) {
    let Ok(dir) = std::env::var("A1PA_TUI_SHOTS") else {
        return;
    };
    if dir.is_empty() {
        return;
    }
    let Some((buf, cursor)) = LAST.with(|l| l.borrow().clone()) else {
        return;
    };
    let file: String = name
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect();
    let path = std::path::Path::new(&dir).join(format!("{file}.json"));
    let _ = std::fs::create_dir_all(&dir);
    let _ = std::fs::write(path, json(&buf, cursor));
}

fn json(buf: &Buffer, cursor: Option<(u16, u16)>) -> String {
    let (w, h) = (buf.area.width, buf.area.height);
    let mut out = format!("{{\"w\":{w},\"h\":{h},\"cursor\":");
    match cursor {
        Some((x, y)) => {
            let _ = write!(out, "[{x},{y}]");
        }
        None => out.push_str("null"),
    }
    out.push_str(",\"rows\":[");
    for y in 0..h {
        if y > 0 {
            out.push(',');
        }
        out.push('[');
        for x in 0..w {
            if x > 0 {
                out.push(',');
            }
            let cell = &buf[(x, y)];
            let _ = write!(
                out,
                "[{},\"{}\",\"{}\",\"{}\"]",
                serde_json::Value::String(cell.symbol().to_string()),
                color(cell.fg),
                color(cell.bg),
                mods(cell.modifier)
            );
        }
        out.push(']');
    }
    out.push_str("]}");
    out
}

/// A color as the painter reads it: "" for the terminal's own, a palette index, or `#rrggbb`.
fn color(c: Color) -> String {
    match c {
        Color::Reset => String::new(),
        Color::Black => "0".into(),
        Color::Red => "1".into(),
        Color::Green => "2".into(),
        Color::Yellow => "3".into(),
        Color::Blue => "4".into(),
        Color::Magenta => "5".into(),
        Color::Cyan => "6".into(),
        Color::Gray => "7".into(),
        Color::DarkGray => "8".into(),
        Color::LightRed => "9".into(),
        Color::LightGreen => "10".into(),
        Color::LightYellow => "11".into(),
        Color::LightBlue => "12".into(),
        Color::LightMagenta => "13".into(),
        Color::LightCyan => "14".into(),
        Color::White => "15".into(),
        Color::Indexed(n) => n.to_string(),
        Color::Rgb(r, g, b) => format!("#{r:02x}{g:02x}{b:02x}"),
    }
}

/// Attributes as letters: bold, dim, italic, underlined, reversed, crossed out.
fn mods(m: Modifier) -> String {
    let mut s = String::new();
    for (flag, letter) in [
        (Modifier::BOLD, 'b'),
        (Modifier::DIM, 'd'),
        (Modifier::ITALIC, 'i'),
        (Modifier::UNDERLINED, 'u'),
        (Modifier::REVERSED, 'r'),
        (Modifier::CROSSED_OUT, 'x'),
    ] {
        if m.contains(flag) {
            s.push(letter);
        }
    }
    s
}
