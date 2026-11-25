//! The pages of what was consumed and what is left, each opened by its button at the foot of the
//! list (above Settings) and by the palette: Analytics (the year's days, the period chosen, its
//! models, the conversations that used the most) and Usage (what each account and key has left,
//! a ChatGPT account's banked resets). They close like the settings: Escape gives the
//! conversation back.

mod analytics;
mod grid;
mod lists;
mod paint;
mod rank;
mod reviews;
mod time;
mod usage;

use alpaa_ui::Autoscroll;
use alpaa_ui::scrollbar::Scrollbars;
use std::time::Instant;

use alpaa_ui::{ActiveTheme, IconButton, IconName, StyledExt, TextSize, size, space};
use gpui::{
    AnyElement, Context, Entity, EventEmitter, InteractiveElement, IntoElement, ParentElement,
    Render, ScrollHandle, StatefulInteractiveElement, Styled, Subscription, Task, Window, div,
};

use crate::model::{Change, Model};
use crate::strings as s;

/// The page shown.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Which {
    Analytics,
    Usage,
}

pub enum SpendEvent {
    Close,
    /// A conversation of the ranking: it is shown.
    Open(String),
    /// "Use a reset" on an account: the countdown with Undo, then the call (`workspace::reset`).
    UseReset(String),
    /// No account and no key yet: the settings, on their connectors.
    AddConnector,
}

pub struct Spend {
    model: Entity<Model>,
    /// The page shown, while one shows: the Analytics are read again as calls end, the
    /// accounts' windows when it opens.
    showing: Option<Which>,
    analytics: analytics::AnalyticsView,
    /// The Usage drawn again when a duration it shows changes its text (one wait at a time).
    usage_redraw: Option<(Instant, Task<()>)>,
    /// Each page keeps where it was scrolled to.
    analytics_scroll: ScrollHandle,
    usage_scroll: ScrollHandle,
    _subs: Vec<Subscription>,
}

impl EventEmitter<SpendEvent> for Spend {}

impl Spend {
    pub fn new(model: Entity<Model>, cx: &mut Context<Self>) -> Self {
        // Built once with the page: its one subscription.
        let subs = vec![
            cx.subscribe(&model, |this: &mut Spend, _, ch: &Change, cx| {
                if *ch == Change::Connectors && this.showing.is_some() {
                    if this.showing == Some(Which::Analytics) {
                        this.ask_analytics(false, cx);
                    }
                    cx.notify();
                }
            }),
        ];
        let analytics = analytics::AnalyticsView::new(cx);
        Spend {
            model,
            showing: None,
            analytics,
            usage_redraw: None,
            analytics_scroll: ScrollHandle::new(),
            usage_scroll: ScrollHandle::new(),
            _subs: subs,
        }
    }

    /// The page shown (None: neither): the Analytics read anew, the accounts' windows read
    /// again (no model call).
    pub fn shown(&mut self, which: Option<Which>, cx: &mut Context<Self>) {
        let opened = which.is_some() && which != self.showing;
        self.showing = which;
        match which {
            Some(Which::Analytics) if opened => self.ask_analytics(true, cx),
            Some(Which::Usage) if opened => self.model.read(cx).engine.read_usage(),
            Some(_) => {}
            None => self.usage_redraw = None,
        }
        cx.notify();
    }

    /// The scrolled page of the one shown.
    fn scroll(&self) -> &ScrollHandle {
        match self.showing {
            Some(Which::Usage) => &self.usage_scroll,
            _ => &self.analytics_scroll,
        }
    }

    /// A child of the page: a column of the reading width, centered (a definite width, so what
    /// wraps and what is laid out in shares of it has one).
    fn row(child: AnyElement) -> gpui::Div {
        div().flex_none().flex().justify_center().child(
            div()
                .w(size::PAGE_NARROW)
                .min_w_0()
                .flex()
                .flex_col()
                .child(child),
        )
    }
}

impl Render for Spend {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let text = cx.theme().text;
        let which = self.showing.unwrap_or(Which::Analytics);
        let (title, body) = match which {
            Which::Analytics => (
                alpaa_engine::tally::said::title(),
                self.render_analytics(window, cx),
            ),
            Which::Usage => (
                alpaa_engine::usage::said::title(),
                self.render_usage(window, cx),
            ),
        };
        let header = div()
            .w_full()
            .flex()
            .items_center()
            .gap(space::S3)
            .child(
                div()
                    .flex_1()
                    .text_scale(TextSize::Xl)
                    .text_color(text)
                    .child(title),
            )
            .child(
                IconButton::new("close-spend", IconName::X, s::close())
                    .shortcut("escape")
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(SpendEvent::Close))),
            );
        div()
            .id(match which {
                Which::Analytics => "analytics-page",
                Which::Usage => "usage-page",
            })
            .size_full()
            .overflow_y_scroll()
            .track_scroll(self.scroll())
            .autoscroll(self.scroll())
            .scrollbar("spend-bar", self.scroll())
            .flex()
            .flex_col()
            .gap(space::S6)
            .px(space::S6)
            .py(space::S8)
            .child(Self::row(header.into_any_element()))
            .child(Self::row(body))
    }
}
