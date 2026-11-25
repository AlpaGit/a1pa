//! What Windows does for typing that GPUI 0.2.2 leaves out (AGENTS.md §10: one module per
//! platform). Alt codes: Alt held and digits typed on the numeric keypad write a character when
//! Alt is let go (Alt+0233 writes é); the system gathers them only through `TranslateMessage`,
//! which GPUI calls for WM_KEYDOWN alone, never on the Alt keys' path (WM_SYSKEYDOWN). The
//! window's procedure is subclassed to hand those keys to it, and keeps them from the bindings:
//! Alt and 1 to 4 on the keypad write, they do not switch panes. And the system's caret: none
//! exists in a window that draws its own fields, so what looks for it (the emoji panel of Win+.,
//! input methods, the magnifier) finds none; one, never shown, is kept where the focused field
//! draws its caret.

use gpui::Window;

/// Gives `window` its Alt codes, and the fields their system caret and what the clipboard names
/// (asked as a field's menu opens, so a paste of nothing is dimmed).
pub fn hook(window: &Window) {
    platform::hook(window);
    alpaa_ui::text_area::probe_clipboard(|| alpaa_ui::text_area::Pastable {
        text: alpaa_engine::clip::has_text(),
        more: alpaa_engine::clip::joinable(),
    });
    alpaa_ui::text_area::follow_caret(alpaa_ui::text_area::CaretFollower {
        at: platform::caret,
        gone: platform::caret_gone,
    });
}

/// Whether a key message's `lparam` names a digit of the numeric keypad, Num Lock on or off: its
/// scan code, without the extended flag that the arrows, Home, End, Page keys and Insert beside
/// it carry.
#[cfg_attr(not(windows), allow(dead_code))]
fn keypad_digit(lparam: isize) -> bool {
    let scan = (lparam >> 16) & 0xff;
    let extended = lparam & (1 << 24) != 0;
    !extended && matches!(scan, 0x47..=0x49 | 0x4b..=0x4d | 0x4f..=0x52)
}

#[cfg(windows)]
mod platform {
    use std::cell::Cell;
    use std::ffi::c_void;

    use gpui::{Bounds, EntityId, Pixels, Window};
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};

    type Hwnd = *mut c_void;
    type Subclass = unsafe extern "system" fn(Hwnd, u32, usize, isize, usize, usize) -> isize;

    #[link(name = "comctl32")]
    unsafe extern "system" {
        fn SetWindowSubclass(hwnd: Hwnd, proc_: Subclass, id: usize, data: usize) -> i32;
        fn RemoveWindowSubclass(hwnd: Hwnd, proc_: Subclass, id: usize) -> i32;
        fn DefSubclassProc(hwnd: Hwnd, msg: u32, wparam: usize, lparam: isize) -> isize;
    }

    /// The system's MSG, laid out as the app's other procedures declare it.
    #[repr(C)]
    struct Msg {
        hwnd: Hwnd,
        message: u32,
        wparam: usize,
        lparam: isize,
        time: u32,
        pt: Point,
        private: u32,
    }

    #[repr(C)]
    struct Point {
        x: i32,
        y: i32,
    }

    #[link(name = "user32")]
    unsafe extern "system" {
        fn TranslateMessage(msg: *const Msg) -> i32;
        fn CreateCaret(hwnd: Hwnd, bitmap: *mut c_void, width: i32, height: i32) -> i32;
        fn SetCaretPos(x: i32, y: i32) -> i32;
        fn DestroyCaret() -> i32;
    }

    const WM_KEYUP: u32 = 0x0101;
    const WM_SYSKEYDOWN: u32 = 0x0104;
    const WM_SYSKEYUP: u32 = 0x0105;
    const WM_KILLFOCUS: u32 = 0x0008;
    const WM_NCDESTROY: u32 = 0x0082;
    const VK_MENU: usize = 0x12;
    /// The key's context: Alt is held.
    const ALT_HELD: isize = 1 << 29;
    /// This subclass's number among the window's (the resize bands' is 0xa1).
    const ID: usize = 0xa2;

    /// The caret the system keeps: in which window, for which field, where (physical pixels of
    /// the window's client area).
    #[derive(Clone, Copy, PartialEq, Eq)]
    struct Kept {
        hwnd: usize,
        field: EntityId,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
    }

    thread_local! {
        /// An Alt code is being typed: the digits went to the system, Alt has yet to be let go.
        static TYPING: Cell<bool> = const { Cell::new(false) };
        /// The system's caret, where it was put last (None: there is none).
        static KEPT: Cell<Option<Kept>> = const { Cell::new(None) };
    }

    fn hwnd_of(window: &Window) -> Option<Hwnd> {
        let handle = HasWindowHandle::window_handle(window).ok()?;
        match handle.as_raw() {
            RawWindowHandle::Win32(h) => Some(h.hwnd.get() as Hwnd),
            _ => None,
        }
    }

    pub(super) fn hook(window: &Window) {
        let Some(hwnd) = hwnd_of(window) else { return };
        // SAFETY: `hwnd` is this live window's handle; the subclass is called on its thread,
        // and removes itself as the window is destroyed (WM_NCDESTROY).
        if unsafe { SetWindowSubclass(hwnd, keys, ID, 0) } == 0 {
            tracing::warn!("window: Alt codes could not be set");
        }
    }

    /// Hands an Alt code's keys to the system, before GPUI sees them; lets the caret go with
    /// the window's focus; everything else goes on unchanged.
    unsafe extern "system" fn keys(
        hwnd: Hwnd,
        msg: u32,
        wparam: usize,
        lparam: isize,
        _: usize,
        _: usize,
    ) -> isize {
        let translate = || {
            let msg = Msg {
                hwnd,
                message: msg,
                wparam,
                lparam,
                time: 0,
                pt: Point { x: 0, y: 0 },
                private: 0,
            };
            // SAFETY: reads one message from a local that outlives the call; the system then
            // posts the character it makes, if any, to this window's queue.
            unsafe { TranslateMessage(&msg) };
        };
        match msg {
            // A digit of the keypad with Alt held: the system gathers it as the key goes up, so
            // it hears both, and no binding sees either.
            WM_SYSKEYDOWN | WM_SYSKEYUP
                if lparam & ALT_HELD != 0 && super::keypad_digit(lparam) =>
            {
                translate();
                TYPING.set(true);
                return 0;
            }
            // Alt let go after digits: the system writes their character (WM_CHAR), and GPUI
            // still hears Alt go up.
            WM_KEYUP | WM_SYSKEYUP if wparam == VK_MENU && TYPING.replace(false) => translate(),
            WM_KILLFOCUS => let_go(hwnd as usize),
            WM_NCDESTROY => {
                let_go(hwnd as usize);
                // SAFETY: the same window, procedure and number as set in `hook`.
                unsafe { RemoveWindowSubclass(hwnd, keys, ID) };
            }
            _ => {}
        }
        // SAFETY: passes the message on, unchanged, to the next procedure of this window.
        unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) }
    }

    /// The system's caret goes, if it is this window's.
    fn let_go(hwnd: usize) {
        if KEPT.get().is_some_and(|k| k.hwnd == hwnd) {
            KEPT.set(None);
            // SAFETY: destroys this thread's caret, which this window owns.
            unsafe { DestroyCaret() };
        }
    }

    /// Field `field` has no caret any more: the system's goes, if it is there.
    pub(super) fn caret_gone(field: EntityId) {
        if let Some(kept) = KEPT.get().filter(|k| k.field == field) {
            let_go(kept.hwnd);
        }
    }

    /// Keeps the system's caret on the caret field `field` draws in `window`. Called as the
    /// field draws: the system hears only of a change.
    pub(super) fn caret(window: &Window, field: EntityId, at: Bounds<Pixels>) {
        let Some(hwnd) = hwnd_of(window) else { return };
        let scale = window.scale_factor();
        // Window coordinates are the client area's, in logical pixels: a float's cast saturates.
        let physical = |p: Pixels| (f32::from(p) * scale).round() as i32;
        let kept = Kept {
            hwnd: hwnd as usize,
            field,
            x: physical(at.origin.x),
            y: physical(at.origin.y),
            width: physical(at.size.width).max(1),
            height: physical(at.size.height).max(1),
        };
        let before = KEPT.get();
        if before == Some(kept) {
            return;
        }
        let same_shape = before
            .is_some_and(|k| (k.hwnd, k.width, k.height) == (kept.hwnd, kept.width, kept.height));
        // SAFETY: `hwnd` is this live window, on its thread; a new caret replaces the thread's
        // last one, wherever it was. It is never shown: the field draws its own.
        let made = same_shape
            || unsafe { CreateCaret(hwnd, std::ptr::null_mut(), kept.width, kept.height) } != 0;
        // SAFETY: moves this thread's caret, made just before or kept from the last call.
        if made && unsafe { SetCaretPos(kept.x, kept.y) } != 0 {
            KEPT.set(Some(kept));
        } else {
            KEPT.set(None);
        }
    }
}

#[cfg(not(windows))]
mod platform {
    use gpui::{Bounds, EntityId, Pixels, Window};

    /// Other systems hand Alt and the keypad to the app as they are.
    pub(super) fn hook(_: &Window) {}

    pub(super) fn caret(_: &Window, _: EntityId, _: Bounds<Pixels>) {}

    pub(super) fn caret_gone(_: EntityId) {}
}

#[cfg(test)]
mod tests {
    use super::keypad_digit;

    /// The keypad's digits are Alt code digits, Num Lock on or off; the arrows, Home, End, Page
    /// keys and Insert beside it, and the row of digits, are not.
    #[test]
    fn the_keypad_digits_are_known_by_their_scan_codes() {
        let key = |scan: isize, extended: bool| (scan << 16) | (isize::from(extended) << 24);
        for scan in [0x52, 0x4f, 0x50, 0x51, 0x4b, 0x4c, 0x4d, 0x47, 0x48, 0x49] {
            assert!(keypad_digit(key(scan, false)), "{scan:#x}");
            assert!(!keypad_digit(key(scan, true)), "{scan:#x} extended");
        }
        assert!(!keypad_digit(key(0x53, false)), "the keypad's point");
        assert!(!keypad_digit(key(0x02, false)), "1 of the row of digits");
    }
}
