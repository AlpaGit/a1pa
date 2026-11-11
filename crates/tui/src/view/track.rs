//! The track's dialog: each child of the conversation shown, one row (its title, then its model,
//! the effort it runs at, its mode and what it does, in the engine's words), the highlighted one
//! opened by Enter; under them, the keys that act on them.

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
    let cw = content_width(area, WIDTH);
    // The keys under the rows, cut to the dialog's width. Allocated for this drawing, as every
    // dialog's lines are.
    let mut keys: Vec<Span<'static>> = Vec::new();
    keys.extend(hint(texts::key_enter(), said::subchat_open()));
    keys.push(Span::raw("   "));
    keys.extend(hint("D", track::track_detach()));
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
    let room = dialog(f, area, WIDTH, rows.len() + 2, track::track_title());
    let w = room.area.width as usize;
    let sel = sel.min(rows.len().saturating_sub(1));
    let title_w = (cw / 3).max(12);
    // Where the rows do not all fit, a window around the highlighted one; the keys stay under.
    let fits = (room.area.height as usize).saturating_sub(2).max(1);
    let top = sel.saturating_sub(fits - 1);
    // Allocated: the dialog's lines, once per drawing.
    let mut lines: Vec<Line<'static>> = rows
        .iter()
        .enumerate()
        .skip(top)
        .take(fits)
        .map(|(k, (child, state))| {
            let title = match child.root.title.trim() {
                "" => said::subchat_untitled().to_string(),
                t => alpaa_engine::words::plain(t),
            };
            let title = wrap::truncate(&title, title_w);
            let pad = title_w.saturating_sub(wrap::width(&title)) + 2;
            let detail = wrap::truncate(
                &detail(app, child.latest, *state),
                w.saturating_sub(title_w + 2),
            );
            let style = if state.calls() {
                theme::text()
            } else {
                theme::faint()
            };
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
    let shown = (top..rows.len().min(top + fits))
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
