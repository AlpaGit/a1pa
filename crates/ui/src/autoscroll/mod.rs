//! Autoscroll: a press of the middle button on an area that scrolls, then the pointer drives it.
//!
//! A marker shows where the button went down, with the ways the area can still go; moving the
//! pointer away from it scrolls that way, faster the farther it goes, past a small dead zone
//! (`motion`). A quick click keeps the mode until the next press, key or turn of the wheel; a
//! press dragged past the dead zone ends on release. Escape ends it without reaching anything
//! else; any other key ends it and is typed as usual. The window losing focus ends it too.
//!
//! One piece drives every area: an area says what scrolls (`.autoscroll(&handle)` on the element
//! that takes the press, or `start` from its own listener), and the window's root draws
//! `layer` first, which hears the pointer before anything else while the mode lasts, sets the
//! cursor and draws the marker over everything. A press that something inside the area keeps
//! (a link: a middle click opens it) never starts it.
//!
//! Work only while it runs: a step at the start of each frame (`drive`), nothing of its own
//! allocated per frame; idle, the layer's listeners return at once.
//!
//! The same driver scrolls an area while a drag goes past its edge (`drag_at`: a selection
//! dragged above or below the thread), and tells a middle click from a middle press
//! (`MiddleClick`: a pane's tab closes, a row opens beside, a press dragged on it scrolls).

mod click;
mod drive;
mod edge;
mod marker;
mod motion;

use gpui::{
    App, InteractiveElement, ListState, MouseButton, Pixels, Point, ScrollHandle,
    UniformListScrollHandle, Window, point, px,
};

pub use click::MiddleClick;
pub(crate) use drive::init;
pub use drive::layer;
pub use edge::{Follow, drag_at};

/// The ways an area can still go: toward its start (up) and toward its end (down). Copied (two
/// booleans): read from the running state for the marker, and compared at each frame.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Room {
    pub up: bool,
    pub down: bool,
}

impl Room {
    /// From how far an area is from its start and from its end (half a pixel is none).
    pub fn between(from_start: Pixels, to_end: Pixels) -> Self {
        Room {
            up: from_start > px(0.5),
            down: to_end > px(0.5),
        }
    }

    fn any(self) -> bool {
        self.up || self.down
    }
}

/// What autoscroll moves.
pub trait Scroller: 'static {
    /// Moves the area `dy` toward its start (toward its end when negative), never past either,
    /// and says the room it has left; `dy` is zero to only ask. None once the scroller can tell
    /// the area is gone (the thread: its view closed or another conversation shown; a field: its
    /// view closed): autoscroll ends. A scroll handle or a list's state cannot tell: GPUI 0.2.2
    /// gives them neither an identity nor a mark of being drawn, and a uniform list takes no child
    /// that could say it. An area hidden by the user goes by a press or a key, which end
    /// autoscroll first; one that goes on its own (rare) leaves it on until the next press, key,
    /// turn of the wheel or loss of focus.
    fn scroll(&self, dy: Pixels, window: &mut Window, cx: &mut App) -> Option<Room>;

    /// Autoscroll ended: what keeps a place keeps this one now.
    fn ended(&self, _window: &mut Window, _cx: &mut App) {}
}

/// A container that scrolls (`overflow_y_scroll` with `track_scroll`): its offset runs from 0 at
/// the top down to minus its largest one.
impl Scroller for ScrollHandle {
    fn scroll(&self, dy: Pixels, window: &mut Window, _: &mut App) -> Option<Room> {
        let max = self.max_offset().height.max(px(0.));
        let at = self.offset();
        let y = (at.y + dy).clamp(-max, px(0.));
        if y != at.y {
            self.set_offset(point(at.x, y));
            window.refresh();
        }
        Some(Room::between(-y, y + max))
    }
}

/// A uniform list scrolls as the container it is.
impl Scroller for UniformListScrollHandle {
    fn scroll(&self, dy: Pixels, window: &mut Window, cx: &mut App) -> Option<Room> {
        // Borrowed for the move only: it touches the container's offset, never the list's state.
        self.0.borrow().base_handle.scroll(dy, window, cx)
    }
}

/// A list of rows: from the top of what it has measured to the end of it (rows not measured yet
/// come as the view nears them).
impl Scroller for ListState {
    fn scroll(&self, dy: Pixels, window: &mut Window, _: &mut App) -> Option<Room> {
        let max = self.max_offset_for_scrollbar().height;
        let top = -self.scroll_px_offset_for_scrollbar().y;
        let to = (top - dy).clamp(px(0.), max.max(top));
        if to != top {
            self.scroll_by(to - top);
            window.refresh();
        }
        Some(Room::between(to, max - to))
    }
}

/// Starts autoscroll on `scroller` from a middle press at `at` (window coordinates), if it can
/// scroll at all. True when it started: the press then goes no further.
pub fn start(
    scroller: impl Scroller,
    at: Point<Pixels>,
    window: &mut Window,
    cx: &mut App,
) -> bool {
    match scroller.scroll(px(0.), window, cx) {
        Some(room) if room.any() => {
            // Allocated once per press: what moves, kept while the mode lasts.
            drive::begin(Box::new(scroller), room, at, window, cx);
            true
        }
        _ => false,
    }
}

/// An element whose middle press starts autoscroll, unless something inside it keeps the press.
pub trait Autoscroll: InteractiveElement + Sized {
    fn autoscroll<S: Scroller + Clone>(self, scroller: &S) -> Self {
        // Shared: a handle on the area's scroll state (an `Rc`), for its press.
        let scroller = scroller.clone();
        self.on_mouse_down(MouseButton::Middle, move |event, window, cx| {
            // Shared again: the press's own handle, kept while the mode lasts.
            if start(scroller.clone(), event.position, window, cx) {
                cx.stop_propagation();
            }
        })
    }
}

impl<E: InteractiveElement> Autoscroll for E {}
