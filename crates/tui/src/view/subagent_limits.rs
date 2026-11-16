//! The terminal's simultaneous subagent controls, with unrestricted positive count input.

use alpaa_engine::subchats::limits::said;
use ratatui::{Frame, layout::Rect, text::Line};

use super::overlay::{Shown, content_width, dialog};
use crate::app::{App, subagent_limits::Dialog};
use crate::port::Port;
use crate::{theme, wrap};

pub fn render<P: Port>(f: &mut Frame, area: Rect, _app: &App<P>, d: &Dialog) -> Shown {
    let width = 76;
    let cw = content_width(area, width);
    // Owned: wrapped explanations for this frame, using the terminal's shared text styles.
    let mut lines = wrap::wrap_plain(said::about(), theme::faint(), cw, &[], &[]);
    lines.push(Line::raw(""));
    let top = lines.len();
    let number = |n: Option<std::num::NonZeroU32>| {
        n.map(|n| n.to_string())
            .unwrap_or_else(|| said::unlimited().to_string())
    };
    let limits = d.status.map(|s| s.own.unwrap_or(s.limits));
    let values = limits.map(|s| {
        [
            number(s.total),
            number(s.each),
            match s.a1pa_only {
                true => alpaa_engine::setting_list::words::setting_on().to_string(),
                false => alpaa_engine::setting_list::words::setting_off().to_string(),
            },
        ]
    });
    for (k, label) in [said::total(), said::each(), said::only()]
        .into_iter()
        .enumerate()
    {
        let value = if d.sel == k {
            d.field
                .as_ref()
                .map(|f| f.text.as_str())
                .or_else(|| values.as_ref().map(|v| v[k].as_str()))
        } else {
            values.as_ref().map(|v| v[k].as_str())
        };
        // Owned: one editable row, wrapped by the shared list drawing below.
        let row = format!("{label}: {}", value.unwrap_or(said::reading()));
        lines.push(Line::styled(row, theme::text()));
    }
    lines.push(Line::styled(
        if d.global {
            alpaa_engine::ready::said::back_default()
        } else {
            said::inherit()
        },
        theme::text(),
    ));
    lines.push(Line::raw(""));
    lines.extend(wrap::wrap_plain(
        said::routed(),
        theme::faint(),
        cw,
        &[],
        &[],
    ));
    lines.extend(wrap::wrap_plain(
        said::next_call(),
        theme::faint(),
        cw,
        &[],
        &[],
    ));
    if !d.global
        && let Some(status) = d.status
        && let Some(line) = said::line(status)
    {
        lines.extend(wrap::wrap_plain(&line, theme::faint(), cw, &[], &[]));
    }
    lines.push(Line::styled(
        d.error.unwrap_or_else(said::invalid),
        theme::faint(),
    ));
    let room = dialog(f, area, width, lines.len(), said::settings());
    let selected = top + d.sel;
    if let Some(line) = lines.get_mut(selected) {
        // Owned: the selected line's styling is rebuilt once for this frame.
        *line = super::highlighted(line.clone(), room.area.width as usize);
    }
    let skip = selected.saturating_sub((room.area.height as usize) / 2);
    super::draw_lines(f.buffer_mut(), room.area, &lines[skip..]);
    // Owned: the four controls' visible hit rows, kept until the next drawing.
    let spots = (0..4)
        .filter_map(|k| {
            let at = top + k;
            (at >= skip && at - skip < room.area.height as usize)
                .then_some((room.area.y + at.saturating_sub(skip) as u16, k))
        })
        .collect();
    (room.rect, spots)
}
