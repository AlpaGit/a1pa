//! The permanent model redirects dialog in the terminal: list rules, pick an account-agnostic
//! input model, or pick an exact target account and model.

use alpaa_engine::redirect::{self, said};
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::text::{Line, Span};

use super::highlighted;
use super::overlay::{Shown, content_width, dialog};
use crate::app::{App, RedirectStep, RedirectsDialog, redirect_targets};
use crate::port::Port;
use crate::{texts, theme, wrap};

const WIDTH: u16 = 74;

pub fn redirects<P: Port>(f: &mut Frame, area: Rect, app: &App<P>, d: &RedirectsDialog) -> Shown {
    let cw = content_width(area, WIDTH);
    // Allocated: the scrollable body lines and pinned footer for this frame.
    let mut body: Vec<(Option<usize>, Line<'static>)> = Vec::new();
    let title: &str;
    let footer: Line<'static>;
    let selected_item: Option<usize>;

    match &d.step {
        RedirectStep::List => {
            title = said::title();
            selected_item = (!app.redirects.is_empty()).then_some(d.sel);
            if app.redirects.is_empty() {
                for l in wrap::wrap_plain(said::empty(), theme::faint(), cw, &[], &[]) {
                    body.push((None, l));
                }
            } else {
                for (k, r) in app.redirects.iter().enumerate() {
                    let from = redirect::source_label(&r.from, texts::demo());
                    let to = redirect::target_label(r, &app.connectors, texts::demo());
                    let eff = r
                        .effort
                        .as_deref()
                        .filter(|e| {
                            app.connectors
                                .iter()
                                .find(|v| v.config.id == r.connector)
                                .is_some_and(|v| {
                                    alpaa_engine::connect::Offering::of(v).takes_effort(&r.model, e)
                                })
                        })
                        .map(|e| format!(" ({})", alpaa_engine::effort::level_name(e)))
                        .unwrap_or_default();
                    let state = if r.enabled {
                        said::enabled()
                    } else {
                        said::paused()
                    };
                    // Allocated: formatted rule line for this frame.
                    let left = format!("{from}, {} {to}{eff}", said::replaced_by());
                    let left_w = cw.saturating_sub(2 + wrap::width(state) + 2);
                    let cut = wrap::truncate(&left, left_w);
                    let line = super::overlay::split(
                        vec![
                            Span::raw("  "),
                            Span::styled(
                                cut,
                                if r.enabled {
                                    theme::text()
                                } else {
                                    theme::faint()
                                },
                            ),
                        ],
                        vec![Span::styled(state, theme::faint())],
                        cw,
                    );
                    body.push((
                        Some(k),
                        if k == d.sel {
                            highlighted(line, cw)
                        } else {
                            line
                        },
                    ));
                }
            }
            footer = if app.redirects.is_empty() {
                Line::from(super::hint("A", said::key_add()))
            } else {
                Line::from(super::hints(&[
                    (texts::key_enter(), said::key_toggle()),
                    ("A", said::key_add()),
                    ("E", said::key_effort()),
                    ("D", said::key_remove()),
                ]))
            };
        }
        RedirectStep::PickFrom { sel } => {
            title = said::from_label();
            selected_item = Some(*sel);
            let opts = redirect::sources(&app.connectors, texts::demo());
            let mut in_families = false;
            let mut in_models = false;
            for (k, opt) in opts.iter().enumerate() {
                if opt.family && !in_families {
                    body.push((None, Line::styled(said::families(), theme::faint())));
                    in_families = true;
                } else if !opt.family && !in_models {
                    if in_families {
                        body.push((None, Line::raw("")));
                    }
                    body.push((None, Line::styled(said::models(), theme::faint())));
                    in_models = true;
                }
                let line = Line::from(vec![
                    Span::raw("  "),
                    Span::styled(
                        wrap::truncate(&opt.label, cw.saturating_sub(2)),
                        theme::text(),
                    ),
                ]);
                body.push((
                    Some(k),
                    if k == *sel {
                        highlighted(line, cw)
                    } else {
                        line
                    },
                ));
            }
            footer = Line::from(super::hints(&[
                (texts::key_enter(), said::key_choose()),
                (texts::key_esc(), said::key_back()),
            ]));
        }
        RedirectStep::PickTo { sel, .. } => {
            title = said::to_label();
            selected_item = Some(*sel);
            let choices = redirect_targets(app);
            for (k, c) in choices.iter().enumerate() {
                let line = Line::from(vec![
                    Span::raw("  "),
                    Span::styled(
                        wrap::truncate(&c.label, cw.saturating_sub(2)),
                        theme::text(),
                    ),
                ]);
                body.push((
                    Some(k),
                    if k == *sel {
                        highlighted(line, cw)
                    } else {
                        line
                    },
                ));
            }
            footer = Line::from(super::hints(&[
                (texts::key_enter(), said::key_choose()),
                (texts::key_esc(), said::key_back()),
            ]));
        }
    }

    let room = dialog(f, area, WIDTH, body.len() + 2, title);
    let max_body = (room.area.height as usize).saturating_sub(2);
    let sel_row = selected_item
        .and_then(|s| body.iter().position(|(k, _)| *k == Some(s)))
        .unwrap_or(0);
    let start = if max_body > 0 && sel_row >= max_body {
        sel_row + 1 - max_body
    } else {
        0
    };
    let shown_count = body.len().saturating_sub(start).min(max_body);
    // Allocated: visible body lines plus pinned footer, once per frame.
    let mut drawn: Vec<Line<'static>> = Vec::with_capacity(shown_count + 2);
    let mut shown: Vec<(u16, usize)> = Vec::with_capacity(shown_count);
    for (y, (k, line)) in body.into_iter().skip(start).take(max_body).enumerate() {
        if let Some(k) = k {
            shown.push((room.area.y + y as u16, k));
        }
        drawn.push(line);
    }
    drawn.push(Line::raw(""));
    drawn.push(footer);
    super::draw_lines(f.buffer_mut(), room.area, &drawn);
    (room.rect, shown)
}
