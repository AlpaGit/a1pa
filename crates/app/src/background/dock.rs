//! The sign of a1pa working with its window closed, on macOS: the Dock. Closing hides the app
//! (as Cmd+H does) instead of quitting, its icon staying in the Dock; the Dock's menu says what
//! keeps a1pa working and offers "Open a1pa" (the system adds its own Quit); a click on the Dock
//! icon (the system unhides the app), the menu's Open, or coming back to the app by Cmd+Tab (the
//! window active again, `back_in_front`) opens it. No balloon: the Dock shows where a1pa is.
//!
//! Only GPUI's own calls, the same on every system: this module is built everywhere (so every
//! build checks it), and used on macOS (and the systems with no sign of their own, where
//! `can_show` keeps the window from ever hiding).

use gpui::{App, MenuItem, Window};
use tokio::sync::mpsc::UnboundedReceiver;

use super::Asked;
use crate::actions::OpenA1pa;

/// The Dock's menu says `line` and offers Open: always taken (the Dock is always there).
pub(super) fn show(
    _: Option<&Window>,
    line: &str,
    _first: Option<(String, String)>,
    cx: &mut App,
) -> bool {
    update(line, cx);
    true
}

/// The Dock's menu says `line` now. GPUI 0.2.2 has no item that is only shown: the line opens
/// a1pa too. Each menu set keeps its actions in GPUI's list for the run (a few bytes per change of
/// what keeps a1pa, only while it is hidden).
pub(super) fn update(line: &str, cx: &mut App) {
    use alpaa_engine::background::said;
    cx.set_dock_menu(vec![
        // Owned: the menu keeps its words.
        MenuItem::action(line.to_string(), OpenA1pa),
        MenuItem::action(said::bg_open().to_string(), OpenA1pa),
    ]);
}

/// The Dock's menu goes back to the system's own.
pub(super) fn remove(cx: &mut App) {
    cx.set_dock_menu(Vec::new());
}

/// Nothing to take down before the app quits: the Dock's menu goes with it.
pub(super) fn remove_now() {}

/// A script's `close:` is played on Windows and X11 only.
pub(super) fn ask_close(_: &Window, _: &mut App) {
    crate::notify::logged("background: close is not played on this system");
}

/// The app hidden, or shown and brought forward again (activating a hidden app unhides it). A
/// capture never hides the app nor takes the focus.
pub(super) fn set_shown(_: &Window, shown: bool, cx: &mut App) {
    if crate::notify::scripted() {
        return;
    }
    match shown {
        false => cx.hide(),
        true => cx.activate(true),
    }
}

/// Activating the app always brings it back.
pub(super) fn stays_until_active(_: &App) -> bool {
    false
}

/// The window's coming back is heard as it becomes active (`back_in_front`), never asked here.
pub(super) fn window_shown() -> bool {
    false
}

/// The Dock's clicks come as an action (`OpenA1pa`) and through `on_reopen`, not as asks.
pub(super) fn asked() -> Option<UnboundedReceiver<Asked>> {
    None
}
