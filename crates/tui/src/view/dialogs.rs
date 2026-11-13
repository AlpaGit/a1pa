//! Small dialogs: the keys (F1), each with what it does; the coding agent's modes, each with what
//! it lets the agent do; the signature colors, each as it would be drawn.

use alpaa_core::Mode;
use alpaa_engine::palette::{Signature, signature};
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::text::{Line, Span};

use super::highlighted;
use super::overlay::{Shown, dialog};
use crate::app::{Action, App, Modes, Signatures, mode_detail, mode_label};
use crate::port::Port;
use crate::{texts, theme, wrap};

/// Every key, with what it does.
fn keys() -> Vec<(String, String)> {
    let mut out: Vec<(&str, &str)> = vec![
        (texts::key_enter(), texts::help_send()),
        (texts::key_newline(), texts::help_newline()),
        (texts::key_send_now(), texts::hint_send_now()),
        ("↑", texts::help_unqueue()),
        ("Alt+V", texts::help_attach()),
        (Action::AttachEditor.key(), texts::help_editor()),
        (Action::Outside.key(), texts::help_own_editor()),
        (texts::key_backspace(), texts::help_detach()),
        (texts::key_esc(), texts::help_stop()),
        (texts::key_scroll(), texts::help_scroll()),
        ("Tab", texts::help_tab()),
        ("Ctrl+K", texts::help_palette()),
    ];
    for a in [
        Action::New,
        Action::Model,
        Action::StepModel,
        Action::StepBackModel,
        Action::CycleSpeed,
        Action::Mode,
        Action::List,
        Action::Bottom,
    ] {
        out.push((a.key(), a.label()));
    }
    out.push((Action::Recall.key(), texts::help_recall()));
    out.push((Action::Goto.key(), Action::Goto.label()));
    out.push(("Alt+↑ ↓", texts::help_steps()));
    out.push((Action::UnfoldSteps.key(), texts::help_unfold()));
    out.push((Action::CopyReply.key(), texts::help_copy()));
    out.push((Action::Quit.key(), Action::Quit.label()));
    // Each one a sentence of its own, as the actions' names are.
    out.into_iter()
        .map(|(key, what)| {
            let mut chars = what.chars();
            let what = chars
                .next()
                .map(|c| c.to_uppercase().collect::<String>() + chars.as_str())
                .unwrap_or_default();
            (key.to_string(), what)
        })
        .collect()
}

/// The keys, from row `top` on; where they do not all fit, the last row says how to see more.
pub fn help(f: &mut Frame, area: Rect, top: usize) -> Shown {
    let mut keys = keys();
    let room = dialog(f, area, 76, keys.len(), texts::action_help());
    let rows = room.area.height as usize;
    if keys.len() > rows && rows > 1 {
        let top = top.min(keys.len() - (rows - 1));
        keys.drain(..top);
        let more = keys.len() > rows;
        keys.truncate(rows - 1);
        // Above or below, the keys that scroll the rest into view.
        let hint = if more { "↓" } else { "↑" };
        keys.push((hint.to_string(), texts::help_more().to_string()));
    }
    let key_w = keys
        .iter()
        .map(|(k, _)| wrap::width(k))
        .max()
        .unwrap_or(0)
        .min(room.area.width as usize / 2);
    let w = room.area.width as usize;
    let lines: Vec<Line<'static>> = keys
        .into_iter()
        .map(|(key, what)| {
            let key = wrap::truncate(&key, key_w);
            let pad = key_w.saturating_sub(wrap::width(&key)) + 3;
            let what = wrap::truncate(&what, w.saturating_sub(key_w + 3));
            Line::from(vec![
                Span::styled(key, theme::key()),
                Span::raw(" ".repeat(pad)),
                Span::styled(what, theme::faint()),
            ])
        })
        .collect();
    super::draw_lines(f.buffer_mut(), room.area, &lines);
    (room.rect, Vec::new())
}

pub fn modes<P: Port>(f: &mut Frame, area: Rect, app: &App<P>, m: &Modes) -> Shown {
    let room = dialog(f, area, 86, m.list.len(), texts::action_mode());
    let w = room.area.width as usize;
    let current = app.mode();
    // Back to the settings' reads as what they say now.
    let as_settings = texts::mode_as_settings().replace("{mode}", mode_label(app.default_mode));
    let label = |mode: &Option<Mode>| match mode {
        Some(mode) => mode_label(*mode).to_string(),
        None => as_settings.clone(),
    };
    let label_w = m
        .list
        .iter()
        .filter(|m| m.is_some())
        .map(|m| wrap::width(&label(m)))
        .max()
        .unwrap_or(0);
    let lines: Vec<Line<'static>> = m
        .list
        .iter()
        .enumerate()
        .map(|(k, mode)| {
            let mark = if *mode == Some(current) { "* " } else { "  " };
            let label = label(mode);
            let pad = label_w.saturating_sub(wrap::width(&label)) + 3;
            let detail = mode.map_or("", mode_detail);
            let detail = wrap::truncate(detail, w.saturating_sub(2 + label_w + 3));
            let mark_style = if k == m.sel {
                theme::text()
            } else {
                theme::accent()
            };
            let line = Line::from(vec![
                Span::styled(mark, mark_style),
                Span::styled(label, theme::text()),
                Span::raw(" ".repeat(pad)),
                Span::styled(detail, theme::faint()),
            ]);
            if k == m.sel {
                highlighted(line, w)
            } else {
                line
            }
        })
        .collect();
    super::draw_lines(f.buffer_mut(), room.area, &lines);
    let rows = (0..lines.len().min(room.area.height as usize))
        .map(|k| (room.area.y + k as u16, k))
        .collect();
    (room.rect, rows)
}

/// The signature colors, each with its swatch as this terminal would draw it; the one in use in
/// bold.
pub fn signatures(f: &mut Frame, area: Rect, s: &Signatures) -> Shown {
    let room = dialog(f, area, 40, s.list.len(), signature::names::title());
    let w = room.area.width as usize;
    let lines: Vec<Line<'static>> = s
        .list
        .iter()
        .enumerate()
        .map(|(k, choice)| {
            // A square of the color; an empty one for no color.
            let chip = if *choice == Signature::Off {
                "□"
            } else {
                "■"
            };
            let swatch = theme::swatch(choice);
            let label = wrap::truncate(&choice.label(), w.saturating_sub(4));
            let style = if k == s.current {
                theme::text().patch(theme::strong())
            } else {
                theme::text()
            };
            let line = Line::from(vec![
                Span::raw(" "),
                Span::styled(chip, swatch),
                Span::raw("  "),
                Span::styled(label, style),
            ]);
            if k != s.sel {
                return line;
            }
            // The row the keys move keeps its swatch's color: it is the one being looked at.
            let mut line = highlighted(line, w);
            if let Some(span) = line.spans.iter_mut().find(|span| span.content == chip) {
                span.style = span.style.patch(swatch);
            }
            line
        })
        .collect();
    super::draw_lines(f.buffer_mut(), room.area, &lines);
    let rows = (0..lines.len().min(room.area.height as usize))
        .map(|k| (room.area.y + k as u16, k))
        .collect();
    (room.rect, rows)
}
