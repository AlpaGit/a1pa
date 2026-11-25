//! The field under the middle button's autoscroll (`crate::autoscroll`), when its text is taller
//! than its box.

use gpui::{App, Context, Pixels, WeakEntity, Window, px};

use super::TextArea;
use crate::autoscroll::{Room, Scroller};

/// The field autoscroll moves.
pub(super) struct Field(pub(super) WeakEntity<TextArea>);

impl Scroller for Field {
    fn scroll(&self, dy: Pixels, _: &mut Window, cx: &mut App) -> Option<Room> {
        self.0
            .update(cx, |input, cx| input.pan_by(dy, cx))
            .ok()
            .flatten()
    }
}

impl TextArea {
    /// Moves the content `dy` toward its start, and the room it leaves each way; None before the
    /// field is laid out.
    fn pan_by(&mut self, dy: Pixels, cx: &mut Context<Self>) -> Option<Room> {
        let (Some(layout), Some(bounds)) = (self.last_layout.as_ref(), self.last_bounds) else {
            return None;
        };
        let max = (layout.content_height() - bounds.size.height).max(px(0.));
        let to = (self.scroll_y - dy).clamp(px(0.), max);
        if to != self.scroll_y {
            self.scroll_y = to;
            cx.notify();
        }
        Some(Room::between(to, max - to))
    }
}
