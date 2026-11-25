//! The model's panel, drawn in plain characters (`app::panel`), compact: on its top row the speed
//! in force at the left, the effort in force in bold in the middle and back to the defaults at
//! the right; the model's name right under the level, what the faster speed costs under it, the
//! slider of the model's levels in dashes and the letter o (the level in force a capital O, the
//! part up to it in the signature on a 24-bit terminal, like the level), for a model that searches
//! its memory on its own only from some effort, from which (`effort::recall_note`), and the
//! panel's keys.

use alpaa_engine::connect::Offering;
use alpaa_engine::effort::{effort_none, level_name, recall_note};
use alpaa_engine::speed;
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::text::{Line, Span};

use super::overlay::{Shown, content_width, dialog};
use crate::app::App;
use crate::app::panel::{MODEL, RESET, RESET_KEY, SPEED, SPEED_KEY, STOP};
use crate::port::Port;
use crate::{texts, theme, wrap};

/// The dashes between two stops of the slider.
const GAP: usize = 4;

/// `spans` centered in `w` cells, and the column they start at.
fn centered(spans: Vec<Span<'static>>, w: usize) -> (Line<'static>, usize) {
    let used: usize = spans.iter().map(|s| wrap::width(&s.content)).sum();
    let pad = w.saturating_sub(used) / 2;
    // Allocated: the line's spans, drawn once.
    let mut all = vec![Span::raw(" ".repeat(pad))];
    all.extend(spans);
    (Line::from(all), pad)
}

/// Draws the panel; the places a click chooses go in `spots`.
pub fn panel<P: Port>(
    f: &mut Frame,
    area: Rect,
    app: &App<P>,
    spots: &mut Vec<(Rect, usize)>,
) -> Shown {
    let Some(pick) = app.pick() else {
        return Shown::default();
    };
    let width = 56;
    let w = content_width(area, width);
    let c = app.connector_view(&pick.connector);
    let o = c.map(Offering::of);
    let levels = o.map(|o| o.efforts(&pick.model)).unwrap_or_default();
    let at = o.and_then(|o| o.effort_in_force(&pick.model, pick.effort.as_deref()));
    let speeds = o.map(|o| o.speeds(&pick.model)).unwrap_or_default();
    // A model nothing here speaks of yet (an account's, before its offer is read again): the
    // level the conversation keeps, no slider, and no "no levels" it may not mean.
    let known = o.is_some_and(|o| o.knows(&pick.model) || o.takes_efforts(&pick.model));
    let shown = at.or(pick.effort.as_deref().filter(|_| !known));
    // What R would change: a level or a speed the conversation chose.
    let resettable = pick.effort.is_some() || pick.speed.is_some();
    let sp = pick.speed.as_deref();
    let said = sp.and_then(|x| o.and_then(|o| o.speed_name(&pick.model, x)));
    // The top row: the speed (none to choose: empty), the defaults against the right.
    // Allocated: each line's words, drawn once.
    let speed_words = (!speeds.is_empty())
        .then(|| texts::speed_entry().replace("{speed}", speed::name(sp, said)));
    let reset_words = texts::panel_defaults().to_string();
    let speed_style = if sp.is_some() {
        theme::text()
    } else {
        theme::faint()
    };
    let reset_style = if resettable {
        theme::text()
    } else {
        theme::faint()
    };
    let sw = speed_words.as_deref().map_or(0, wrap::width);
    let rw = wrap::width(&reset_words);
    let level = match shown {
        Some(level) => Span::styled(
            level_name(level),
            theme::signed_or(theme::text().patch(theme::strong())),
        ),
        None if known => Span::styled(effort_none(), theme::faint()),
        None => Span::raw(""),
    };
    // The level in the middle of the row, else right after the speed when the speed's words
    // reach it; the defaults against the right.
    let lw = wrap::width(&level.content);
    let lx = (w.saturating_sub(lw) / 2).max(sw + 1);
    let mut top = vec![Span::styled(
        speed_words.clone().unwrap_or_default(),
        speed_style,
    )];
    top.push(Span::raw(" ".repeat(lx.saturating_sub(sw))));
    top.push(level);
    top.push(Span::raw(" ".repeat(w.saturating_sub(lx + lw + rw))));
    top.push(Span::styled(reset_words, reset_style));
    // What the speed in force costs, else nothing (its row kept: nothing moves).
    let price = sp
        .and_then(|x| o.and_then(|o| speed::price_line(&o, &pick.model, x)))
        .map(|p| wrap::truncate(&p, w))
        .unwrap_or_default();
    let name = app.model_name(&pick);
    // Allocated: the account's name after the model's, when there are several.
    let account = c
        .filter(|_| app.connectors.len() > 1)
        .map(|c| format!("  {}", c.config.name))
        .unwrap_or_default();
    let (model, _) = centered(
        vec![
            Span::styled(name, theme::text()),
            Span::styled(account, theme::faint()),
        ],
        w,
    );
    // The slider: a stop per level, "o", the one in force "O", dashes between; the part up to
    // it filled with the signature where the terminal draws it.
    let taken = levels.iter().position(|l| Some(*l) == at);
    let mut slider = Vec::new();
    for (k, level) in levels.iter().enumerate() {
        let filled = taken.is_some_and(|t| k <= t);
        if k > 0 {
            let dash = if filled {
                theme::signed_or(theme::edge())
            } else {
                theme::edge()
            };
            slider.push(Span::styled("-".repeat(GAP), dash));
        }
        slider.push(if Some(*level) == at {
            Span::styled("O", theme::text().patch(theme::strong()))
        } else if filled {
            Span::styled("o", theme::signed_or(theme::faint()))
        } else {
            Span::styled("o", theme::faint())
        });
    }
    let (slider, slider_x) = centered(slider, w);
    // Its keys, only those that do something for this model.
    let speed_key = SPEED_KEY.to_string();
    let reset_key = RESET_KEY.to_string();
    let keys: Vec<String> = [
        (!levels.is_empty()).then(|| texts::panel_key_effort().to_string()),
        (!speeds.is_empty()).then(|| texts::panel_key_speed().replace("{key}", &speed_key)),
        Some(texts::panel_key_reset().replace("{key}", &reset_key)),
        Some(texts::panel_key_models().to_string()),
    ]
    .into_iter()
    .flatten()
    .collect();
    let keys = keys.join("  ");
    let mut lines = vec![
        Line::from(top),
        model,
        Line::styled(price, theme::faint()),
        Line::default(),
        if levels.is_empty() {
            Line::default()
        } else {
            slider
        },
    ];
    // From which effort the model searches its memory on its own, when the catalog knows: said
    // whatever the level, so stepping it never moves the panel's lines.
    let compacts = app.smart().map_or_else(
        || app.port.smart_compact() && alpaa_engine::smart::suits(&pick.model),
        |(on, _)| on,
    );
    if let Some(note) = o.and_then(|o| recall_note(&o, &pick.model, compacts)) {
        lines.push(Line::default());
        for line in wrap::wrap_plain(&note, theme::faint(), w, &[], &[]) {
            lines.push(centered(line.spans, w).0);
        }
    }
    lines.push(Line::default());
    lines.push(Line::styled(wrap::truncate(&keys, w), theme::faint()));
    let room = dialog(f, area, width, lines.len(), texts::model());
    super::draw_lines(f.buffer_mut(), room.area, &lines);
    let (x, y) = (room.area.x, room.area.y);
    let at_row = |k: u16| y + k;
    if room.area.height > 0 {
        if speed_words.is_some() {
            spots.push((Rect::new(x, at_row(0), sw as u16, 1), SPEED));
        }
        let rx = x + w.saturating_sub(rw) as u16;
        spots.push((Rect::new(rx, at_row(0), rw as u16, 1), RESET));
    }
    if room.area.height > 1 {
        spots.push((Rect::new(x, at_row(1), w as u16, 1), MODEL));
    }
    if room.area.height > 4 {
        for k in 0..levels.len() {
            let cx = x + (slider_x + k * (GAP + 1)) as u16;
            // Each stop takes the dashes around it as its own, for the mouse.
            let from = cx.saturating_sub((GAP / 2) as u16).max(x);
            spots.push((Rect::new(from, at_row(4), (GAP + 1) as u16, 1), STOP + k));
        }
    }
    (room.rect, Vec::new())
}
