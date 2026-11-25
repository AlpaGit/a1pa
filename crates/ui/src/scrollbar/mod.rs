//! Scrollbars the pointer can take, over the right edge of what scrolls.
//!
//! At rest nothing shows (AGENTS.md §3, the calm first). A thin thumb shows while the pointer is
//! over the area, and for a moment after the view moves on the user's account; reaching the edge
//! widens it into a target the pointer takes easily. Dragging the thumb moves the view with the
//! pointer; a press in the gutter pages toward it, again and again while held, until the thumb
//! reaches the pointer; Shift and a press brings the thumb under the pointer at once. The bar
//! takes no room: nothing moves when it shows (`element`). The arithmetic is pure (`geometry`).
//!
//! An area says where it is and moves itself (`Scrolled`): a scroll handle and a list in pixels,
//! a conversation in its messages, so that a long one never loads its history to place it.

mod element;
mod geometry;

use gpui::{
    App, Bounds, ListOffset, ListState, Pixels, ScrollHandle, UniformListScrollHandle, Window,
    point, px,
};

pub use element::{Barred, Scrollbar, Scrollbars};
pub use geometry::Span;

/// Where a scrolled area is, and where its view stands. Copied: a few numbers, read at each
/// frame.
#[derive(Clone, Copy, Debug)]
pub struct Place {
    /// The area in the window: the bar runs down its right edge.
    pub bounds: Bounds<Pixels>,
    pub span: Span,
    /// The view moves on its own (a conversation following its end while a reply comes in):
    /// such a move does not show the bar.
    pub on_its_own: bool,
}

/// What a scrollbar reads and moves.
pub trait Scrolled: 'static {
    /// Where the area is and stands; None before it is laid out, or once it is gone.
    fn place(&self, cx: &App) -> Option<Place>;

    /// Moves the view to `offset`, in the area's units (`Span`).
    fn go_to(&self, offset: f32, window: &mut Window, cx: &mut App);

    /// A page toward the end (`after`) or the start, from a press in the gutter.
    fn page(&self, after: bool, window: &mut Window, cx: &mut App) {
        if let Some(place) = self.place(cx) {
            self.go_to(geometry::paged(place.span, after), window, cx);
        }
    }

    /// The thumb taken (true) or let go: a place kept on letting go is kept now.
    fn held(&self, _held: bool, _window: &mut Window, _cx: &mut App) {}

    /// Which area it moves now, when the same bar may move another later (a view showing
    /// another conversation): a press held on one is let go when the other comes.
    fn key(&self) -> u64 {
        0
    }
}

/// A container that scrolls (`overflow_y_scroll` with `track_scroll`), in pixels.
impl Scrolled for ScrollHandle {
    fn place(&self, _: &App) -> Option<Place> {
        let bounds = self.bounds();
        let viewport = f32::from(bounds.size.height);
        Some(Place {
            bounds,
            span: Span {
                content: viewport + f32::from(self.max_offset().height),
                viewport,
                offset: -f32::from(self.offset().y),
            },
            on_its_own: false,
        })
    }

    fn go_to(&self, offset: f32, window: &mut Window, _: &mut App) {
        let at = self.offset();
        self.set_offset(point(at.x, px(-offset)));
        window.refresh();
    }
}

/// A uniform list scrolls as the container it is.
impl Scrolled for UniformListScrollHandle {
    fn place(&self, cx: &App) -> Option<Place> {
        // Borrowed for the read only.
        self.0.borrow().base_handle.place(cx)
    }

    fn go_to(&self, offset: f32, window: &mut Window, cx: &mut App) {
        // Borrowed for the move only: it touches the container's offset, never the list's state.
        self.0.borrow().base_handle.go_to(offset, window, cx);
    }
}

/// A list of rows, in rows: GPUI counts only the rows it has measured (those the view has
/// neared), so its pixels would say a list opened at its top fits. Its view stands at the row
/// under its top and how far into it, and shows the rows down to its bottom; a row is reached
/// by its index, whatever was measured.
impl Scrolled for ListState {
    fn place(&self, _: &App) -> Option<Place> {
        let bounds = self.viewport_bounds();
        let count = self.item_count();
        let top = self.logical_scroll_top();
        // Following its end, the list holds no top: it shows its last rows.
        let first = top.item_ix.min(count.checked_sub(1)?);
        let into = |ix: usize, y: Pixels| -> Option<f32> {
            let row = self.bounds_for_item(ix)?;
            (row.size.height > px(0.)).then(|| ((y - row.top()) / row.size.height).clamp(0., 1.))
        };
        // The rows in view, from the top one down past the view's bottom (a dozen or so).
        let mut last = first;
        while last + 1 < count
            && self
                .bounds_for_item(last)
                .is_some_and(|row| row.bottom() < bounds.bottom())
        {
            last += 1;
        }
        // Row indexes as a position: exact far beyond any list's length.
        let start = first as f32 + into(first, bounds.top()).unwrap_or(0.);
        let end = last as f32 + into(last, bounds.bottom()).unwrap_or(1.);
        let at_end = top.item_ix >= count
            || self.scroll_px_offset_for_scrollbar().y <= -self.max_offset_for_scrollbar().height;
        let viewport = (end - start).max(f32::EPSILON);
        Some(Place {
            bounds,
            span: Span {
                content: count as f32,
                viewport,
                offset: if at_end {
                    count as f32 - viewport
                } else {
                    start
                },
            },
            on_its_own: false,
        })
    }

    fn go_to(&self, offset: f32, window: &mut Window, _: &mut App) {
        let count = self.item_count();
        let at = offset.max(0.);
        // In range: a row's index, below the count.
        let ix = (at.floor() as usize).min(count.saturating_sub(1));
        let into = self.bounds_for_item(ix).map_or(px(0.), |row| {
            row.size.height * (at - ix as f32).clamp(0., 1.)
        });
        self.scroll_to(ListOffset {
            item_ix: ix,
            offset_in_item: into,
        });
        window.refresh();
    }
}
