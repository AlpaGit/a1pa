//! A click of the middle button on an element: its press and its release there, the press not
//! dragged into autoscroll. A pane's tab or title closes, a conversation's row opens beside.
//! GPUI's own click is the left button's. The press goes on to what holds the element, so that
//! a press dragged on a row of a list that scrolls still scrolls it; the click ends the
//! autoscroll its press began.

use gpui::{
    App, BorrowAppContext, ElementId, InteractiveElement, MouseButton, MouseUpEvent, Window,
};

use super::drive::{Autoscroll, stop};

/// An element that does something on a click of the middle button.
pub trait MiddleClick: InteractiveElement + Sized {
    /// `id` tells this element apart from the others with a middle click in the window (its
    /// press and its release must land on the same one).
    fn on_middle_click(
        self,
        id: impl Into<ElementId>,
        listener: impl Fn(&MouseUpEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        let id = id.into();
        // Shared: the press notes the id the release compares (a name or a number, no copy of
        // its text).
        let pressed = id.clone();
        self.on_mouse_down(MouseButton::Middle, move |event, _, cx| {
            if cx.has_global::<Autoscroll>() {
                // Shared again: kept by the press until its release.
                let id = pressed.clone();
                let at = event.position;
                cx.update_global(|a: &mut Autoscroll, _| a.clicked = Some((id, at)));
            }
        })
        .on_mouse_up(MouseButton::Middle, move |event, window, cx| {
            let ours = cx.has_global::<Autoscroll>()
                && cx.update_global(|a: &mut Autoscroll, _| {
                    let ours = a.clicked.as_ref().is_some_and(|(on, _)| *on == id);
                    if ours {
                        a.clicked = None;
                    }
                    ours
                });
            if !ours {
                return;
            }
            stop(window, cx);
            listener(event, window, cx);
            cx.stop_propagation();
        })
    }
}

impl<E: InteractiveElement> MiddleClick for E {}
