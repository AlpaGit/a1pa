//! Keyboard focus: Tab navigation and a focus-visible signal.
//!
//! GPUI 0.2.2 has no `:focus-visible`: a focusable element is focused by a click as well as by
//! Tab. Showing a ring after every click would be noise, so components show it only while the
//! last input was the keyboard. Keystrokes switch to keyboard mode (intercepted before dispatch,
//! so the frame that Tab triggers already knows); components switch back to pointer mode on mouse
//! down.

use gpui::{
    App, Div, Global, InteractiveElement, KeyBinding, Pixels, Styled, Window, actions, div,
};

use crate::theme::{ActiveTheme, size};

actions!(
    focus,
    [
        /// Moves focus to the next tab stop.
        FocusNext,
        /// Moves focus to the previous tab stop.
        FocusPrevious
    ]
);

#[derive(Default)]
struct Modality {
    keyboard: bool,
}

impl Global for Modality {}

/// Tab and Shift+Tab.
pub(crate) fn bind(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("tab", FocusNext, None),
        KeyBinding::new("shift-tab", FocusPrevious, None),
    ]);
}

pub(crate) fn init(cx: &mut App) {
    cx.set_global(Modality::default());
    // Detached on purpose: the observer lives as long as the app.
    cx.intercept_keystrokes(|_, window, cx| {
        let modality = cx.global_mut::<Modality>();
        if !modality.keyboard {
            modality.keyboard = true;
            window.refresh();
        }
    })
    .detach();
}

/// True while focus should be drawn: the last input came from the keyboard.
pub fn focus_visible(cx: &App) -> bool {
    cx.try_global::<Modality>().is_some_and(|m| m.keyboard)
}

/// Records that the pointer was used, which hides focus rings until the next keystroke.
pub fn note_pointer(window: &mut Window, cx: &mut App) {
    if let Some(modality) = cx.try_global::<Modality>()
        && modality.keyboard
    {
        cx.global_mut::<Modality>().keyboard = false;
        window.refresh();
    }
}

/// Wires Tab and Shift+Tab to focus traversal. Put it on the root element of each window.
pub trait FocusNavigation: InteractiveElement + Sized {
    /// Also hides focus rings as soon as the pointer is used anywhere in the window. Heard on the
    /// way down, before any element: one that stops a press from bubbling still leaves the
    /// pointer noted, and the focus a press gives is never taken for the keyboard's.
    fn focus_navigation(self) -> Self {
        self.on_action(|_: &FocusNext, window, _| window.focus_next())
            .on_action(|_: &FocusPrevious, window, _| window.focus_prev())
            .capture_any_mouse_down(|_, window, cx| note_pointer(window, cx))
    }
}

impl<E: InteractiveElement> FocusNavigation for E {}

/// A ring drawn just outside its parent, which must be `relative()`. It has no hitbox, so it never
/// steals the pointer, and it takes no layout space, so showing it moves nothing.
pub fn focus_ring(parent_radius: Pixels, cx: &App) -> Div {
    let offset = size::RING + size::RING_GAP;
    div()
        .absolute()
        .top(-offset)
        .left(-offset)
        .right(-offset)
        .bottom(-offset)
        .rounded(parent_radius + offset)
        .border(size::RING)
        .border_color(cx.theme().focus_ring)
}
