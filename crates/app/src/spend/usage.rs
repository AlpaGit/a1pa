//! The Usage page: one row per account and key, what each has
//! left (docs/CONNECTORS.md §3). An account: every window (5 hours, 7 days, a model's or a
//! family's week), what is left, its gauge with the mark of an even pace, its next reset, and the
//! week's pace; a ChatGPT account's banked resets, and "Use a reset" (a countdown with "Undo"
//! first, never spent on its own). A key: what it spent today and this month, the faster speeds'
//! share. Under them, the automatic switch's moves of the day, one quiet line each. Live: the
//! engine reads the accounts again when the page shows (no model call), and the durations are
//! drawn again as their text changes, never on a beat.

use std::time::Duration;

use alpaa_engine::config::ConnectorKind;
use alpaa_engine::providers::said as psaid;
use alpaa_engine::tally::said as asaid;
use alpaa_engine::usage::{self, said};
use alpaa_engine::{ConnectorView, Link};
use alpaa_ui::{
    ActiveTheme, Button, ButtonVariant, Gauge, IconSize, OneLine, StyledExt, TextSize, size, space,
};
use gpui::{
    AnyElement, Context, IntoElement, ParentElement, SharedString, Styled, Window, div,
    prelude::FluentBuilder,
};

use super::{Spend, SpendEvent};
use crate::strings as s;

impl Spend {
    /// The Usage, as the page shows it.
    pub(super) fn render_usage(&mut self, _window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let now = chrono::Utc::now().timestamp_millis();
        let model = self.model.read(cx);
        let shown = model
            .current
            .as_ref()
            .and_then(|id| model.list.iter().find(|m| &m.id == id))
            .and_then(|m| m.pick.as_ref())
            .map(|p| p.connector.as_str());
        let mut rows: Vec<&ConnectorView> = model
            .connectors
            .iter()
            .filter(|v| match v.config.kind {
                ConnectorKind::Demo => false,
                // An agent of the user's tells no plan: shown only while at a limit its words
                // said (Antigravity's), with when it is back.
                ConnectorKind::Agent => v.limited.is_some_and(|at| at > now),
                _ => true,
            })
            .collect();
        // In the engine's order, the same on every interface, which moves only with a new list.
        rows.sort_by_key(|v| v.usage_place);
        // The soonest moment a duration shown changes its text: drawn again then.
        // A reset, a limit's end, the moment a window's pace says it runs out; a pace's share
        // left at the reset moves slowly, read again each minute while one shows.
        let paced = rows.iter().any(|v| {
            v.usage
                .windows
                .iter()
                .any(|(n, w)| usage::pace(n, w, now).is_some())
        });
        let next = rows
            .iter()
            .flat_map(|v| {
                v.usage
                    .windows
                    .iter()
                    .flat_map(|(n, w)| {
                        w.resets_at
                            .into_iter()
                            .chain(usage::pace(n, w, now).and_then(|p| p.runs_out_at))
                    })
                    .chain(v.limited)
            })
            .filter_map(|at| s::duration_changes_in(at - now))
            .min();
        const MINUTE: i64 = 60_000;
        let next = match paced {
            true => Some(next.map_or(MINUTE, |n| n.min(MINUTE))),
            false => next,
        };
        let column = if rows.is_empty() {
            div()
                .flex()
                .flex_col()
                .gap(space::S3)
                .child(crate::settings::wrapping(
                    div()
                        .text_scale(TextSize::Md)
                        .text_color(theme.text_muted)
                        .child(said::empty()),
                ))
                .child(
                    div().flex().child(
                        Button::new("usage-add", said::add_connector())
                            .variant(ButtonVariant::Primary)
                            .small()
                            .on_click(cx.listener(|_, _, _, cx| cx.emit(SpendEvent::AddConnector))),
                    ),
                )
        } else {
            // A weak handle to the page, for the buttons' clicks (the views stay borrowed).
            let page = cx.entity().downgrade();
            // Built for the frame: a row per account or key.
            let blocks: Vec<AnyElement> = rows
                .iter()
                .map(|v| connector_block(v, shown == Some(v.config.id.as_str()), now, &page, cx))
                .collect();
            // The day's moves of the switch: nothing at all on a day without one.
            let moves = said::moves(&model.connectors);
            div()
                .flex()
                .flex_col()
                .gap(space::S6)
                .children(blocks)
                .when(!moves.is_empty(), |d| {
                    d.child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(space::S2)
                            .child(
                                div()
                                    .text_scale(TextSize::Sm)
                                    .font_weight(gpui::FontWeight::MEDIUM)
                                    .text_color(theme.text_muted)
                                    .child(said::moves_title()),
                            )
                            .children(moves.into_iter().map(|line| {
                                crate::settings::wrapping(
                                    div()
                                        .text_scale(TextSize::Sm)
                                        .text_color(theme.text_faint)
                                        .child(line),
                                )
                            })),
                    )
                })
        };
        self.redraw_usage_in(next, cx);
        column.into_any_element()
    }

    /// Draws the page again when a duration shown changes its text (one wait at a time).
    fn redraw_usage_in(&mut self, wait: Option<i64>, cx: &mut Context<Self>) {
        let Some(ms) = wait else {
            self.usage_redraw = None;
            return;
        };
        let at = std::time::Instant::now() + Duration::from_millis(ms.max(0) as u64);
        if self
            .usage_redraw
            .as_ref()
            .is_some_and(|(when, _)| *when <= at)
        {
            return;
        }
        let task = cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(ms.max(0) as u64))
                .await;
            this.update(cx, |this, cx| {
                this.usage_redraw = None;
                cx.notify();
            })
            .ok();
        });
        self.usage_redraw = Some((at, task));
    }
}

/// An account or a key: its name and where it stands, then its windows or its spending.
fn connector_block(
    v: &ConnectorView,
    in_use: bool,
    now: i64,
    page: &gpui::WeakEntity<Spend>,
    cx: &gpui::App,
) -> AnyElement {
    let theme = cx.theme().clone();
    let limited = v.limited.filter(|at| *at > now);
    let needs = matches!(v.link, Link::Disconnected | Link::Missing);
    // The facts beside the name, joined in one line: a few words.
    let facts: Vec<String> = [
        v.usage.identity.clone(),
        v.usage.plan.as_deref().map(psaid::plan),
        in_use.then(|| said::in_use().to_string()),
        needs.then(|| psaid::standing(v, false)),
    ]
    .into_iter()
    .flatten()
    .filter(|f| !f.is_empty())
    .collect();
    let resets = (v.config.kind == ConnectorKind::ChatgptAccount)
        .then_some(v.usage.resets)
        .flatten()
        .filter(|n| *n > 0);
    let head = div()
        .flex()
        .items_center()
        .gap(space::S2)
        .child(
            crate::providers::mark(&alpaa_engine::providers::provider_of(&v.config))
                .size(IconSize::Sm)
                .color(theme.text_muted),
        )
        .child(
            div()
                .flex_shrink_0()
                .text_scale(TextSize::Md)
                .text_color(theme.text)
                .child(v.config.name.clone()),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .text_scale(TextSize::Sm)
                .text_color(if needs {
                    theme.warning
                } else {
                    theme.text_faint
                })
                .child(OneLine::new(facts.join(", "))),
        )
        .when_some(resets, |d, n| {
            // Owned: the click keeps the account it spends a reset of.
            let id = v.config.id.clone();
            d.child(
                div()
                    .flex_shrink_0()
                    .text_scale(TextSize::Sm)
                    .text_color(theme.text_muted)
                    .child(said::resets(n)),
            )
            .child(
                Button::new(
                    // The button's id, stable by its account: built for the frame.
                    SharedString::from(format!("use-reset-{}", v.config.id)),
                    said::use_reset(),
                )
                .variant(ButtonVariant::Secondary)
                .small()
                .on_click({
                    // A copy of the weak handle, for this button's click.
                    let page = page.clone();
                    move |_, _, cx| {
                        page.update(cx, |_, cx| cx.emit(SpendEvent::UseReset(id.clone())))
                            .ok();
                    }
                }),
            )
        });
    let mut block = div().flex().flex_col().gap(space::S3).child(head);
    if let Some(at) = limited {
        block = block.child(
            div()
                .text_scale(TextSize::Sm)
                .text_color(theme.warning)
                .child(s::limited_until().replace("{in}", &s::duration(at - now))),
        );
    }
    if v.config.kind.is_account() {
        block = block.children(windows(v, now, cx));
    } else if v.config.kind != ConnectorKind::Agent {
        // An agent shows only its limit: it spends nothing a1pa counts.
        block = block.child(spending(v, cx));
    }
    block.into_any_element()
}

/// An account's live windows, the account's first: each with its gauge.
fn windows(v: &ConnectorView, now: i64, cx: &gpui::App) -> Vec<AnyElement> {
    let theme = cx.theme();
    // Borrowed from the view, sorted for the frame.
    let mut live: Vec<(&str, &usage::Window)> = v
        .usage
        .windows
        .iter()
        .filter(|(n, w)| !usage::stand_in(n) && w.resets_at.is_none_or(|r| r > now))
        .map(|(n, w)| (n.as_str(), w))
        .collect();
    live.sort_by_key(|(n, _)| usage::rank(n));
    if live.is_empty() {
        return vec![
            div()
                .text_scale(TextSize::Sm)
                .text_color(theme.text_faint)
                .child(said::unread())
                .into_any_element(),
        ];
    }
    live.into_iter()
        .map(|(name, w)| {
            let used = w.used.clamp(0.0, 1.0);
            // The window's words, built for the frame: a few bytes each.
            let mut value = said::left().replace("{left}", &format!("{:.0}", (1.0 - used) * 100.0));
            if let Some(at) = w.resets_at {
                value.push_str(", ");
                value.push_str(&said::resets_in().replace("{in}", &s::duration(at - now)));
            }
            // A window used up has no pace to tell: its reset says when it is back.
            let pace = usage::pace(name, w, now).filter(|_| w.used < usage::SPENT_SHOWN);
            let headed = pace.map(|p| match p.runs_out_at {
                Some(at) => said::pace_out().replace("{in}", &s::duration(at - now)),
                None => {
                    said::pace_left().replace("{left}", &format!("{:.0}", p.left_at_reset * 100.0))
                }
            });
            let ahead = usage::ahead(name, w, now);
            div()
                .flex()
                .flex_col()
                .gap(space::S1)
                .child(
                    Gauge::new(w.used)
                        .warn_at(0.9)
                        .mark(pace.map(|p| p.elapsed))
                        .label(said::window(name))
                        .value_label(
                            div()
                                .flex_shrink_0()
                                .text_color(theme.text_muted)
                                .child(value),
                        ),
                )
                .when(headed.is_some() || ahead, |d| {
                    d.child(
                        div()
                            .flex()
                            .gap(space::S2)
                            .text_scale(TextSize::Xs)
                            .text_color(theme.text_faint)
                            .when_some(headed, |d, h| d.child(OneLine::new(h)))
                            .when(ahead, |d| {
                                d.child(div().text_color(theme.warning).child(said::ahead()))
                            }),
                    )
                })
                .into_any_element()
        })
        .collect()
}

/// A key's (or a server's) spending: today and this month, the faster speeds' share; with no
/// price, its tokens today.
fn spending(v: &ConnectorView, cx: &gpui::App) -> AnyElement {
    let theme = cx.theme();
    let u = &v.usage;
    let cost = |micros: u64, fast: u64| match fast {
        0 => s::dollars(micros),
        fast => format!(
            "{}, {}",
            s::dollars(micros),
            said::fast_share().replace("{fast}", &s::dollars(fast))
        ),
    };
    let tokens = u.today.prefix() + u.today.output;
    let rows: Vec<(&'static str, String)> = if u.today_micros > 0 || u.month.micros > 0 {
        vec![
            (
                said::today(),
                cost(u.today_micros, u.today_speed_micros.values().sum()),
            ),
            (
                said::month(),
                cost(u.month.micros, u.month.speeds.values().sum()),
            ),
        ]
    } else if tokens > 0 {
        vec![(
            said::today(),
            asaid::tokens_n().replace("{n}", &asaid::tokens(tokens)),
        )]
    } else {
        vec![(said::today(), said::nothing_today().to_string())]
    };
    div()
        .flex()
        .flex_col()
        .gap(space::S1)
        .text_scale(TextSize::Sm)
        .children(rows.into_iter().map(|(what, value)| {
            div()
                .flex()
                .gap(space::S3)
                .child(
                    div()
                        .w(size::PAGE_INDEX / 2.)
                        .flex_shrink_0()
                        .text_color(theme.text_faint)
                        .child(what),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .text_color(theme.text_muted)
                        .child(OneLine::new(value)),
                )
        }))
        .into_any_element()
}
