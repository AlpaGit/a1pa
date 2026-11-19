//! Agent permissions where applicable, and continuations between actual tool sets.

use alpaa_engine::python::said;
use ratatui::{Frame, layout::Rect, text::Line};

use super::overlay::{Shown, content_width, dialog};
use crate::app::{App, Modes, mode_detail, mode_label};
use crate::port::Port;
use crate::{texts, theme, wrap};

pub fn render<P: Port>(f: &mut Frame, area: Rect, app: &App<P>, menu: &Modes) -> Shown {
    let width = 86;
    let cw = content_width(area, width);
    // Owned frame text and hit mapping; borrowed static prose is wrapped for this terminal width.
    let mut lines = Vec::new();
    let mut hits = Vec::new();
    let mut selected = 0;
    if menu.python_only {
        lines.extend(wrap::wrap_plain(said::full(), theme::faint(), cw, &[], &[]));
        lines.push(Line::raw(""));
    }
    let mut add = |k, label: &str, detail: &str, current: bool| {
        let start = lines.len();
        if menu.sel == k {
            selected = start;
        }
        // Owned label carries the current marker, drawn once in this dialog frame.
        let label = format!("{}{label}", if current { "* " } else { "" });
        lines.extend(wrap::wrap_plain(&label, theme::text(), cw, &[], &[]));
        if !detail.is_empty() {
            lines.extend(wrap::wrap_plain(detail, theme::faint(), cw, &[], &[]));
        }
        for (at, line) in lines.iter_mut().enumerate().skip(start) {
            hits.push((at, k));
            if k == menu.sel {
                // Owned by this frame: selected text is redrawn with the shared selection style.
                *line = super::highlighted(line.clone(), cw);
            }
        }
    };
    for (k, mode) in menu.list.iter().enumerate() {
        // Owned only for a reset row, whose label embeds the current global setting.
        let as_settings;
        let (label, detail) = match mode {
            Some(mode) => (mode_label(*mode), mode_detail(*mode)),
            None => {
                as_settings =
                    texts::mode_as_settings().replace("{mode}", mode_label(app.default_mode));
                (as_settings.as_str(), "")
            }
        };
        add(k, label, detail, *mode == Some(app.mode()));
    }
    if menu.agent
        && let Some(on) = menu.review
    {
        use alpaa_engine::skills::said as review;
        add(
            0,
            review::review_title(),
            if on {
                review::review_here_on()
            } else {
                review::review_here_off()
            },
            on,
        );
    }
    let after_review = usize::from(menu.review.is_some());
    if menu.agent
        && let Some(on) = menu.auto
    {
        use alpaa_engine::questions::said as decisions;
        add(
            after_review,
            decisions::decisions_auto(),
            decisions::decisions_auto_tip(),
            on,
        );
    }
    let after_auto = after_review + usize::from(menu.auto.is_some());
    if menu.agent && !menu.python_only {
        add(
            after_auto,
            alpaa_engine::subchats::limits::said::settings(),
            "",
            false,
        );
    }
    if menu.agent {
        add(
            after_auto + usize::from(!menu.python_only),
            said::action(!menu.python_only),
            said::about(!menu.python_only),
            false,
        );
    }
    if app.python_codex() && (menu.agent || menu.python_only) {
        lines.extend(wrap::wrap_plain(
            said::codex_transport(),
            theme::faint(),
            cw,
            &[],
            &[],
        ));
    }
    let title = if menu.agent {
        said::options()
    } else {
        texts::action_mode()
    };
    let room = dialog(f, area, width, lines.len(), title);
    let height = room.area.height as usize;
    let skip = selected
        .saturating_sub(height / 2)
        .min(lines.len().saturating_sub(height));
    super::draw_lines(f.buffer_mut(), room.area, &lines[skip..]);
    // Owned visible hit targets stay valid until the next frame.
    let rows = hits
        .into_iter()
        .filter_map(|(at, k)| {
            (at >= skip && at - skip < room.area.height as usize)
                .then_some((room.area.y + at.saturating_sub(skip) as u16, k))
        })
        .collect();
    (room.rect, rows)
}
