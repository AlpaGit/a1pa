//! The track's dialog: each child of the conversation shown, one row (its title, then its model,
//! the effort it runs at, its mode and what it does, in the engine's words), then its CLI's own
//! subagents (their title, then whose they are and what they do), the highlighted one opened by
//! Enter; under them, the keys that act on them.

use alpaa_engine::subchats::{said, track};
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::text::{Line, Span};

use super::overlay::{Shown, content_width, dialog};
use super::{highlighted, hint};
use crate::app::App;
use crate::port::Port;
use crate::{texts, theme, wrap};

const WIDTH: u16 = 76;

pub fn track<P: Port>(f: &mut Frame, area: Rect, app: &App<P>, sel: usize) -> Shown {
    let Some(id) = app.current.as_deref() else {
        return Shown::default();
    };
    let rows = app.track_of(id);
    let agents = app.agents_shown(id);
    let cw = content_width(area, WIDTH);
    // The keys under the rows, cut to the dialog's width. Allocated for this drawing, as every
    // dialog's lines are.
    let mut keys: Vec<Span<'static>> = Vec::new();
    let open = match sel >= rows.len() {
        true => track::agents::agent_open(),
        false => said::subchat_open(),
    };
    keys.extend(hint(texts::key_enter(), open));
    keys.extend(hint("L", alpaa_engine::subchats::limits::said::settings()));
    // Detach works on a child's row, not on a subagent's.
    if sel < rows.len() {
        keys.push(Span::raw("   "));
        keys.extend(hint("D", track::track_detach()));
    }
    if rows.iter().any(|(_, s)| *s == track::State::AtRest) {
        keys.push(Span::raw("   "));
        keys.extend(hint("T", track::track_tidy()));
    }
    if rows.iter().any(|(_, s)| {
        matches!(
            s,
            track::State::Working | track::State::Waiting | track::State::Below
        )
    }) {
        keys.push(Span::raw("   "));
        keys.extend(hint("S", track::track_stop_all()));
    }
    let count = rows.len() + agents.len();
    // Allocated: the title's words, once per drawing (a CLI's name in them).
    let title = match rows.is_empty() {
        true => track::agents::heading(&agents),
        false => track::track_title().to_string(),
    };
    let room = dialog(f, area, WIDTH, count + 2, &title);
    let w = room.area.width as usize;
    let sel = sel.min(count.saturating_sub(1));
    let title_w = (cw / 3).max(12);
    // Where the rows do not all fit, a window around the highlighted one; the keys stay under.
    let fits = (room.area.height as usize).saturating_sub(2).max(1);
    let top = sel.saturating_sub(fits - 1);
    // Each row's title, its words after it, and whether they call the user: the children, then
    // the subagents. Allocated: the dialog's words, once per drawing.
    let words = rows
        .iter()
        .map(|(child, state)| {
            let title = match child.root.title.trim() {
                "" => said::subchat_untitled().to_string(),
                t => alpaa_engine::words::plain(t),
            };
            (title, detail(app, child.latest, *state), state.calls())
        })
        .chain(agents.iter().map(|a| {
            // Under the dialog's title that already says whose they are, the state alone.
            let words = match rows.is_empty() {
                true => track::agents::state(a),
                false => track::agents::detail(a),
            };
            (track::agents::title(a), words, false)
        }));
    // Allocated: the dialog's lines, once per drawing.
    let mut lines: Vec<Line<'static>> = words
        .enumerate()
        .skip(top)
        .take(fits)
        .map(|(k, (title, detail, calls))| {
            let title = wrap::truncate(&title, title_w);
            let pad = title_w.saturating_sub(wrap::width(&title)) + 2;
            let detail = wrap::truncate(&detail, w.saturating_sub(title_w + 2));
            let style = if calls { theme::text() } else { theme::faint() };
            let line = Line::from(vec![
                Span::styled(title, theme::text()),
                Span::raw(" ".repeat(pad)),
                Span::styled(detail, style),
            ]);
            if k == sel { highlighted(line, w) } else { line }
        })
        .collect();
    lines.push(Line::raw(""));
    lines.push(Line::from(keys));
    super::draw_lines(f.buffer_mut(), room.area, &lines);
    let shown = (top..count.min(top + fits))
        .map(|k| (room.area.y + (k - top) as u16, k))
        .collect();
    (room.rect, shown)
}

/// A child's row after its title: what it does first (a narrow dialog cuts the end), then its
/// model and the effort it runs at, its mode.
fn detail<P: Port>(
    app: &App<P>,
    child: &alpaa_engine::conversations::Meta,
    state: track::State,
) -> String {
    // Allocated: the row's words, once per drawing.
    let mut parts: Vec<String> = vec![state.words().to_string()];
    if let Some(pick) = &child.pick {
        parts.push(app.model_name(pick));
        let offer = app
            .connector_view(&pick.connector)
            .map(alpaa_engine::connect::Offering::of);
        if let Some(e) = offer.and_then(|o| o.effort_in_force(&pick.model, pick.effort.as_deref()))
        {
            parts.push(alpaa_engine::effort::level_name(e));
        }
    }
    if !child.folders.is_empty() {
        let mode = child.mode.unwrap_or(app.default_mode);
        parts.push(crate::app::mode_label(mode).to_string());
    }
    parts.join(", ")
}
