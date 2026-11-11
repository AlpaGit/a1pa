//! The window on screen. It stays out of sight until its first frame is drawn: no flash of an
//! empty or see-through window before the theme's background (AGENTS.md §8). And what animates
//! asks whether it is shown at all: a minimized or hidden window draws nothing.
//!
//! On Windows the system is told not to compose the window (cloaked) while it draws that frame;
//! elsewhere the window is shown as GPUI shows it.

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use gpui::{App, Window};

/// The window's first frame has been presented (`mark_shown`).
static SHOWN: AtomicBool = AtomicBool::new(false);

/// Called once the window's first frame is on screen.
pub fn mark_shown() {
    SHOWN.store(true, Ordering::Relaxed);
}

/// Whether the window's first frame is on screen. Until then what costs a long layout (a long
/// conversation's messages) waits a frame: the window shows its chrome and the composer first
/// (AGENTS.md §8: interactive in less than 500 ms). Always under test, where no window draws.
pub fn first_frame_shown() -> bool {
    cfg!(test) || SHOWN.load(Ordering::Relaxed)
}

/// Longest a window stays cloaked if no frame comes (a window started hidden draws none): it is
/// never left invisible.
const LATEST: Duration = Duration::from_secs(1);

/// Hides the window from the screen until its first frame has been presented. Call it while the
/// window is built, before that frame: GPUI has shown it a moment before, and the compositor shows
/// nothing of it until it is uncloaked. (Showing it ourselves later would go through GPUI's
/// activation, which presses a synthetic Alt key system-wide.)
pub fn until_first_frame(window: &mut Window, cx: &mut App) {
    if !platform::cloak(window, true) {
        return;
    }
    // A frame callback runs before its frame is drawn: the second one runs once the first frame
    // has been presented.
    window.on_next_frame(|window, _| {
        window.on_next_frame(|window, _| {
            platform::cloak(window, false);
        });
    });
    let handle = window.window_handle();
    cx.spawn(async move |cx| {
        cx.background_executor().timer(LATEST).await;
        let _ = handle.update(cx, |_, window, _| platform::cloak(window, false));
    })
    .detach();
}

/// Once the window's first frame has been presented (a real image, never a timer): a run on
/// trial has shown itself, and passes a few seconds later (`alpaa_engine::versions`, which waits
/// on a thread of its own, never this one).
pub fn trial_on_first_frame(window: &Window) {
    window.on_next_frame(|window, _| {
        window.on_next_frame(|_, _| alpaa_engine::versions::started());
    });
}

/// A capture's run (`A1PA_CAPTURE`, set by `tools/screenshot.ps1`), on a system where its window
/// can be kept from the user: it is then built hidden (`show: false`) and shown by
/// `show_unseen`. Elsewhere the window shows as it always does.
pub fn capture() -> bool {
    platform::CAN_HIDE && std::env::var_os("A1PA_CAPTURE").is_some()
}

/// Shows a capture's window, built hidden, where the user never meets it: off-screen, at the
/// bottom of the z-order, with no taskbar button and no Alt+Tab entry, and never activated. Its
/// styles are set before it is ever shown, so the taskbar never gets a button for it, even for a
/// moment. `width` and `height`: its size in logical pixels. It keeps drawing, for the capture.
pub fn show_unseen(window: &Window, width: f32, height: f32) {
    if !platform::show_unseen(window, width, height) {
        tracing::warn!("capture: the window could not be shown off-screen");
    }
}

/// Whether the system asks for no animations (`alpaa_engine::motion`, the terminal's too): the
/// theme then skips them (AGENTS.md §4).
pub fn animations_off() -> bool {
    alpaa_engine::motion::reduced()
}

/// Whether one of the app's windows is on screen (not minimized, not hidden): what animates
/// waits while none is.
pub fn any_shown(cx: &mut App) -> bool {
    cx.windows().into_iter().any(|handle| {
        handle
            .update(cx, |_, window, _| platform::shown(window))
            .unwrap_or(false)
    })
}

#[cfg(windows)]
mod platform {
    use std::ffi::c_void;

    use gpui::Window;
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};

    /// DWMWA_CLOAK: the window is kept, drawn and laid out, but not composed on screen.
    const DWMWA_CLOAK: u32 = 13;

    #[link(name = "dwmapi")]
    unsafe extern "system" {
        fn DwmSetWindowAttribute(
            hwnd: *mut c_void,
            attr: u32,
            value: *const c_void,
            size: u32,
        ) -> i32;
    }

    #[link(name = "user32")]
    unsafe extern "system" {
        fn IsWindowVisible(hwnd: *mut c_void) -> i32;
        fn IsIconic(hwnd: *mut c_void) -> i32;
        fn GetWindowLongPtrW(hwnd: *mut c_void, index: i32) -> isize;
        fn SetWindowLongPtrW(hwnd: *mut c_void, index: i32, value: isize) -> isize;
        fn GetWindowRect(hwnd: *mut c_void, rect: *mut Rect) -> i32;
        fn GetClientRect(hwnd: *mut c_void, rect: *mut Rect) -> i32;
        fn SetWindowPlacement(hwnd: *mut c_void, placement: *const Placement) -> i32;
        fn SetWindowPos(
            hwnd: *mut c_void,
            after: *mut c_void,
            x: i32,
            y: i32,
            cx: i32,
            cy: i32,
            flags: u32,
        ) -> i32;
    }

    pub(super) const CAN_HIDE: bool = true;

    const GWL_EXSTYLE: i32 = -20;
    const WS_EX_TOOLWINDOW: isize = 0x80;
    const WS_EX_APPWINDOW: isize = 0x40000;
    const WS_EX_NOACTIVATE: isize = 0x0800_0000;
    const SW_SHOWNOACTIVATE: u32 = 4;
    const SWP_NOSIZE: u32 = 0x1;
    const SWP_NOMOVE: u32 = 0x2;
    const SWP_NOZORDER: u32 = 0x4;
    const SWP_NOACTIVATE: u32 = 0x10;
    const SWP_FRAMECHANGED: u32 = 0x20;
    /// HWND_BOTTOM: under every other window.
    const BOTTOM: *mut c_void = std::ptr::without_provenance_mut(1);
    /// Far from every screen: the window draws, and no one sees it.
    const AWAY: i32 = -20000;

    #[repr(C)]
    #[derive(Default)]
    struct Rect {
        left: i32,
        top: i32,
        right: i32,
        bottom: i32,
    }

    #[repr(C)]
    #[derive(Default)]
    struct Point {
        x: i32,
        y: i32,
    }

    /// WINDOWPLACEMENT.
    #[repr(C)]
    #[derive(Default)]
    struct Placement {
        length: u32,
        flags: u32,
        show: u32,
        min: Point,
        max: Point,
        normal: Rect,
    }

    pub(super) fn show_unseen(window: &Window, width: f32, height: f32) -> bool {
        let Some(h) = hwnd(window) else { return false };
        let scale = window.scale_factor();
        let size = (
            (width * scale).round() as i32,
            (height * scale).round() as i32,
        );
        // From a thread of its own: placing the window sends it messages at once (its size among
        // them), which GPUI must take on its own loop, never while this window is being built,
        // or it would lay out for the size it was made at. The handle crosses as a number.
        let raw = h as isize;
        std::thread::Builder::new()
            // The thread's name, owned by the thread (once per capture).
            .name("a1pa-unseen".into())
            .spawn(move || {
                if !place(raw as *mut c_void, size) {
                    tracing::warn!("capture: the window could not be shown off-screen");
                }
            })
            .is_ok()
    }

    /// Unseen styles, then shown off-screen at `size` (content, in device pixels), unactivated,
    /// at the bottom.
    fn place(h: *mut c_void, size: (i32, i32)) -> bool {
        // SAFETY: `h` is the app's window, alive for the app's whole run (a capture never closes
        // it before it is shown); a window's handle may be used from any thread, its messages
        // going to its own. Every pointer given is to a local of the right `repr(C)` layout that
        // outlives its call; only the window's styles, place and z-order change here.
        unsafe {
            let ex = GetWindowLongPtrW(h, GWL_EXSTYLE);
            let unseen = (ex | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE) & !WS_EX_APPWINDOW;
            SetWindowLongPtrW(h, GWL_EXSTYLE, unseen);
            // Its frame follows the new style before it is measured.
            let still = SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE;
            SetWindowPos(
                h,
                std::ptr::null_mut(),
                0,
                0,
                0,
                0,
                still | SWP_FRAMECHANGED,
            );
            let (mut outer, mut inner) = (Rect::default(), Rect::default());
            if GetWindowRect(h, &mut outer) == 0 || GetClientRect(h, &mut inner) == 0 {
                return false;
            }
            // The invisible borders around the content, as the window was built.
            let edge_w = (outer.right - outer.left) - (inner.right - inner.left);
            let edge_h = (outer.bottom - outer.top) - (inner.bottom - inner.top);
            let (w, ht) = (size.0 + edge_w, size.1 + edge_h);
            let placement = Placement {
                length: size_of::<Placement>() as u32,
                show: SW_SHOWNOACTIVATE,
                normal: Rect {
                    left: AWAY,
                    top: AWAY,
                    right: AWAY + w,
                    bottom: AWAY + ht,
                },
                ..Placement::default()
            };
            if SetWindowPlacement(h, &placement) == 0 {
                return false;
            }
            SetWindowPos(
                h,
                BOTTOM,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            );
        }
        true
    }

    fn hwnd(window: &Window) -> Option<*mut c_void> {
        let handle = HasWindowHandle::window_handle(window).ok()?;
        match handle.as_raw() {
            RawWindowHandle::Win32(h) => Some(h.hwnd.get() as *mut c_void),
            _ => None,
        }
    }

    /// Cloaks or uncloaks the window; false if it could not be done.
    pub(super) fn cloak(window: &Window, cloaked: bool) -> bool {
        let Some(h) = hwnd(window) else { return false };
        let value: i32 = cloaked.into();
        // SAFETY: `h` is this live window's handle, given by the platform for as long as
        // `window` is borrowed; `value` is a BOOL that outlives the call, whose size is given.
        let status = unsafe {
            DwmSetWindowAttribute(
                h,
                DWMWA_CLOAK,
                &value as *const i32 as *const c_void,
                size_of::<i32>() as u32,
            )
        };
        status >= 0
    }

    pub(super) fn shown(window: &Window) -> bool {
        let Some(h) = hwnd(window) else { return true };
        // SAFETY: `h` is this live window's handle (see `cloak`); both calls only read its state.
        unsafe { IsWindowVisible(h) != 0 && IsIconic(h) == 0 }
    }
}

#[cfg(not(windows))]
mod platform {
    use gpui::Window;

    pub(super) fn cloak(_: &Window, _: bool) -> bool {
        false
    }

    /// No way to keep a window from the user here: a capture's window shows as usual.
    pub(super) const CAN_HIDE: bool = false;

    pub(super) fn show_unseen(_: &Window, _: f32, _: f32) -> bool {
        false
    }

    /// No portable way to tell yet: shown, so nothing waits that should not.
    pub(super) fn shown(_: &Window) -> bool {
        true
    }
}
