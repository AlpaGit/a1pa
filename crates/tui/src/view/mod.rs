//! The screen, drawn from the state (AGENTS.md §3: calm first). At rest it shows three things:
//! the list of conversations (a surface beside the thread when the terminal is wide enough), the
//! conversation, the composer. Lines are few: what matters rises on a surface with a bar at its
//! left (the composer, a message of the user's, a card), the rest is separated by space and
//! weight. What floats (the palette, the model picker, the keys) sits in the upper part of the
//! screen, over what it covers.

mod adds;
mod agent_modes;
mod agent_thread;
mod bench;
mod bottom;
mod brand;
mod browser;
mod cards;
mod decisions;
mod dialogs;
mod export;
mod fresh;
mod goal;
mod goto;
mod imports;
pub mod inline;
mod instance;
mod jobs;
mod link_list;
mod links;
mod list;
mod machine;
mod mcp;
mod overlay;
mod panel;
mod phone;
mod presets;
mod providers;
mod ready;
mod recall;
mod redirects;
mod registry;
mod reviews;
mod scripts;
mod server;
mod settings;
mod shells;
mod side;
mod skills;
mod spread;
mod status;
mod steps;
mod subagent_limits;
mod switch;
mod tasks;
mod thread;
mod time;
mod todos;
mod track;
mod unfinished;
mod usage;
mod waiting;
mod worklists;

use ratatui::Frame;
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};

pub use thread::Cache;

use crate::app::{App, Focus};
use crate::port::Port;
use crate::{theme, wrap};

/// From this width, the list shows beside the thread.
const WIDE: u16 = 100;
/// The reading column, at most (AGENTS.md §4: a column of ~720 to 760 px).
const READING: u16 = 92;
/// The bar at a surface's left, and the room before its text.
pub(crate) const BAR: &str = "┃";
pub(crate) const INSET: usize = 3;

pub fn render<P: Port>(f: &mut Frame, app: &mut App<P>, cache: &mut Cache) {
    let area = f.area();
    // The theme's own background, if it paints one (else the terminal's shows).
    f.buffer_mut()
        .set_style(area, theme::background().patch(theme::text()));
    if area.width < 20 || area.height < 6 {
        return;
    }
    let wide = area.width >= WIDE;
    let list_beside = wide && app.list_shown;
    let list_alone = !wide && app.focus == Focus::List;
    let (list_area, main) = if list_beside {
        let w = (area.width * 2 / 7).clamp(28, 38);
        (
            Some(Rect::new(area.x, area.y, w, area.height)),
            Rect::new(area.x + w + 2, area.y, area.width - w - 2, area.height),
        )
    } else if list_alone {
        (Some(area), Rect::default())
    } else {
        (None, area)
    };
    app.areas.list = list_area.unwrap_or_default();
    app.areas.rows.clear();
    app.areas.answers.clear();
    // Only the links drawn in this frame open (a screen without a thread draws none), and only a
    // thread drawn takes a selection.
    app.areas.links.clear();
    app.areas.thread_links.clear();
    app.areas.thread = Rect::default();
    app.areas.selection_shown = false;
    if let Some(r) = list_area {
        list::render(f.buffer_mut(), r, app);
    }
    if main.width > 0 {
        let column_w = main.width.saturating_sub(4).min(READING);
        let column = Rect::new(
            main.x + (main.width - column_w) / 2,
            main.y,
            column_w,
            main.height,
        );
        main_column(f, column, app, cache, !list_beside);
    }
    overlay::render(f, area, app);
}

/// The conversation, and under it the composer.
fn main_column<P: Port>(
    f: &mut Frame,
    col: Rect,
    app: &mut App<P>,
    cache: &mut Cache,
    titled: bool,
) {
    let bottom = bottom::Bottom::measure(app, col.width as usize, col.height);
    let top = col.y + 1;
    let mut y = top;
    if titled && let Some(meta) = app.current.as_ref().and_then(|id| app.meta(id)) {
        let title = wrap::truncate(&crate::items::title(meta), col.width as usize);
        let line = Line::styled(title, theme::strong());
        f.buffer_mut().set_line(col.x, y, &line, col.width);
        y += 2;
    }
    let bottom_h = bottom.height().min(col.height);
    let end = (col.y + col.height).saturating_sub(bottom_h + 1);
    let thread_area = Rect::new(col.x, y, col.width, end.saturating_sub(y));
    // Another width cuts the lines elsewhere: a selection made on the others goes.
    if app.areas.thread_width != thread_area.width {
        app.selection = None;
        app.areas.thread_width = thread_area.width;
    }
    app.areas.thread = thread_area;
    if thread_area.height > 0 {
        thread::render(f.buffer_mut(), thread_area, app, cache);
    }
    let bottom_area = Rect::new(col.x, col.y + col.height - bottom_h, col.width, bottom_h);
    app.areas.model_at = bottom.render(f, bottom_area, app);
}

/// Draws `lines` from the top of `area`, as many as fit.
pub(crate) fn draw_lines(buf: &mut Buffer, area: Rect, lines: &[Line<'_>]) {
    for (k, line) in lines.iter().take(area.height as usize).enumerate() {
        buf.set_line(area.x, area.y + k as u16, line, area.width);
    }
}

/// `line` filled with spaces to `width` cells, the whole of it on `surface` (what has a
/// background of its own keeps it).
pub(crate) fn on_surface(mut line: Line<'static>, width: usize, surface: Style) -> Line<'static> {
    let fill = width.saturating_sub(line.width());
    if fill > 0 {
        line.spans.push(Span::raw(" ".repeat(fill)));
    }
    if surface.bg.is_some() {
        for s in &mut line.spans {
            if s.style.bg.is_none() {
                s.style.bg = surface.bg;
            }
        }
    }
    line
}

/// The row the keys move, highlighted across `width` cells: every part of it takes the
/// highlight's colors (its own quiet or accented parts included).
pub(crate) fn highlighted(line: Line<'static>, width: usize) -> Line<'static> {
    let mut line = on_surface(line, width, Style::new());
    let sel = theme::selected();
    for s in &mut line.spans {
        // Quiet parts read at full strength there (dim on a reversed row falls short of AA).
        s.style = s.style.remove_modifier(Modifier::DIM).patch(sel);
    }
    line
}

/// A hint: the key in the text's color, what it does quiet ("Ctrl+K  commands").
pub(crate) fn hint(key: &str, what: &str) -> Vec<Span<'static>> {
    vec![
        Span::styled(key.to_string(), theme::key()),
        Span::styled(format!(" {what}"), theme::faint()),
    ]
}

/// Several hints on one line, three spaces between them.
pub(crate) fn hints(pairs: &[(&str, &str)]) -> Vec<Span<'static>> {
    let mut spans = Vec::new();
    for (k, (key, what)) in pairs.iter().enumerate() {
        if k > 0 {
            spans.push(Span::raw("   "));
        }
        spans.extend(hint(key, what));
    }
    spans
}

/// Cells taken by `spans`.
pub(crate) fn spans_width(spans: &[Span<'_>]) -> usize {
    spans.iter().map(|s| wrap::width(&s.content)).sum()
}

/// `lines` moved right by `n` cells.
pub(crate) fn indent(lines: Vec<Line<'static>>, n: usize) -> Vec<Line<'static>> {
    let pad = " ".repeat(n);
    lines
        .into_iter()
        .map(|mut l| {
            if l.width() > 0 {
                l.spans.insert(0, Span::raw(pad.clone()));
            }
            l
        })
        .collect()
}

/// A turn at work, one step per frame: a calm turn of dots.
pub(crate) fn spinner(frame: usize) -> &'static str {
    const FRAMES: [&str; 10] = ["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"];
    FRAMES[frame % FRAMES.len()]
}

#[cfg(test)]
mod shots;
#[cfg(test)]
pub(crate) mod tests;
