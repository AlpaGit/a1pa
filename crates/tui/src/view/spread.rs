//! Where the context goes, for the conversation shown (item 41): the kinds of call told (a turn,
//! a compaction, a title...), Tab going from one to the next; for the one chosen, its parts in one
//! bar against the model's window (each step its own character, as the agents' time draws its
//! parts, so that the bar reads without its colors), a row a part
//! with its bytes, its tokens in the last call and the average of this run's calls, the
//! skills, the memory's levels and the instruction files a coding agent's CLI loads under their
//! parts, the room left in the model's window, then what the provider counted and the rate the
//! bytes were made tokens at; the arrows scroll what does not fit. The window shows the same over
//! its inspector's lines.

use alpaa_engine::context::said::{self, ORDER, step};
use alpaa_engine::context::{Call, Part, Spread};
use alpaa_engine::tally::said::{bytes, tokens};
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::text::{Line, Span};

use super::overlay::{Shown, content_width, dialog};
use super::time::{MARKS, tone};
use crate::app::App;
use crate::port::Port;
use crate::{theme, wrap};

const WIDTH: u16 = 76;
/// The cells of a figure's column: its longest head ("Dernier appel") and a space either side.
const FIGURE: usize = 15;
/// The cells of the bytes' column ("123,4 Ko" with a space before it).
const BYTES: usize = 10;

pub fn dialog_of<P: Port>(
    f: &mut Frame,
    area: Rect,
    app: &App<P>,
    top: usize,
    call: Call,
) -> Shown {
    let last = app
        .current
        .as_deref()
        .and_then(|id| app.threads.get(id))
        .map(|t| &t.spreads);
    let spread = last.and_then(|l| l.shown(call));
    let kinds = last.map(|l| l.kinds()).unwrap_or_default();
    let cw = content_width(area, WIDTH);
    // Allocated for this drawing, as every dialog's lines are.
    // Escape, which closes it, is said on its frame.
    let mut lines = Vec::new();
    // What the conversation took since it began, once read.
    let used = app
        .used
        .as_ref()
        .filter(|(id, _)| app.current.as_deref() == Some(id.as_str()));
    if let Some((_, t)) = used {
        use alpaa_engine::tally::said;
        let line = said::used(t, crate::texts::dollars);
        lines.extend(wrap::wrap_plain(&line, theme::text(), cw, &[], &[]));
        let parts = said::used_parts(t);
        if !parts.is_empty() {
            lines.extend(wrap::wrap_plain(&parts, theme::faint(), cw, &[], &[]));
        }
        lines.push(Line::raw(""));
    }
    // The kinds told, the one shown standing out, Tab to go to the next.
    if kinds.len() > 1 {
        let shown = spread.map_or(Call::Turn, |s| s.call);
        let mut spans = vec![Span::styled("Tab", theme::key()), Span::raw("  ")];
        for (k, c) in kinds.iter().enumerate() {
            if k > 0 {
                spans.push(Span::raw("  "));
            }
            let style = if *c == shown {
                theme::strong()
            } else {
                theme::faint()
            };
            spans.push(Span::styled(said::call(*c), style));
        }
        lines.push(Line::from(spans));
        lines.push(Line::raw(""));
    }
    if let Some(s) = spread {
        lines.push(bar(s, cw));
        lines.push(Line::raw(""));
    }
    let heads = lines.len();
    match spread {
        Some(s) => lines.extend(rows(s, cw)),
        None => lines.extend(wrap::wrap_plain(
            said::nothing(),
            theme::faint(),
            cw,
            &[],
            &[],
        )),
    }
    let room = dialog(f, area, WIDTH, lines.len(), said::title());
    let rows = room.area.height as usize;
    // The kinds and the columns' heads stay on top while the rows under them scroll.
    let pinned = heads + usize::from(spread.is_some());
    if lines.len() > rows && rows > 1 + pinned {
        let top = top.min(lines.len() - (rows - 1));
        lines.drain(pinned..pinned + top);
        let more = lines.len() > rows - 1;
        lines.truncate(rows - 1);
        // Below or above, the keys that scroll the rest into view.
        let hint = if more { "↓" } else { "↑" };
        // Allocated: the hint's line, drawn once the dialog has its room.
        lines.push(Line::from(vec![
            Span::styled(hint, theme::key()),
            Span::styled(format!("  {}", crate::texts::spread_more()), theme::faint()),
        ]));
    }
    super::draw_lines(f.buffer_mut(), room.area, &lines);
    (room.rect, Vec::new())
}

/// The rows for `s`, `cw` cells wide: the columns' heads, a row a part and its details, the
/// room left, then what was counted.
pub fn rows(s: &Spread, cw: usize) -> Vec<Line<'static>> {
    let average = |p: Part| {
        s.average
            .iter()
            .find(|a| a.part == p)
            .map_or(0, |a| a.tokens)
    };
    // No average yet (a first call not counted): its column says nothing.
    let averaged = !s.average.is_empty();
    // Allocated for this drawing: a line a part and its details.
    let mut out = vec![row(
        "",
        [said::bytes_head(), said::last(s.call), said::on_average()],
        theme::faint(),
        cw,
    )];
    for p in ORDER {
        let (last, avg) = (s.tokens_of(p), average(p));
        if last == 0 && avg == 0 {
            continue;
        }
        let b = s.bytes_of(p);
        // Allocated: the row's figures, made where they are drawn (an empty cell allocates none).
        let size = if b > 0 { bytes(b) } else { String::new() };
        let avg = if averaged { tokens(avg) } else { String::new() };
        out.push(row(
            said::part(p),
            [size.as_str(), tokens(last).as_str(), avg.as_str()],
            theme::text(),
            cw,
        ));
        if p == Part::Skills {
            for k in &s.skills {
                // Allocated: the row's label, drawn where it is made.
                let name = format!("  {}", said::skill(k));
                let (b, t) = (bytes(k.bytes), tokens(k.tokens));
                out.push(row(&name, [&b, &t, ""], theme::faint(), cw));
            }
        }
        if p == Part::Memory {
            for l in &s.levels {
                // Allocated: the row's label, drawn where it is made.
                let name = format!("  {}", said::level_name(l.level));
                let (b, t) = (bytes(l.bytes), tokens(l.tokens));
                out.push(row(&name, [&b, &t, ""], theme::faint(), cw));
            }
        }
        if p == Part::Instructions {
            for f in &s.instructions {
                let room = cw.saturating_sub(2 * FIGURE + BYTES + 4);
                let named = said::file(&f.path.display().to_string(), f.tokens, s);
                // Allocated: the row's label, its start cut where it does not fit.
                let name = format!("  {}", wrap::truncate_start(&named, room));
                let (b, t) = (bytes(f.bytes), tokens(f.tokens));
                out.push(row(&name, [&b, &t, ""], theme::faint(), cw));
            }
        }
    }
    let used = said::used(s);
    if s.window > used {
        let free = tokens(s.window - used);
        out.push(row(said::free(), ["", &free, ""], theme::faint(), cw));
    }
    out.push(Line::raw(""));
    out.extend(wrap::wrap_plain(
        &said::under(s),
        theme::faint(),
        cw,
        &[],
        &[],
    ));
    out
}

/// The parts against the window, `cw` columns: the track is the window (or what was counted, or
/// weighed, when more), each part as wide as its share of it and one column at least, the room
/// left drawn faint.
fn bar(s: &Spread, cw: usize) -> Line<'static> {
    let shown: Vec<(Part, u64)> = ORDER
        .into_iter()
        .map(|p| (p, s.tokens_of(p)))
        .filter(|(_, n)| *n > 0)
        .collect();
    let weighed: u64 = shown.iter().map(|(_, n)| n).sum();
    let whole = s.window.max(said::used(s)).max(weighed).max(1);
    let filled = ((weighed as f64 / whole as f64 * cw as f64).round() as usize)
        .clamp(shown.len().min(cw), cw);
    // Allocated for this drawing: a span a part, and the track's.
    let mut spans = Vec::with_capacity(shown.len() + 1);
    let mut left = filled;
    for (k, (p, n)) in shown.iter().enumerate() {
        if left == 0 {
            break;
        }
        let rest = shown.len() - k - 1;
        let share = (*n as f64 / weighed.max(1) as f64 * filled as f64).round() as usize;
        // One column each for those after it; the last takes what is left.
        let cols = if rest == 0 {
            left
        } else {
            share.clamp(1, left.saturating_sub(rest).max(1))
        };
        left = left.saturating_sub(cols);
        let i = step(*p);
        spans.push(Span::styled(MARKS[i].repeat(cols), tone(i)));
    }
    let room = cw.saturating_sub(filled);
    if room > 0 {
        spans.push(Span::styled("\u{2500}".repeat(room), theme::faint()));
    }
    Line::from(spans)
}

/// A row: its name, cut to what is left, then its bytes and two figures right-aligned in their
/// columns.
fn row(
    name: &str,
    [size, last, avg]: [&str; 3],
    style: ratatui::style::Style,
    cw: usize,
) -> Line<'static> {
    let room = cw.saturating_sub(2 * FIGURE + BYTES);
    let name = wrap::truncate(name, room);
    let fill = room.saturating_sub(wrap::width(&name));
    // Allocated: the row's text and its figures, owned by the line.
    Line::from(vec![
        Span::styled(name, style),
        Span::raw(" ".repeat(fill)),
        Span::styled(format!(" {size:>w$}", w = BYTES - 1), theme::faint()),
        Span::styled(format!(" {last:>w$}", w = FIGURE - 1), style),
        Span::styled(format!(" {avg:>w$}", w = FIGURE - 1), theme::faint()),
    ])
}
