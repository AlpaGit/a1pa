//! The Analytics' period in detail: its chart (`paint`), what turns, Smart-Compact
//! and the rest took, and its models (the agents' time: `time`; the ranking: `rank`).

use std::rc::Rc;

use alpaa_engine::tally::{self, DayNo, Grouping, Share, said};
use alpaa_ui::{ActiveTheme, OneLine, StyledExt, TextSize, size, space};
use gpui::{
    AnyElement, Context, InteractiveElement, IntoElement, MouseMoveEvent, ParentElement, Pixels,
    SharedString, StatefulInteractiveElement, Styled, div, prelude::FluentBuilder,
};

use super::Spend;
use super::paint::{self as paint, ChartPaint};

impl Spend {
    /// The bars of the period, their hover line, the axis's top and the parts' legend.
    pub(super) fn render_chart(&mut self, col_w: Pixels, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let a = &self.analytics;
        let Some(data) = &a.data else {
            return div().into_any_element();
        };
        let (from, to) = a.chart_span();
        let days = tally::span(data, from.max(data.first), to);
        let most = days
            .iter()
            .map(|d| d.share.tokens.total())
            .max()
            .unwrap_or(0);
        let top = paint::round_top(most);
        let chosen = match (a.grouping, a.chosen) {
            (Grouping::Days, Some(_)) => days.len().checked_sub(1),
            _ => None,
        };
        let n = days.len();
        let width = f32::from(col_w);
        let line: SharedString = match a.bar.and_then(|k| days.get(k)) {
            Some(d) => bar_line(d.day, d.share).into(),
            None => SharedString::default(),
        };
        let (first, last) = (
            days.first().map(|d| said::day(d.day)).unwrap_or_default(),
            days.last().map(|d| said::day(d.day)).unwrap_or_default(),
        );
        let painted = paint::chart(
            ChartPaint {
                days,
                parts: [theme.heat[4], theme.heat[3], theme.heat[2]],
                top,
                baseline: theme.border,
                hovered: a.bar,
                hover: theme.bg_hover,
                chosen,
                mark: theme.accent,
            },
            Rc::clone(&a.chart_at),
        );
        let legend = div()
            .flex()
            .flex_wrap()
            .gap(space::S4)
            .text_scale(TextSize::Xs)
            .text_color(theme.text_muted)
            .children(
                [
                    (theme.heat[4], said::part_output()),
                    (theme.heat[3], said::part_input()),
                    (theme.heat[2], said::part_cache()),
                ]
                .into_iter()
                .map(|(color, name)| {
                    div()
                        .flex()
                        .items_center()
                        .gap(space::S1)
                        .child(
                            div()
                                .size(size::GRID_CELL)
                                .rounded(alpaa_ui::radius::MARK)
                                .bg(color),
                        )
                        .child(name)
                }),
            );
        div()
            .flex()
            .flex_col()
            .gap(space::S1)
            .child(
                div()
                    .h(size::STATUS_LINE)
                    .flex()
                    .items_center()
                    .gap(space::S3)
                    .text_scale(TextSize::Xs)
                    .text_color(theme.text_faint)
                    .child(div().flex_1().min_w_0().child(OneLine::new(line)))
                    .child(div().flex_shrink_0().child(said::tokens(top))),
            )
            .child(
                div()
                    .id("analytics-chart")
                    .w_full()
                    .on_mouse_move(cx.listener(move |this, ev: &MouseMoveEvent, _, cx| {
                        let at = paint::within(&this.analytics.chart_at, ev.position)
                            .and_then(|(x, _)| paint::bar_at(x, n, width));
                        if at != this.analytics.bar {
                            this.analytics.bar = at;
                            cx.notify();
                        }
                    }))
                    .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                        if !*hovered && this.analytics.bar.take().is_some() {
                            cx.notify();
                        }
                    }))
                    .child(painted),
            )
            .child(
                div()
                    .pt(space::S1)
                    .flex()
                    .justify_between()
                    .text_scale(TextSize::Xs)
                    .text_color(theme.text_faint)
                    .child(first)
                    .child(last),
            )
            .child(legend)
            .into_any_element()
    }

    /// What turns, Smart-Compact summaries and the rest took: a thin bar split by them, then a
    /// row each with its figures.
    pub(super) fn render_purposes(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let Some(data) = &self.analytics.data else {
            return div().into_any_element();
        };
        let all = data.total.tokens.total().max(1) as f32;
        let parts = [
            (
                data.turns,
                data.turns_unpriced,
                said::purpose_turns(),
                None,
                theme.heat[4],
            ),
            (
                data.summaries,
                data.summaries_unpriced,
                said::purpose_summaries(),
                None,
                theme.heat[3],
            ),
            (
                data.other,
                data.other_unpriced,
                said::purpose_other(),
                Some(said::purpose_other_about()),
                theme.heat[2],
            ),
        ];
        let bar = div()
            .w_full()
            .h(size::GAUGE)
            .flex()
            .gap(size::MARK_GAP)
            .children(parts.iter().filter(|p| p.0.tokens.total() > 0).map(|p| {
                div()
                    .h_full()
                    .flex_basis(gpui::relative(p.0.tokens.total() as f32 / all))
                    .flex_grow()
                    .rounded(alpaa_ui::radius::MARK)
                    .bg(p.4)
            }));
        let rows = parts
            .into_iter()
            .map(|(share, unpriced, name, about, color)| {
                let pct = share.tokens.total() as f32 / all * 100.0;
                figure_row(
                    div()
                        .flex()
                        .items_center()
                        .gap(space::S2)
                        .child(
                            div()
                                .size(size::GRID_CELL)
                                .rounded(alpaa_ui::radius::MARK)
                                .bg(color),
                        )
                        .child(div().text_color(theme.text).child(name))
                        .when_some(about, |d, about| {
                            d.child(
                                div()
                                    .min_w_0()
                                    .text_color(theme.text_faint)
                                    .child(OneLine::new(about)),
                            )
                        }),
                    said::tokens(share.tokens.total()),
                    // Built for the frame: a few bytes per row.
                    Some(said::percent().replace("{n}", &format!("{pct:.0}"))),
                    share.micros,
                    unpriced,
                    cx,
                )
            });
        section(said::by_purpose(), cx)
            .child(bar)
            .children(rows)
            .into_any_element()
    }

    /// The period by model and connector, most first.
    pub(super) fn render_by_model(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let Some(data) = &self.analytics.data else {
            return div().into_any_element();
        };
        let model = self.model.read(cx);
        let rows = data.by_model.iter().map(|m| {
            let connector = model
                .connectors
                .iter()
                .find(|v| v.config.id == m.connector)
                .map_or(m.connector.as_str(), |v| v.config.name.as_str());
            let row = figure_row(
                div()
                    .flex()
                    .items_center()
                    .gap(space::S2)
                    .min_w_0()
                    .child(
                        div()
                            .min_w_0()
                            .text_color(theme.text)
                            .child(OneLine::new(crate::connect::model_label(&m.model))),
                    )
                    .child(
                        div()
                            .min_w_0()
                            .text_color(theme.text_faint)
                            .child(OneLine::new(connector.to_string())),
                    ),
                said::tokens(m.share.tokens.total()),
                None,
                m.share.micros,
                m.unpriced,
                cx,
            );
            if m.saved_micros < said::SAVED_FROM {
                return row;
            }
            // What the cache saved on it, under its cost, quiet (its words built for the frame).
            div()
                .flex()
                .flex_col()
                .child(row)
                .child(
                    div()
                        .flex()
                        .justify_end()
                        .text_scale(TextSize::Sm)
                        .text_color(theme.text_faint)
                        .child(said::saved().replace("{cost}", &said::cost(m.saved_micros))),
                )
                .into_any_element()
        });
        // Built for the frame: a row per model (a handful).
        let rows: Vec<AnyElement> = rows.collect();
        section(said::by_model(), cx)
            .children(rows)
            .into_any_element()
    }
}

/// A part of the period's details: its name, quiet, over its rows.
pub(super) fn section(title: &'static str, cx: &Context<Spend>) -> gpui::Div {
    div().flex().flex_col().gap(space::S2).child(
        div()
            .text_scale(TextSize::Sm)
            .text_color(cx.theme().text_muted)
            .child(title),
    )
}

/// A row of figures: what it is on the left, its tokens, its share of the whole (where told)
/// and its cost (where known, or `unpriced` when none of its calls have a price) on the right,
/// each in its column.
pub(super) fn figure_row(
    left: gpui::Div,
    tokens: String,
    share: Option<String>,
    micros: u64,
    unpriced: bool,
    cx: &Context<Spend>,
) -> AnyElement {
    let theme = cx.theme();
    let scale = alpaa_ui::theme::text_scale() as f32 / 100.;
    div()
        .flex()
        .items_center()
        .gap(space::S3)
        .text_scale(TextSize::Sm)
        .child(left.flex_1().min_w_0())
        .child(
            div()
                .flex_shrink_0()
                .min_w(size::TOKENS_COL * scale)
                .whitespace_nowrap()
                .flex()
                .justify_end()
                .text_color(theme.text_muted)
                .child(tokens),
        )
        .when_some(share, |d, share| {
            d.child(
                div()
                    .flex_shrink_0()
                    .min_w(size::ICON_LG * 2. * scale)
                    .whitespace_nowrap()
                    .flex()
                    .justify_end()
                    .text_color(theme.text_muted)
                    .child(share),
            )
        })
        .child(
            div()
                .flex_shrink_0()
                .min_w(size::FIGURE_COL * scale)
                .whitespace_nowrap()
                .flex()
                .justify_end()
                .text_color(if micros > 0 {
                    theme.text_muted
                } else {
                    theme.text_faint
                })
                .when(micros > 0, |d| d.child(said::cost(micros)))
                .when(micros == 0 && unpriced, |d| d.child(said::unpriced())),
        )
        .into_any_element()
}

/// The line of a bar under the pointer: its day, then each part.
fn bar_line(day: DayNo, share: Share) -> String {
    let t = share.tokens;
    if t.total() == 0 {
        return said::cell_none().replace("{when}", &said::day(day));
    }
    // Built for the line under the pointer: a few words, once per frame it shows.
    let mut parts = format!(
        "{} {}, {} {}, {} {}",
        said::part_output(),
        said::tokens(t.output),
        said::part_input(),
        said::tokens(t.fresh_input()),
        said::part_cache(),
        said::tokens(t.cache_read)
    );
    if share.micros > 0 {
        parts.push_str(", ");
        parts.push_str(&said::cost(share.micros));
    }
    said::bar_line()
        .replace("{when}", &said::day(day))
        .replace("{parts}", &parts)
}
