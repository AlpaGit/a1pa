//! The browser's width belongs to the window, independent of the shared Chromium viewport.

use alpaa_ui::{ActiveTheme, size};
use gpui::{
    AppContext, Context, DragMoveEvent, InteractiveElement, IntoElement, ParentElement, Render,
    StatefulInteractiveElement, Styled, Window, div,
};

use super::Workspace;

/// Copy: a resize gesture carries only its starting geometry, never panel content.
#[derive(Clone, Copy)]
pub(super) struct BrowserResize;

impl Render for BrowserResize {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        gpui::Empty
    }
}

impl Workspace {
    pub(super) fn browser_width(&self, _cx: &gpui::App) -> gpui::Pixels {
        let left = if self.list_open() {
            self.list_width()
        } else {
            gpui::px(0.)
        };
        let remaining = self.viewport.width - left;
        let max = if self.viewport.width < size::NARROW_WINDOW {
            remaining - size::HIT_MIN
        } else {
            remaining - size::PANE_MIN_W
        };
        self.browser_width
            .clamp(size::SIDE_PANEL.min(max), max.max(size::HIT_MIN))
    }

    pub(super) fn resize_browser(&mut self, change: gpui::Pixels, cx: &mut Context<Self>) {
        self.browser_width = (self.browser_width(cx) + change).max(size::SIDE_PANEL);
        self.follow_tabs(cx);
        cx.notify();
    }

    pub(super) fn browser_split(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let color = cx.theme().bg_active;
        div()
            .id("browser-resize")
            .absolute()
            .left(-size::HIT_MIN / 2.)
            .top_0()
            .bottom_0()
            .w(size::HIT_MIN)
            .occlude()
            .cursor_col_resize()
            .flex()
            .justify_center()
            .child(
                div()
                    .h_full()
                    .w(size::RING)
                    .group_hover("browser-resize", |s| s.bg(color)),
            )
            .group("browser-resize")
            // GPUI needs a render entity for a drag; the payload is a zero-sized tag.
            .on_drag(BrowserResize, |drag, _, _, cx| cx.new(|_| *drag))
            .on_click(cx.listener(|this, e: &gpui::ClickEvent, _, cx| {
                if e.click_count() >= 2 {
                    this.browser_width = size::SIDE_PANEL;
                    this.follow_tabs(cx);
                    cx.notify();
                }
            }))
    }

    pub(super) fn move_browser(
        &mut self,
        e: &DragMoveEvent<BrowserResize>,
        cx: &mut Context<Self>,
    ) {
        if e.dragged_item().is::<BrowserResize>() {
            self.browser_width = (self.viewport.width - e.event.position.x).max(size::SIDE_PANEL);
            self.follow_tabs(cx);
            cx.notify();
        }
    }
}
