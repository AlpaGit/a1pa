//! "Connect a phone" (docs/MOBILE.md §4): the pairing's QR code in blocks, a cell holding two
//! modules one above the other so they stay square (the blocks are functional characters, not
//! decoration); the sentence under it; the card of a phone waiting for the user's answer in its
//! place. A terminal too small for the whole code says the size it needs: a code cut is no code.

use alpaa_engine::phone::{PairingView, Qr, said};
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Color, Style};
use ratatui::text::{Line, Span};

use super::overlay::{Shown, content_width, dialog as frame};
use crate::app::{App, PhoneDialog};
use crate::port::Port;
use crate::{theme, wrap};

/// Modules of light margin around the code (cameras want one; the terminal's cells are few).
const QUIET: usize = 2;
/// The dialog's width when no code shows.
const WIDTH: u16 = 64;

/// The code's light and dark: the theme's text and background, the lighter one as the light
/// (cameras read dark on light most surely); white and black on a terminal's named colors.
fn tile() -> (Color, Color) {
    let t = theme::current();
    let lum = |c: Color| match c {
        Color::Rgb(r, g, b) => Some(u32::from(r) * 299 + u32::from(g) * 587 + u32::from(b) * 114),
        _ => None,
    };
    match (t.text, t.bg) {
        (Some(a), Some(b)) => match (lum(a), lum(b)) {
            (Some(la), Some(lb)) if la >= lb => (a, b),
            (Some(_), Some(_)) => (b, a),
            _ => (Color::White, Color::Black),
        },
        _ => (Color::White, Color::Black),
    }
}

/// The code's rows, two modules per cell, its margin included.
pub fn blocks(qr: &Qr) -> Vec<String> {
    let side = (qr.size + 2 * QUIET) as isize;
    let q = QUIET as isize;
    // One row of text per two rows of modules, for this drawing.
    (0..side)
        .step_by(2)
        .map(|y| {
            (0..side)
                .map(|x| match (qr.at(x - q, y - q), qr.at(x - q, y + 1 - q)) {
                    (true, true) => '\u{2588}',
                    (true, false) => '\u{2580}',
                    (false, true) => '\u{2584}',
                    (false, false) => ' ',
                })
                .collect()
        })
        .collect()
}

pub fn dialog<P: Port>(f: &mut Frame, area: Rect, app: &App<P>, d: &PhoneDialog) -> Shown {
    let title = said::connect_phone();
    let now = app.now;
    if let Some(asking) = &d.view.asking {
        return card(f, area, d, asking, app.phone_ready(now));
    }
    let v: &PairingView = &d.view;
    let note = if v.paired {
        said::phone_paired()
    } else if v.no_network {
        said::phone_no_network()
    } else if d.qr.is_none() {
        said::phone_preparing()
    } else {
        said::phone_scan()
    };
    let Some(qr) = d.qr.as_ref().filter(|_| !v.paired) else {
        let cw = content_width(area, WIDTH);
        // The sentence cut to the dialog's width, for this drawing.
        let lines = wrap::wrap_plain(note, theme::text(), cw, &[], &[]);
        let room = frame(f, area, WIDTH, lines.len(), title);
        super::draw_lines(f.buffer_mut(), room.area, &lines);
        return (room.rect, Vec::new());
    };
    let rows = blocks(qr);
    let cols = qr.size + 2 * QUIET;
    let width = (cols as u16 + 8).max(WIDTH);
    let cw = content_width(area, width);
    let text = wrap::wrap_plain(note, theme::faint(), cw, &[], &[]);
    let needed = rows.len() + 1 + text.len();
    // The frame takes five rows besides its content.
    if cw < cols || (area.height as usize) < needed + 5 {
        let say = said::phone_too_small()
            .replace("{w}", &(width + 2).to_string())
            .replace("{h}", &(needed + 6).to_string());
        let small = content_width(area, WIDTH);
        let lines = wrap::wrap_plain(&say, theme::text(), small, &[], &[]);
        let room = frame(f, area, WIDTH, lines.len(), title);
        super::draw_lines(f.buffer_mut(), room.area, &lines);
        return (room.rect, Vec::new());
    }
    let room = frame(f, area, width, needed, title);
    let (light, dark) = tile();
    let style = Style::new().fg(dark).bg(light);
    let left = room.area.width.saturating_sub(cols as u16) / 2;
    // The rows as lines, centered, then the sentence (allocated for this drawing).
    let mut lines: Vec<Line<'static>> = rows
        .into_iter()
        .map(|r| {
            Line::from(vec![
                Span::raw(" ".repeat(left as usize)),
                Span::styled(r, style),
            ])
        })
        .collect();
    lines.push(Line::raw(""));
    lines.extend(text);
    super::draw_lines(f.buffer_mut(), room.area, &lines);
    (room.rect, Vec::new())
}

/// "A phone wants to connect": its name, then Refuse and Accept, the highlighted one answered by
/// Enter once the card has been there a moment and the user paused.
fn card(
    f: &mut Frame,
    area: Rect,
    d: &PhoneDialog,
    asking: &alpaa_engine::phone::AskingPhone,
    ready: bool,
) -> Shown {
    let cw = content_width(area, WIDTH);
    let name = asking
        .name
        .as_deref()
        .filter(|n| !n.is_empty())
        .unwrap_or(said::phone_asking_unnamed());
    let choice = |label: &str, on: bool| {
        // A label between two cells of air, for this drawing.
        let text = format!(" {label} ");
        // Until Enter takes it, the highlighted answer stays a step quieter.
        match (on, ready) {
            (true, true) => Span::styled(text, theme::chosen()),
            (true, false) => Span::styled(text, theme::element()),
            (false, _) => Span::styled(text, theme::text()),
        }
    };
    // The card's lines, for this drawing; the name cut to the dialog's width.
    let lines: Vec<Line<'static>> = vec![
        Line::styled(said::phone_asking_title(), theme::strong()),
        Line::styled(wrap::truncate(name, cw), theme::faint()),
        Line::raw(""),
        Line::from(vec![
            choice(said::phone_refuse(), !d.accept),
            Span::raw("  "),
            choice(said::phone_accept(), d.accept),
        ]),
    ];
    let room = frame(f, area, WIDTH, lines.len(), said::connect_phone());
    super::draw_lines(f.buffer_mut(), room.area, &lines);
    (room.rect, Vec::new())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_modules_go_in_a_cell_with_a_light_margin_around() {
        let qr = Qr::encode("http://192.168.1.20:24567/#v=1").unwrap();
        let rows = blocks(&qr);
        let side = qr.size + 2 * QUIET;
        assert_eq!(
            rows.len(),
            side.div_ceil(2),
            "square modules: half as many rows"
        );
        assert!(rows.iter().all(|r| r.chars().count() == side));
        assert!(rows[0].chars().all(|c| c == ' '), "the margin, light");
        // The finder pattern's corner: two dark modules one above the other, a full block.
        assert_eq!(rows[1].chars().nth(QUIET), Some('\u{2588}'));
    }
}
