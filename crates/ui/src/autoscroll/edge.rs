//! A drag past an area's edge (a selection dragged above or below the thread): the area scrolls
//! that way while the pointer stays out, faster the farther it is (`motion::edge_speed`), and
//! the drag goes on under the still pointer as the area moves (its `follow`). The driver's
//! frames step it; it draws nothing and keeps no input from anything else.

use std::time::Instant;

use gpui::{
    AnyWindowHandle, App, BorrowAppContext, MouseButton, MouseMoveEvent, Pixels, Point, Window, px,
};

use super::Scroller;
use super::drive::Autoscroll;
use super::motion::{Travel, edge_speed};

/// What a drag does when the area moved under the pointer: goes on to what is under it now.
pub type Follow = fn(Point<Pixels>, &mut Window, &mut App);

/// A drag past an edge, while it scrolls.
pub(super) struct Edge {
    scroller: Box<dyn Scroller>,
    follow: Follow,
    window: AnyWindowHandle,
    /// The area's top and bottom, and the pointer (window coordinates).
    top: Pixels,
    bottom: Pixels,
    pointer: Point<Pixels>,
    travel: Travel,
    stepped: Instant,
    /// As for the middle button's: a window a script drives without the focus keeps it.
    had_focus: bool,
}

impl Edge {
    /// How far past an edge the pointer is (negative above the top, zero over the area).
    fn past(&self) -> f32 {
        let y = self.pointer.y;
        f32::from(if y < self.top {
            y - self.top
        } else if y > self.bottom {
            y - self.bottom
        } else {
            px(0.)
        })
    }
}

/// What a frame's step leaves to do.
pub(super) enum EdgeStep {
    /// Step again at the next frame; when the area moved, the drag to go on at the pointer.
    Again(Option<(Follow, Point<Pixels>)>),
    /// It ends (the window lost the focus, the area is gone).
    End,
    /// Nothing: none runs in this window.
    Stop,
}

/// A drag of the left button at `pointer` over an area from `top` to `bottom` (window
/// coordinates): past either edge, the area scrolls that way until the pointer comes back over
/// it, the button is let go, another is pressed or the window loses the focus. `scroller` makes
/// what moves, once, when it starts; `follow` takes the drag on as the area moves.
pub fn drag_at<S: Scroller>(
    pointer: Point<Pixels>,
    top: Pixels,
    bottom: Pixels,
    scroller: impl FnOnce(&App) -> S,
    follow: Follow,
    window: &mut Window,
    cx: &mut App,
) {
    let here = window.window_handle();
    let Some(a) = cx.try_global::<Autoscroll>() else {
        return;
    };
    let runs = a.edge.as_ref().is_some_and(|e| e.window == here);
    if !runs && (top..=bottom).contains(&pointer.y) {
        return;
    }
    // Allocated once a drag goes out: what moves, kept while it scrolls.
    let made: Option<Box<dyn Scroller>> = (!runs).then(|| Box::new(scroller(cx)) as _);
    let had_focus = window.is_window_active();
    let wait = cx.update_global(|a: &mut Autoscroll, _| {
        match (made, a.edge.as_mut()) {
            // The area may have moved or changed size since: its edges as drawn now.
            (None, Some(edge)) => {
                edge.top = top;
                edge.bottom = bottom;
                return false;
            }
            (Some(scroller), _) => {
                a.edge = Some(Edge {
                    scroller,
                    follow,
                    window: here,
                    top,
                    bottom,
                    pointer,
                    travel: Travel::default(),
                    stepped: Instant::now(),
                    had_focus,
                });
            }
            (None, None) => return false,
        }
        a.wait_in(here)
    });
    if wait {
        window.on_next_frame(super::drive::step);
    }
}

/// The step of a frame for the drag past an edge running in `here`, if one does.
pub(super) fn step(
    a: &mut Autoscroll,
    here: AnyWindowHandle,
    window: &mut Window,
    cx: &mut App,
) -> EdgeStep {
    let Some(edge) = a.edge.as_mut().filter(|e| e.window == here) else {
        return EdgeStep::Stop;
    };
    if edge.had_focus && !window.is_window_active() {
        return EdgeStep::End;
    }
    let now = Instant::now();
    let dt = now.saturating_duration_since(edge.stepped).as_secs_f32();
    edge.stepped = now;
    let by = edge
        .travel
        .advance(edge_speed(edge.past()), dt, window.scale_factor());
    // Above the top, the area moves toward its start.
    match edge.scroller.scroll(px(-by), window, cx) {
        Some(_) if by != 0. => EdgeStep::Again(Some((edge.follow, edge.pointer))),
        Some(_) => EdgeStep::Again(None),
        None => EdgeStep::End,
    }
}

/// Ends the drag past an edge where it runs: the area keeps its place.
pub(super) fn end(window: &mut Window, cx: &mut App) {
    let edge = cx.update_global(|a: &mut Autoscroll, _| a.edge.take());
    if let Some(edge) = edge {
        edge.scroller.ended(window, cx);
    }
}

/// Ends it if it runs in this window (the button let go).
pub(super) fn end_in(window: &mut Window, cx: &mut App) {
    if runs_in(window, cx) {
        end(window, cx);
    }
}

/// Another press while it runs ends it.
pub(super) fn heard_press(window: &mut Window, cx: &mut App) {
    end_in(window, cx);
}

/// The pointer moved: noted; back over the area, or the button let go out of the window (no
/// release came), it ends.
pub(super) fn moved(event: &MouseMoveEvent, window: &mut Window, cx: &mut App) {
    if !runs_in(window, cx) {
        return;
    }
    let over = cx.update_global(|a: &mut Autoscroll, _| {
        a.edge.as_mut().is_some_and(|edge| {
            edge.pointer = event.position;
            edge.past() == 0.
        })
    });
    if over || event.pressed_button != Some(MouseButton::Left) {
        end(window, cx);
    }
}

fn runs_in(window: &Window, cx: &App) -> bool {
    let here = window.window_handle();
    cx.try_global::<Autoscroll>()
        .and_then(|a| a.edge.as_ref())
        .is_some_and(|e| e.window == here)
}
