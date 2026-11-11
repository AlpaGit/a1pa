//! The Analytics' grid of the year: the month labels, the cells painted (`paint`),
//! the pointer and the keys on them, and its legend.

use std::rc::Rc;

use alpaa_engine::tally::{self, Analytics, DayNo, Grouping, Share, said, shade};
use alpaa_ui::focus::focus_ring;
use alpaa_ui::{ActiveTheme, StyledExt, TextSize, size, space};
use gpui::{
    AnyElement, Context, InteractiveElement, IntoElement, MouseButton, MouseMoveEvent,
    ParentElement, StatefulInteractiveElement, Styled, Window, div, prelude::FluentBuilder, px,
};

use super::Spend;
use super::paint::{self as paint, GridGeom, GridPaint};
use crate::actions::{CellDown, CellLeft, CellRight, CellUp, ConfirmItem};

impl Spend {
    /// The month labels, the grid and its legend.
    pub(super) fn render_grid(
        &mut self,
        geom: GridGeom,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = cx.theme().clone();
        let a = &self.analytics;
        // The keys' cursor and the ring show for the keyboard alone (a click does not draw them).
        let focused = a.focus.is_focused(window) && alpaa_ui::focus_visible(cx);
        // Each cell's color for the canvas, which paints them later in the frame (it owns them):
        // a year of colors at most, made once per frame.
        let colors: Vec<_> = a
            .cells
            .iter()
            .map(|c| theme.heat[shade(c.share.tokens.total(), &a.steps) as usize])
            .collect();
        // Before the first answer: the empty year, its room kept.
        let n = if colors.is_empty() {
            match a.grouping {
                Grouping::Days => geom.cols * 7,
                Grouping::Weeks => geom.cols,
                Grouping::Months => 12,
            }
        } else {
            colors.len()
        };
        let colors = if colors.is_empty() {
            // The empty year's cells, the same way (only until the first answer).
            vec![theme.heat[0]; n]
        } else {
            colors
        };
        let painted = paint::grid(
            GridPaint {
                geom,
                grouping: a.grouping,
                colors,
                chosen: a.chosen,
                cursor: a.cursor.filter(|_| focused),
                hovered: a.hovered,
                ring: theme.accent,
                cursor_ring: theme.focus_ring,
                hover_ring: theme.text_muted,
            },
            Rc::clone(&a.grid_at),
        );
        // The months, each over the column where it begins.
        let labels: Vec<(f32, &'static str)> = month_labels(a.data.as_ref(), a.grouping, &geom);
        let months = div()
            .relative()
            .h(size::STATUS_LINE)
            .w(geom.width())
            .text_scale(TextSize::Xs)
            .text_color(theme.text_faint)
            .children(
                labels
                    .into_iter()
                    .map(|(x, name)| div().absolute().left(px(x)).top_0().child(name)),
            );
        let legend = div()
            .flex()
            .items_center()
            .gap(space::S1)
            .text_scale(TextSize::Xs)
            .text_color(theme.text_faint)
            .child(div().pr(space::S1).child(said::less()))
            .children(theme.heat.iter().map(|c| {
                div()
                    .size(px(geom.unit))
                    .rounded(alpaa_ui::radius::MARK)
                    .bg(*c)
            }))
            .child(div().pl(space::S1).child(said::more()));
        let n_cells = n;
        let grouping = a.grouping;
        div()
            .id("analytics-grid")
            .track_focus(&self.analytics.focus)
            .key_context("AnalyticsGrid")
            .on_action(cx.listener(|this, _: &CellLeft, _, cx| {
                let s = this.across();
                this.move_cursor(-s, cx)
            }))
            .on_action(cx.listener(|this, _: &CellRight, _, cx| {
                let s = this.across();
                this.move_cursor(s, cx)
            }))
            .on_action(cx.listener(|this, _: &CellUp, _, cx| {
                let s = if this.analytics.grouping == Grouping::Days {
                    1
                } else {
                    0
                };
                this.move_cursor(-s, cx)
            }))
            .on_action(cx.listener(|this, _: &CellDown, _, cx| {
                let s = if this.analytics.grouping == Grouping::Days {
                    1
                } else {
                    0
                };
                this.move_cursor(s, cx)
            }))
            .on_action(cx.listener(|this, _: &ConfirmItem, _, cx| {
                if let Some(k) = this.analytics.cursor {
                    this.choose_cell(k, cx);
                }
            }))
            .flex()
            .flex_col()
            .gap(space::S1)
            .child(months)
            .child(
                div()
                    .id("analytics-cells")
                    .relative()
                    .w(geom.width())
                    .on_mouse_move(cx.listener(move |this, ev: &MouseMoveEvent, _, cx| {
                        let at = paint::within(&this.analytics.grid_at, ev.position)
                            .and_then(|p| geom.at(p, n_cells, grouping));
                        if at != this.analytics.hovered {
                            this.analytics.hovered = at;
                            cx.notify();
                        }
                    }))
                    .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                        if !*hovered && this.analytics.hovered.take().is_some() {
                            cx.notify();
                        }
                    }))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, ev: &gpui::MouseDownEvent, window, cx| {
                            let at = paint::within(&this.analytics.grid_at, ev.position)
                                .and_then(|p| geom.at(p, n_cells, grouping));
                            if let Some(k) = at.filter(|k| *k < this.analytics.cells.len()) {
                                this.analytics.focus.focus(window);
                                this.choose_cell(k, cx);
                            }
                        }),
                    )
                    .child(painted)
                    // The ring of the keyboard's focus around the whole grid.
                    .when(focused, |d| d.child(focus_ring(alpaa_ui::radius::MARK, cx))),
            )
            .child(div().w(geom.width()).flex().justify_end().child(legend))
            .into_any_element()
    }
}

/// The line of a cell under the pointer or the keys: its span, its tokens, its cost.
pub(super) fn cell_line(from: DayNo, share: Share, grouping: Grouping) -> String {
    let when = said::span(from, grouping);
    let n = share.tokens.total();
    match (n, share.micros) {
        (0, _) => said::cell_none().replace("{when}", &when),
        (n, 0) => said::cell_tokens()
            .replace("{when}", &when)
            .replace("{n}", &said::tokens(n)),
        (n, m) => said::cell_cost()
            .replace("{when}", &when)
            .replace("{n}", &said::tokens(n))
            .replace("{cost}", &super::analytics::cost(m)),
    }
}

/// Each month's short name over the column where it begins (Days and Weeks), or over its block
/// (Months).
fn month_labels(
    data: Option<&Analytics>,
    grouping: Grouping,
    geom: &GridGeom,
) -> Vec<(f32, &'static str)> {
    use chrono::Datelike;
    let Some(a) = data else {
        return Vec::new();
    };
    let mut out = Vec::new();
    match grouping {
        Grouping::Months => {
            let last = tally::month_of(a.today);
            for (k, m) in (last - 11..=last).enumerate() {
                let (x, _, _, _) = geom.rect(k, grouping);
                out.push((x, said::month_short(m.rem_euclid(12) as u32)));
            }
        }
        _ => {
            // The first column says its month; then each column where a month begins. A label
            // closer to the next than a short month name takes (the year's first) gives way.
            let room = f32::from(size::CHIP) / 2.0;
            out.push((0.0, said::month_short(tally::date(a.first).month0())));
            for col in 1..geom.cols {
                let monday = a.first + col as DayNo * 7;
                let begins = (0..7)
                    .map(|d| tally::date(monday + d))
                    .find(|d| d.day() == 1);
                if let Some(d) = begins {
                    let x = geom.x_of(col);
                    if out.last().is_some_and(|(before, _)| x - before < room) {
                        out.pop();
                    }
                    out.push((x, said::month_short(d.month0())));
                }
            }
        }
    }
    out
}
