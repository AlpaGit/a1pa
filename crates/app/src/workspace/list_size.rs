//! The list's width: dragged at its right edge (a double click gives its own width back), or
//! changed from the palette, and kept in the settings a moment after the last change.

use std::time::Duration;

use alpaa_ui::{ActiveTheme, size};
use gpui::{
    AppContext, Context, DragMoveEvent, InteractiveElement, IntoElement, ParentElement, Pixels,
    Render, StatefulInteractiveElement, Styled, Window, div, px,
};

use super::Workspace;

/// Copy: a resize gesture carries only its tag, never the list's content.
#[derive(Clone, Copy)]
pub(super) struct ListResize;

impl Render for ListResize {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        gpui::Empty
    }
}

/// How long the width waits, unchanged, before the settings keep it: a drag writes once.
const SETTLE: Duration = Duration::from_millis(400);

impl Workspace {
    /// The list's width as the settings keep it (its own, if none).
    pub(super) fn kept_list_width(width: Option<u32>) -> Pixels {
        // In range: a width in logical pixels, a few hundred.
        width.map_or(size::SIDEBAR, |w| px(w as f32))
    }

    /// The list's width now, in this window.
    pub(super) fn list_width(&self) -> Pixels {
        shown_width(self.list_width, self.viewport.width)
    }

    pub(super) fn resize_list(&mut self, change: Pixels, cx: &mut Context<Self>) {
        self.list_width = (self.list_width() + change).clamp(size::SIDEBAR_MIN, size::SIDEBAR_MAX);
        self.keep_list_width(cx);
    }

    /// The handle on the list's right edge, half over the page, as the browser's.
    pub(super) fn list_split(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let color = cx.theme().bg_active;
        div()
            .id("list-resize")
            .absolute()
            .right(-size::HIT_MIN / 2.)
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
                    .group_hover("list-resize", |s| s.bg(color)),
            )
            .group("list-resize")
            // GPUI needs a render entity for a drag; the payload is a zero-sized tag.
            .on_drag(ListResize, |drag, _, _, cx| cx.new(|_| *drag))
            .on_click(cx.listener(|this, e: &gpui::ClickEvent, _, cx| {
                if e.click_count() >= 2 {
                    this.list_width = size::SIDEBAR;
                    this.keep_list_width(cx);
                }
            }))
    }

    pub(super) fn move_list(&mut self, e: &DragMoveEvent<ListResize>, cx: &mut Context<Self>) {
        if e.dragged_item().is::<ListResize>() {
            self.list_width =
                (e.event.position.x - e.bounds.left()).clamp(size::SIDEBAR_MIN, size::SIDEBAR_MAX);
            self.keep_list_width(cx);
        }
    }

    /// The list redrawn at its new width, and the settings told once it stops changing.
    fn keep_list_width(&mut self, cx: &mut Context<Self>) {
        cx.notify();
        self._list_kept = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SETTLE).await;
            let _ = this.update(cx, |this, cx| {
                // The width asked, not the one this window leaves it: a list made wide stays
                // wide once the window is, also after a restart.
                let width = this.list_width;
                // In range by the clamp of every change: a few hundred logical pixels; nothing
                // written at the list's own width.
                let kept = (width != size::SIDEBAR).then(|| f32::from(width).round() as u32);
                let engine = &this.model.read(cx).engine;
                if engine.list_width() != kept {
                    engine.set_config(|c| c.list_width = kept);
                }
            });
        }));
    }
}

/// The list's width in a window `window` wide, `asked` as the user left it: between its bounds,
/// never so wide that the page beside it loses its least width, and in a narrow window never
/// past its own width.
fn shown_width(asked: Pixels, window: Pixels) -> Pixels {
    let most = if window < size::NARROW_WINDOW {
        size::SIDEBAR
    } else {
        // Never under the list's own width, so the bounds of the clamp below stay in order.
        (window - size::PANE_MIN_W).clamp(size::SIDEBAR, size::SIDEBAR_MAX)
    };
    asked.clamp(size::SIDEBAR_MIN, most)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_narrow_window_keeps_the_list_at_its_own_width_at_most() {
        assert_eq!(shown_width(px(480.), px(700.)), size::SIDEBAR);
        assert_eq!(shown_width(px(220.), px(700.)), px(220.));
    }

    #[test]
    fn a_wide_window_leaves_the_page_its_least_width() {
        assert_eq!(shown_width(px(480.), px(800.)), px(800.) - size::PANE_MIN_W);
        assert_eq!(shown_width(px(480.), px(1400.)), px(480.));
        assert_eq!(shown_width(px(100.), px(1400.)), size::SIDEBAR_MIN);
    }
}
