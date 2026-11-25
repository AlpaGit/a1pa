//! A vertical scroll container with the scrollbar the pointer takes (`crate::scrollbar`).
//!
//! GPUI 0.2.2 scrolls `overflow_y_scroll` elements but paints no scrollbar. Long lists should use
//! `list` / `uniform_list` instead (AGENTS.md §7).

use gpui::{
    AnyElement, App, ElementId, InteractiveElement, IntoElement, ParentElement, RenderOnce,
    ScrollHandle, StatefulInteractiveElement, Styled, Window, div,
};

use crate::autoscroll::Autoscroll;
use crate::scrollbar::Scrollbars;

#[derive(IntoElement)]
pub struct ScrollArea {
    id: ElementId,
    handle: Option<ScrollHandle>,
    children: Vec<AnyElement>,
}

impl ScrollArea {
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            id: id.into(),
            handle: None,
            children: Vec::new(),
        }
    }

    /// Uses the caller's handle, to scroll programmatically. Otherwise one is kept internally.
    pub fn track_scroll(mut self, handle: &ScrollHandle) -> Self {
        // Shared: the caller's scroll state (an `Rc`).
        self.handle = Some(handle.clone());
        self
    }
}

impl ParentElement for ScrollArea {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl RenderOnce for ScrollArea {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let handle = match self.handle {
            Some(handle) => handle,
            // Shared: the handle kept for this area (an `Rc`), and its id (a name or a number).
            None => window
                .use_keyed_state(self.id.clone(), cx, |_, _| ScrollHandle::new())
                .read(cx)
                .clone(),
        };
        // Shared: the area's id names its bar too (a name or a number, no copy of its text).
        let bar = self.id.clone();
        div()
            .id(self.id)
            .size_full()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&handle)
            .autoscroll(&handle)
            .scrollbar(bar, &handle)
            .children(self.children)
    }
}
