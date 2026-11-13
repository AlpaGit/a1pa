//! The MCP servers' dialog: what they are for, the conversation whose folders were read, a file
//! that does not read, then each server (its name, where it was set up and its state), the row
//! the keys move highlighted; under them, how the highlighted one is reached, and the keys. A
//! list longer than the screen scrolls with the highlighted row: the head and the keys stay.

use alpaa_engine::user_mcp::{State, said};
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::text::{Line, Span};

use super::highlighted;
use super::overlay::{Shown, content_width, dialog};
use crate::app::{App, McpDialog};
use crate::port::Port;
use crate::{texts, theme, wrap};

const WIDTH: u16 = 76;

/// Rows a dialog spends around its lines: its title and margins.
const CHROME: usize = 4;

pub fn mcp<P: Port>(f: &mut Frame, area: Rect, app: &App<P>, d: &McpDialog) -> Shown {
    let cw = content_width(area, WIDTH);
    // The head, the rows and the foot, apart: the rows scroll between the two. Allocated for
    // this drawing, as every dialog's lines are.
    let mut head: Vec<Line<'static>> = Vec::new();
    let mut rows: Vec<Line<'static>> = Vec::new();
    let mut foot: Vec<Line<'static>> = Vec::new();
    let quiet = |out: &mut Vec<Line<'static>>, text: &str| {
        out.extend(wrap::wrap_plain(text, theme::faint(), cw, &[], &[]));
    };
    quiet(&mut head, said::mcp_body());
    let list = app.mcp.as_ref();
    let of = list
        .and_then(|l| l.of.as_deref())
        .and_then(|id| app.meta(id))
        .filter(|m| !m.folders.is_empty());
    if let Some(m) = of {
        quiet(&mut head, &said::of(Some(&m.title)));
    }
    for file in list.map(|l| l.unread.as_slice()).unwrap_or_default() {
        // Allocated: the line's words, once per drawing.
        quiet(&mut head, &said::mcp_unread_file().replace("{file}", file));
    }
    head.push(Line::raw(""));
    let servers = list.map(|l| l.servers.as_slice()).unwrap_or_default();
    match list {
        None => quiet(&mut rows, said::mcp_reading()),
        Some(_) if servers.is_empty() => quiet(&mut rows, said::mcp_none()),
        Some(_) => {}
    }
    let name_w = servers
        .iter()
        .map(|s| wrap::width(&s.name))
        .max()
        .unwrap_or(0)
        + 2;
    for (k, s) in servers.iter().enumerate() {
        let said = wrap::truncate(&said::line(s), cw.saturating_sub(2 + name_w));
        let style = match s.state {
            State::Off | State::Unread => theme::faint(),
            _ => theme::text(),
        };
        // Allocated: the row's spans (its name copied, its padding), a few per drawing.
        let line = Line::from(vec![
            Span::raw("  "),
            Span::styled(s.name.clone(), theme::text()),
            Span::raw(" ".repeat(name_w.saturating_sub(wrap::width(&s.name)))),
            Span::styled(said, style),
        ]);
        rows.push(match k == d.sel {
            true => highlighted(line, cw),
            false => line,
        });
    }
    let chosen = servers.get(d.sel);
    if let Some(s) = chosen.filter(|s| !s.how.is_empty()) {
        foot.push(Line::raw(""));
        foot.push(Line::styled(
            wrap::truncate_start(&s.how, cw),
            theme::faint(),
        ));
    }
    foot.push(Line::raw(""));
    let switch = match chosen.map(|s| s.state) {
        Some(State::Off) => Some(texts::mcp_on_key()),
        Some(_) => Some(texts::mcp_off_key()),
        None => None,
    };
    // Escape is said at the dialog's head.
    let keys: Vec<(&str, &str)> = switch
        .map(|s| (texts::key_enter(), s))
        .into_iter()
        .collect();
    if !keys.is_empty() {
        foot.push(Line::from(super::hints(&keys)));
    }
    // The rows that fit between the head and the foot, the highlighted one among them.
    let room = usize::from(area.height)
        .saturating_sub(CHROME + head.len() + foot.len())
        .max(1);
    let first = match servers.is_empty() {
        true => 0,
        false => (d.sel + 1)
            .saturating_sub(room)
            .min(rows.len().saturating_sub(room)),
    };
    let shown_rows = rows.len().min(room);
    // Every line drawn, with the row it chooses (None: a note).
    let lines: Vec<(Option<usize>, Line<'static>)> = head
        .into_iter()
        .map(|l| (None, l))
        .chain(
            rows.into_iter()
                .enumerate()
                .skip(first)
                .take(shown_rows)
                .map(|(k, l)| ((!servers.is_empty()).then_some(k), l)),
        )
        .chain(foot.into_iter().map(|l| (None, l)))
        .collect();
    let room = dialog(f, area, WIDTH, lines.len(), said::mcp_title());
    // Cloned: the frame draws its own copy of the lines, as every dialog's.
    let drawn: Vec<Line<'static>> = lines.iter().map(|(_, l)| l.clone()).collect();
    super::draw_lines(f.buffer_mut(), room.area, &drawn);
    let shown = lines
        .iter()
        .take(room.area.height as usize)
        .enumerate()
        .filter_map(|(y, (k, _))| k.map(|k| (room.area.y + y as u16, k)))
        .collect();
    (room.rect, shown)
}
