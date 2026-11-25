//! The Analytics' ranking of the period's conversations: those that used the most tokens, or
//! those whose agents spent the most time building and testing (two buttons by its title). Each
//! row has its agents' time as a thin bar in a column of its own (as long as its time beside
//! the longest of the list, split into the parts as the period's bar above), and the line under
//! the title says that time part by part for the row under the pointer or the keys. A click, or
//! Enter on a row reached by Tab, opens the conversation (one in the trash or gone stays as it
//! is); Alt+Left there comes back here.

use alpaa_engine::tally::said;
use alpaa_engine::timing::{self, Part, Rank};
use alpaa_ui::{ActiveTheme, Button, ButtonVariant, OneLine, StyledExt, TextSize, size, space};
use gpui::{
    AnyElement, Context, InteractiveElement, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, Window, div, prelude::FluentBuilder,
};

use super::time::segmented;
use super::{Spend, SpendEvent};
use crate::actions::ConfirmItem;

impl Spend {
    /// Ranks the period's conversations by `rank`: read again from the engine (the palette's
    /// "rank by" too).
    pub fn set_rank(&mut self, rank: Rank, cx: &mut Context<Self>) {
        if self.analytics.rank == rank {
            return;
        }
        self.analytics.rank = rank;
        self.analytics.ranked = None;
        self.ask_analytics(true, cx);
        cx.notify();
    }

    /// The ranking: its title and its two orders, the line of the row pointed at, its rows.
    pub(super) fn render_top(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        // The few colors drawn, copied out of the theme (each a few floats).
        let (parts, text, muted, faint, hover) = {
            let t = cx.theme();
            (t.parts, t.text, t.text_muted, t.text_faint, t.bg_hover)
        };
        let a = &self.analytics;
        let Some(data) = &a.data else {
            return div().into_any_element();
        };
        let keys = alpaa_ui::focus_visible(cx);
        let orders = div().flex().flex_shrink_0().gap(space::S2).children(
            [
                (Rank::Tokens, timing::said::rank_tokens()),
                (Rank::Build, timing::said::rank_build()),
            ]
            .into_iter()
            .enumerate()
            .map(|(n, (r, name))| {
                Button::new(("analytics-rank", n), name)
                    .variant(if a.rank == r {
                        ButtonVariant::Secondary
                    } else {
                        ButtonVariant::Ghost
                    })
                    .small()
                    .on_click(cx.listener(move |this, _, _, cx| this.set_rank(r, cx)))
            }),
        );
        let title = match data.rank {
            Rank::Tokens => said::top(),
            Rank::Build => timing::said::top_build(),
        };
        let head = div()
            .flex()
            .items_center()
            .gap(space::S3)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_scale(TextSize::Sm)
                    .text_color(muted)
                    .child(OneLine::new(title)),
            )
            .child(orders);
        // The row under the pointer, else the one the keys are on (marked as such): its time, part
        // by part, in a line whose room is kept.
        let focused = keys
            .then(|| a.ranks.iter().position(|f| f.is_focused(window)))
            .flatten();
        let pointed = a.ranked.or(focused).and_then(|k| data.top.get(k));
        // While the other order is read, the line says so; then the row's parts, each by its
        // mark and its time (the marks are the legend's above), short enough to stay whole.
        let line = div()
            .h(size::STATUS_LINE)
            .flex()
            .items_center()
            .gap(space::S3)
            .overflow_hidden()
            .text_scale(TextSize::Sm)
            .text_color(faint);
        let line = match pointed {
            _ if data.rank != a.rank => line.child(said::reading()),
            Some(c) if c.time.is_empty() => line.child(timing::said::nothing()),
            Some(c) => line.children(super::time::part_marks(&c.time, parts)),
            None => line,
        };
        if data.top.is_empty() && data.rank == Rank::Build {
            return div()
                .flex()
                .flex_col()
                .gap(space::S2)
                .child(head)
                .child(
                    div()
                        .text_scale(TextSize::Sm)
                        .text_color(faint)
                        .child(timing::said::none_built()),
                )
                .into_any_element();
        }
        let longest = data.top.iter().map(|c| c.time.total()).max().unwrap_or(0);
        let rows = data.top.iter().enumerate().map(|(k, c)| {
            let opens = !c.trashed && !c.title.is_empty();
            let bar = div().w(size::TIME_BAR).flex_shrink_0().child(segmented(
                &c.time,
                parts,
                size::GAUGE,
                (longest > 0).then(|| c.time.total() as f32 / longest as f32),
            ));
            let left = div()
                .flex()
                .items_center()
                .gap(space::S2)
                .child(
                    div()
                        .w(size::ICON_LG)
                        .flex_shrink_0()
                        .text_color(faint)
                        .child((k + 1).to_string()),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_color(if opens { text } else { faint })
                        .child(OneLine::new(shown_title(c))),
                )
                .child(bar);
            // By build and tests, the build's time is the row's figure; else its tokens.
            let figure = match data.rank {
                Rank::Build => timing::said::duration(c.time.of(Part::Build)),
                Rank::Tokens => said::tokens(c.share.tokens.total()),
            };
            let scale = alpaa_ui::theme::text_scale() as f32 / 100.;
            let figures = div()
                .flex()
                .items_center()
                .gap(space::S3)
                .text_scale(TextSize::Sm)
                .child(left.flex_1().min_w_0())
                // Its own width: the bars above and below start at the same place.
                .child(
                    div()
                        .flex_shrink_0()
                        .min_w(size::TOKENS_COL * scale)
                        .whitespace_nowrap()
                        .flex()
                        .justify_end()
                        .text_color(muted)
                        .child(figure),
                )
                .child(
                    div()
                        .flex_shrink_0()
                        .min_w(size::FIGURE_COL * scale)
                        .whitespace_nowrap()
                        .flex()
                        .justify_end()
                        .text_color(muted)
                        .when(c.share.micros > 0, |d| d.child(said::cost(c.share.micros))),
                );
            // Its hover and its ring reach past the column by their padding: the figures stay
            // in the columns above.
            let row = div()
                .id(SharedString::from(format!("analytics-top-{}", c.id)))
                .relative()
                .h(size::CONTROL_SM)
                .mx(-space::S2)
                .px(space::S2)
                .rounded(alpaa_ui::radius::SM)
                .flex()
                .flex_col()
                .justify_center()
                .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                    let a = &mut this.analytics;
                    let now = if *hovered {
                        Some(k)
                    } else {
                        a.ranked.filter(|r| *r != k)
                    };
                    if now != a.ranked {
                        a.ranked = now;
                        cx.notify();
                    }
                }))
                .child(figures);
            // Every row is reached by Tab (its time said on the line above); one that opens,
            // by a click or Enter.
            let Some(focus) = a.ranks.get(k) else {
                return row;
            };
            let ring = keys && focus.is_focused(window);
            let row = row
                .key_context("AnalyticsRank")
                .track_focus(focus)
                .when(ring, |d| {
                    d.child(alpaa_ui::focus::focus_ring(alpaa_ui::radius::SM, cx))
                });
            if !opens {
                return row;
            }
            // Owned: the click and Enter keep the conversation they open.
            let (click, enter) = (c.id.clone(), c.id.clone());
            // Lit by the row the line above speaks of, never by the pointer alone: a scroll under a
            // still pointer moves neither.
            row.cursor_pointer()
                .when(a.ranked == Some(k), |d| d.bg(hover))
                .on_click(cx.listener(move |_, _, _, cx| cx.emit(SpendEvent::Open(click.clone()))))
                .on_action(cx.listener(move |_, _: &ConfirmItem, _, cx| {
                    cx.emit(SpendEvent::Open(enter.clone()))
                }))
        });
        // Built for the frame: ten rows at most.
        let rows: Vec<_> = rows.collect();
        div()
            .flex()
            .flex_col()
            .gap(space::S2)
            .child(head)
            .child(line)
            .children(rows)
            .into_any_element()
    }
}

/// A conversation of the ranking as its row names it: its title, or that it is in the trash or
/// gone (built for the frame).
fn shown_title(c: &alpaa_engine::tally::ConversationShare) -> String {
    match (c.title.is_empty(), c.trashed) {
        (true, _) => said::gone().to_string(),
        (false, true) => format!("{}, {}", c.title, said::in_trash()),
        (false, false) => c.title.clone(),
    }
}
