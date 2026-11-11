//! "Import conversations" drawn (`app::imports`): the filter, a row per conversation (its box,
//! its name and what importing it would do, its date and source against the right edge), then
//! what is under way and the keys.

use alpaa_engine::import::State;
use alpaa_engine::import::said as w;
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::text::{Line, Span};

use super::overlay::{Room, Shown, dialog, field, list, row};
use super::spans_width;
use crate::app::ImportPick;
use crate::{theme, wrap};

pub fn dialog_of(f: &mut Frame, area: Rect, p: &ImportPick) -> Shown {
    let width = 92;
    let wd = super::overlay::content_width(area, width);
    let l = &p.listing;
    let shown = &p.shown;
    let cursor = p.sel();
    // Allocated: the dialog's lines, one per row that can show around the cursor (drawn once per
    // frame; the list may hold thousands).
    let mut lines: Vec<(Line<'static>, Option<usize>)> = Vec::new();
    let instead = if !l.scanned || (l.rows.is_empty() && !l.done) {
        Some(w::pick_reading())
    } else if l.rows.is_empty() {
        Some(w::pick_none())
    } else if shown.is_empty() {
        Some(w::pick_no_match())
    } else {
        None
    };
    if let Some(text) = instead {
        for line in wrap::wrap_plain(text, theme::faint(), wd, &[], &[]) {
            lines.push((line, None));
        }
    }
    // The rows that can show: as many above the cursor as the screen is high, and as many below.
    let reach = area.height as usize;
    let first = cursor.saturating_sub(reach);
    let last = (cursor + reach).min(shown.len());
    for (at, &k) in shown[first..last].iter().enumerate() {
        let at = first + at;
        let r = &l.rows[k];
        let ticked = p.ticked.contains(&r.key);
        let pickable = r.pickable();
        let sel = at == cursor;
        let mark = if ticked { "[x] " } else { "[ ] " };
        let mark_style = match (sel, ticked, pickable) {
            (true, _, _) => theme::text(),
            (false, true, _) => theme::accent(),
            (false, false, true) => theme::text(),
            (false, false, false) => theme::faint(),
        };
        // Allocated: the row's words, once per frame.
        let mut right = vec![Span::styled(
            format!("{}  {}", w::when(r.last.unwrap_or(r.when)), w::about(r)),
            theme::faint(),
        )];
        let state = w::state(r).map(|s| format!("  {s}")).unwrap_or_default();
        let room = wd.saturating_sub(4 + wrap::width(&state) + 2 + spans_width(&right));
        // Too narrow for its date and source beside it: the name and the state only.
        if room < 12 {
            right.clear();
        }
        let room = wd.saturating_sub(4 + wrap::width(&state) + 2 + spans_width(&right));
        let title = if r.read || r.title.is_some() {
            wrap::truncate(w::title(r), room)
        } else {
            "…".to_string()
        };
        let title_style = if pickable {
            theme::text()
        } else {
            theme::faint()
        };
        let state_style = match r.state {
            State::New | State::Grown(..) => theme::text(),
            _ => theme::faint(),
        };
        let mut left = vec![
            Span::styled(mark, mark_style),
            Span::styled(title, title_style),
            Span::styled(state, state_style),
        ];
        let lw = spans_width(&left);
        let rw = spans_width(&right);
        if rw > 0 && lw + 2 + rw <= wd {
            left.push(Span::raw(" ".repeat(wd - lw - rw)));
            left.extend(right);
        }
        lines.push((row(Line::from(left), sel, wd), Some(at)));
    }
    // Under the rows: what is under way, or how the last file added stands; then the keys.
    let status = status(p);
    let keys = match (p.asked.is_some(), p.typed_name()) {
        (true, _) => String::new(),
        (false, Some(name)) => w::pick_add_typed().replace("{name}", name),
        // No row to tick or import: no keys to tell.
        (false, None) if shown.is_empty() => String::new(),
        (false, None) => w::pick_keys().replace(
            "{action}",
            &w::import_button(p.ticked.len(), p.cursor_row()),
        ),
    };
    let all = lines.len() - (last - first) + shown.len();
    let room = dialog(f, area, width, all + 5, w::pick_title());
    field(f, room.area, &p.filter, w::pick_filter());
    // The rows above the two lines kept at the bottom.
    let rows = Room {
        area: Rect {
            height: room.area.height.saturating_sub(3),
            ..room.area
        },
        rect: room.rect,
    };
    let clicked = list(f, &rows, lines, cursor);
    let foot_y = room.area.y + room.area.height.saturating_sub(2);
    let foot = [
        status.unwrap_or_else(|| Line::styled(w::pick_typed_hint(), theme::faint())),
        Line::styled(keys, theme::faint()),
    ];
    for (j, line) in foot.iter().enumerate() {
        f.buffer_mut()
            .set_line(room.area.x, foot_y + j as u16, line, room.area.width);
    }
    (room.rect, clicked)
}

/// The line of what is under way: the import asked, how the last one asked here ended, the last
/// file added.
fn status(p: &ImportPick) -> Option<Line<'static>> {
    let l = &p.listing;
    if p.asked.is_some() {
        let said = match &l.importing {
            Some(i) if i.waiting => w::pick_waiting().to_string(),
            Some(i) if i.total > 1 => w::pick_importing_of()
                .replace("{done}", &i.done.to_string())
                .replace("{total}", &i.total.to_string()),
            _ => w::pick_importing().to_string(),
        };
        return Some(Line::styled(said, theme::text()));
    }
    if let Some((said, bad)) = &p.said {
        let style = if *bad { theme::alert() } else { theme::faint() };
        // Copied: the line drawn this frame.
        return Some(Line::styled(said.clone(), style));
    }
    let (path, shelf) = l.exports.last()?;
    let style = match shelf {
        alpaa_engine::import::Shelf::Failed(_) => theme::alert(),
        _ => theme::faint(),
    };
    Some(Line::styled(w::shelf(path, shelf), style))
}
