//! The Analytics page: what was consumed, day by day over the year.
//!
//! On top, the grid of the year (a cell per day, per week or per month, darker with use), its
//! cells chosen with the pointer or the keys (a zone of Tab: the arrows walk it, Enter chooses);
//! then the period chosen (the last 30 days until a cell is): its total and cost where known, its
//! bars, what turns, Smart-Compact and the rest took, its models, where the agents' time went,
//! and the conversations that consumed most or built and tested longest (a click opens one).
//! Read from the engine's tally off the UI's thread, when the page shows and after calls
//! (`ask_analytics`); everything here is in the user's language, the numbers readable without
//! the colors (AGENTS.md §4).

use std::cell::Cell as Slot;
use std::rc::Rc;
use std::time::{Duration, Instant};

use alpaa_engine::tally::{self, Analytics, Cell, DayNo, Grouping, cells, said, steps};
use alpaa_engine::timing::Rank;
use alpaa_ui::{ActiveTheme, Button, ButtonVariant, OneLine, StyledExt, TextSize, size, space};
use gpui::{
    AnyElement, Bounds, Context, FocusHandle, IntoElement, ParentElement, Pixels, SharedString,
    Styled, Task, Window, div, prelude::FluentBuilder,
};

use super::Spend;
use super::paint::GridGeom;

/// How often new calls may read the Analytics again while the page shows.
const AGAIN: Duration = Duration::from_secs(10);

/// The Analytics' state.
pub(super) struct AnalyticsView {
    pub grouping: Grouping,
    /// The order of the conversations' ranking: by tokens, or by time in build and tests; the
    /// row under the pointer.
    pub rank: Rank,
    pub(super) ranked: Option<usize>,
    /// The engine's last answer, and the grid's cells made from it for `grouping`, with the
    /// limits between their shades.
    pub(super) data: Option<Analytics>,
    pub(super) cells: Vec<Cell>,
    pub(super) steps: [u64; 3],
    /// The cell chosen (None: the last 30 days), under the keys' cursor, under the pointer; the
    /// bar under the pointer.
    pub(super) chosen: Option<usize>,
    pub(super) cursor: Option<usize>,
    pub(super) hovered: Option<usize>,
    pub(super) bar: Option<usize>,
    /// What holds the grid for the keyboard.
    pub focus: FocusHandle,
    /// The ranking's rows for the keyboard: stops of Tab, Enter opens (made once, `TOP`).
    pub(super) ranks: Vec<FocusHandle>,
    // Rc: shared between the view and its canvases' prepaint, on the UI thread.
    pub(super) grid_at: Rc<Slot<Option<Bounds<Pixels>>>>,
    pub(super) chart_at: Rc<Slot<Option<Bounds<Pixels>>>>,
    pub(super) asking: Option<Task<()>>,
    /// The read that follows calls come while the last one was too fresh.
    pub(super) again: Option<Task<()>>,
    pub(super) asked_at: Option<Instant>,
}

impl AnalyticsView {
    pub fn new(cx: &mut Context<Spend>) -> AnalyticsView {
        AnalyticsView {
            grouping: Grouping::Days,
            rank: Rank::Tokens,
            ranked: None,
            data: None,
            cells: Vec::new(),
            steps: [1; 3],
            chosen: None,
            cursor: None,
            hovered: None,
            bar: None,
            // A stop of Tab: the grid's cells are walked from the keyboard.
            focus: cx.focus_handle().tab_stop(true),
            // Made once with the page: one per row the ranking can show.
            ranks: (0..tally::TOP)
                .map(|_| cx.focus_handle().tab_stop(true))
                .collect(),
            grid_at: Rc::default(),
            chart_at: Rc::default(),
            asking: None,
            again: None,
            asked_at: None,
        }
    }

    /// The cells again, for the answer and the grouping in force.
    pub(super) fn regroup(&mut self) {
        // Made once per answer or grouping: a year of cells at most.
        self.cells = self
            .data
            .as_ref()
            .map(|a| cells(a, self.grouping))
            .unwrap_or_default();
        self.steps = steps(self.cells.iter().map(|c| c.share.tokens.total()));
    }

    /// The period shown in detail: the chosen cell's days, else the last 30 days.
    pub(super) fn period(&self) -> (DayNo, DayNo) {
        match self.chosen.and_then(|k| self.cells.get(k)) {
            Some(c) => (c.from, c.to),
            None => {
                let today = self.data.as_ref().map_or_else(tally::today, |a| a.today);
                (today - 29, today)
            }
        }
    }

    /// The bars the chart shows: the chosen week's or month's days; around a day chosen, the 30
    /// days up to it; else the last 30 days.
    pub(super) fn chart_span(&self) -> (DayNo, DayNo) {
        let (from, to) = self.period();
        if self.chosen.is_some() && self.grouping != Grouping::Days {
            (from, to)
        } else {
            (to - 29, to)
        }
    }

    /// The number of week columns the grid has: the same for every grouping (nothing moves when
    /// it changes).
    pub(super) fn columns(&self) -> usize {
        match &self.data {
            Some(a) => ((a.today - a.first) / 7 + 1) as usize,
            None => 53,
        }
    }
}

impl Spend {
    /// Reads the Analytics of the period shown from the engine (its tally's files, off this
    /// thread); `now`: even if they were read a moment ago.
    pub(super) fn ask_analytics(&mut self, now: bool, cx: &mut Context<Self>) {
        let a = &mut self.analytics;
        if let Some(at) = a.asked_at.filter(|at| !now && at.elapsed() < AGAIN) {
            // Read a moment ago: once more when the moment is over, so the last calls show.
            if a.again.is_none() {
                let wait = AGAIN.saturating_sub(at.elapsed());
                a.again = Some(cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(wait).await;
                    this.update(cx, |this, cx| {
                        this.analytics.again = None;
                        if this.showing == Some(super::Which::Analytics) {
                            this.ask_analytics(true, cx);
                        }
                    })
                    .ok();
                }));
            }
            return;
        }
        a.again = None;
        a.asked_at = Some(Instant::now());
        let (from, to) = a.period();
        let answer = self.model.read(cx).engine.analytics(from, to, a.rank);
        self.analytics.asking = Some(cx.spawn(async move |this, cx| {
            let got = answer.await;
            this.update(cx, |this, cx| {
                let a = &mut this.analytics;
                // A cell chosen in the year's cells stays the same cell.
                a.data = Some(got);
                a.regroup();
                cx.notify();
            })
            .ok();
        }));
    }

    fn set_grouping(&mut self, g: Grouping, cx: &mut Context<Self>) {
        if self.analytics.grouping == g {
            return;
        }
        let a = &mut self.analytics;
        a.grouping = g;
        a.chosen = None;
        a.cursor = None;
        a.hovered = None;
        a.regroup();
        self.ask_analytics(true, cx);
        cx.notify();
    }

    /// Chooses cell `k` (again: back to the last 30 days).
    pub(super) fn choose_cell(&mut self, k: usize, cx: &mut Context<Self>) {
        let a = &mut self.analytics;
        a.chosen = if a.chosen == Some(k) { None } else { Some(k) };
        a.cursor = Some(k);
        self.ask_analytics(true, cx);
        cx.notify();
    }

    pub(super) fn back_to_recent(&mut self, cx: &mut Context<Self>) {
        self.analytics.chosen = None;
        self.ask_analytics(true, cx);
        cx.notify();
    }

    /// The keys' cursor moved by `step` cells (a day's row or a week's column).
    pub(super) fn move_cursor(&mut self, step: isize, cx: &mut Context<Self>) {
        let a = &mut self.analytics;
        let n = a.cells.len();
        if n == 0 {
            return;
        }
        let at = a.cursor.or(a.chosen).unwrap_or(n - 1) as isize;
        a.cursor = Some((at + step).clamp(0, n as isize - 1) as usize);
        cx.notify();
    }

    /// Steps of the arrows: across a column (a day), or across the rows (a week).
    pub(super) fn across(&self) -> isize {
        match self.analytics.grouping {
            Grouping::Days => 7,
            _ => 1,
        }
    }

    /// The Analytics, as the page shows them.
    pub(super) fn render_analytics(
        &mut self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = cx.theme().clone();
        let col_w = self.column_width(window);
        let a = &self.analytics;
        let geom = GridGeom::fit(a.columns(), col_w);
        let year: u64 = a
            .data
            .as_ref()
            .map_or(0, |d| d.days.iter().map(|d| d.share.tokens.total()).sum());
        let groupings = div().flex().gap(space::S2).children(
            [Grouping::Days, Grouping::Weeks, Grouping::Months]
                .into_iter()
                .enumerate()
                .map(|(k, g)| {
                    Button::new(("analytics-grouping", k), said::grouping(g))
                        .variant(if a.grouping == g {
                            ButtonVariant::Secondary
                        } else {
                            ButtonVariant::Ghost
                        })
                        .small()
                        .on_click(cx.listener(move |this, _, _, cx| this.set_grouping(g, cx)))
                }),
        );
        let head = div()
            .flex()
            .items_center()
            .gap(space::S3)
            .child(div().flex_1().child(groupings))
            .when(year > 0, |d| {
                d.child(
                    div()
                        .flex_shrink_0()
                        .text_scale(TextSize::Sm)
                        .text_color(theme.text_muted)
                        .child(said::year_total().replace("{n}", &said::tokens(year))),
                )
            });
        // The cell under the pointer or the keys, said in one line whose room is kept.
        let keys = a.focus.is_focused(window) && alpaa_ui::focus_visible(cx);
        let pointed = a.hovered.or(a.cursor.filter(|_| keys));
        // Built for the line of this frame: a few words, while a cell is pointed at.
        let line: SharedString = match pointed.and_then(|k| a.cells.get(k)) {
            Some(c) => super::grid::cell_line(c.from, c.share, a.grouping).into(),
            None => SharedString::default(),
        };
        let grid = self.render_grid(geom, window, cx);
        let detail = self.render_period(col_w, window, cx);
        div()
            .flex()
            .flex_col()
            .gap(space::S3)
            .child(head)
            .child(
                div()
                    .h(size::STATUS_LINE)
                    .flex()
                    .text_scale(TextSize::Sm)
                    .text_color(theme.text_muted)
                    .child(OneLine::new(line)),
            )
            .child(grid)
            .child(detail)
            .into_any_element()
    }

    /// The width of the page's column, as the page lays it out.
    pub(super) fn column_width(&self, window: &Window) -> Pixels {
        let page = self.scroll().bounds().size.width;
        let page = if page > Pixels::ZERO {
            page
        } else {
            window.viewport_size().width
        };
        let room = page - space::S6 * 2.;
        if room < size::PAGE_NARROW {
            room
        } else {
            size::PAGE_NARROW
        }
    }

    /// The period chosen: its title, its total, its chart, what used it, its models, the
    /// conversations that used the most.
    fn render_period(
        &mut self,
        col_w: Pixels,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = cx.theme().clone();
        let a = &self.analytics;
        let Some(data) = &a.data else {
            return div()
                .text_scale(TextSize::Sm)
                .text_color(theme.text_faint)
                .child(said::reading())
                .into_any_element();
        };
        if data.days.is_empty() {
            return crate::settings::wrapping(
                div()
                    .text_scale(TextSize::Md)
                    .text_color(theme.text_muted)
                    .child(said::empty()),
            )
            .into_any_element();
        }
        let chosen = a
            .chosen
            .and_then(|k| a.cells.get(k))
            .map(|c| (c.from, c.to));
        let title = div()
            .flex()
            .items_center()
            .gap(space::S3)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_scale(TextSize::Md)
                    .text_color(theme.text)
                    .child(OneLine::new(said::period(chosen, a.grouping))),
            )
            .when(chosen.is_some(), |d| {
                d.child(
                    Button::new("analytics-back", said::back_to_30())
                        .link()
                        .small()
                        .on_click(cx.listener(|this, _, _, cx| this.back_to_recent(cx))),
                )
            });
        let total = data.total;
        let figure = div()
            .flex()
            .flex_wrap()
            .items_baseline()
            .gap_x(space::S3)
            .gap_y(space::S1)
            .child(
                div()
                    .whitespace_nowrap()
                    .text_scale(TextSize::Xl)
                    .text_color(theme.text)
                    .child(said::tokens_n().replace("{n}", &said::tokens(total.tokens.total()))),
            )
            .when_some(said::period_cost(data), |d, amount| {
                d.child(
                    div()
                        .whitespace_nowrap()
                        .text_scale(TextSize::Md)
                        .text_color(theme.text_muted)
                        .child(amount),
                )
            });
        // Detail under the total (what was paid by key, or what has no price): kept as a line of
        // steady height whenever any day in the year shown has one, so going from one period to
        // the next does not shift the chart under it.
        let detail_text = said::period_cost_detail(data);
        let cost_detail = (data.year_cost_detail || detail_text.is_some()).then(|| {
            let line = div()
                .min_h(size::STATUS_LINE)
                .text_scale(TextSize::Sm)
                .text_color(theme.text_muted);
            match detail_text {
                Some(text) => crate::settings::wrapping(line.child(text)),
                None => line,
            }
        });
        // What the cache saved, under the cost it lowered (its words built for the frame). Its
        // line is kept whenever the year shown cost anything: going from one period to the next,
        // the chart under it does not move.
        let priced_year = data.days.iter().any(|d| d.share.micros > 0);
        let saved = priced_year.then(|| {
            div()
                .h(size::STATUS_LINE)
                .text_scale(TextSize::Sm)
                .text_color(theme.text_faint)
                .when(data.saved_micros >= said::SAVED_FROM, |d| {
                    d.child(
                        said::saved_by_cache().replace("{cost}", &said::cost(data.saved_micros)),
                    )
                })
        });
        let mut out = div().pt(space::S4).flex().flex_col().gap(space::S4).child(
            div()
                .flex()
                .flex_col()
                .gap(space::S1)
                .child(title)
                .child(figure)
                .children(cost_detail)
                .children(saved),
        );
        // Whether the period has its agents' time, conversations or reviews to show without
        // tokens.
        let worked = !data.time.is_empty() || !data.top.is_empty() || !data.reviews.is_empty();
        out = out.child(self.render_chart(col_w, cx));
        if total.tokens.total() == 0 {
            out = out.child(
                div()
                    .text_scale(TextSize::Sm)
                    .text_color(theme.text_faint)
                    .child(said::nothing_then()),
            );
            // An agent that says no usage still has its time, and its conversations.
            if !worked {
                return out.into_any_element();
            }
            return out
                .child(self.render_time(cx))
                .child(self.render_top(window, cx))
                .children(self.render_reviews(cx))
                .into_any_element();
        }
        out.child(self.render_purposes(cx))
            .child(self.render_by_model(cx))
            .child(self.render_time(cx))
            .child(self.render_top(window, cx))
            .children(self.render_reviews(cx))
            .into_any_element()
    }
}
