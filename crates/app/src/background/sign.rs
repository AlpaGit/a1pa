//! The sign of each platform (`os`, the same calls on each). In a capture or a script, none
//! reaches the system: what it would say goes to the script's log, and the window is only hidden
//! from the screen of no one.

use gpui::{App, Window};
use tokio::sync::mpsc::UnboundedReceiver;

use super::Asked;

#[cfg(not(any(windows, target_os = "linux")))]
use super::dock as os;
#[cfg(target_os = "linux")]
use super::sign_linux as os;
#[cfg(windows)]
use super::sign_windows as os;

/// The sign is pretended: a capture or a script runs, and did not ask for the real one.
fn pretended() -> bool {
    crate::notify::scripted() && std::env::var_os("A1PA_NOTIFY_REAL").is_none()
}

/// Whether this platform shows a sign: the window hides behind one only there (on Linux, only
/// once the tray took it, `show`).
pub(super) fn can_show() -> bool {
    cfg!(any(windows, target_os = "linux", target_os = "macos"))
}

/// The sign shows `line` (and `first`, a balloon, once): whether the system took it. No
/// window: a1pa runs with none yet (the command line's background mode), none to hide.
pub(super) fn show(
    window: Option<&Window>,
    line: &str,
    first: Option<(String, String)>,
    cx: &mut App,
) -> bool {
    if pretended() {
        // Allocated: the script's log line, once per sign shown.
        crate::notify::logged(&format!("background: {line}"));
        return true;
    }
    os::show(window, line, first, cx)
}

pub(super) fn update(line: &str, cx: &mut App) {
    if pretended() {
        // Allocated: as above, once per change of what keeps a1pa.
        crate::notify::logged(&format!("background: {line}"));
        return;
    }
    os::update(line, cx);
}

pub(super) fn remove(cx: &mut App) {
    match pretended() {
        true => crate::notify::logged("background: gone"),
        false => os::remove(cx),
    }
}

pub(super) fn remove_now() {
    match pretended() {
        true => crate::notify::logged("background: gone"),
        false => os::remove_now(),
    }
}

pub(super) fn ask_close(window: &Window, cx: &mut App) {
    os::ask_close(window, cx);
}

/// The window hidden, or shown again: in a capture, only from the screen of no one.
pub(super) fn set_shown(window: &Window, shown: bool, cx: &mut App) {
    os::set_shown(window, shown, cx);
}

/// Showing the window is only a request the system may refuse: the sign stays until the
/// window is active again.
pub(super) fn stays_until_active(cx: &App) -> bool {
    os::stays_until_active(cx)
}

pub(super) fn window_shown() -> bool {
    os::window_shown()
}

pub(super) fn asked() -> Option<UnboundedReceiver<Asked>> {
    os::asked()
}
