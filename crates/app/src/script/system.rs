//! Keys as the system hands them, for the script's checks of what only its own path does: an Alt
//! code typed on the keypad, a modifier held under a pointer's gesture, the system's caret. Played
//! on the app's own thread and window (its keyboard state, its message queue): the system's input
//! and the user's keyboard are never touched.

use gpui::Modifiers;

/// A key message to post to the app's window, and the modifiers its thread reads as held when
/// the window reads it.
pub(super) struct Press {
    held: Modifiers,
    /// The keypad's digit held down as it is read (`VK_NUMPAD0` to 9).
    digit: Option<u8>,
    msg: u32,
    wparam: usize,
    lparam: isize,
}

const WM_KEYUP: u32 = 0x0101;
const WM_SYSKEYDOWN: u32 = 0x0104;
const WM_SYSKEYUP: u32 = 0x0105;
const VK_MENU: usize = 0x12;
const VK_NUMPAD0: usize = 0x60;
const ALT_SCAN: isize = 0x38;

/// The keypad's scan codes of the digits 0 to 9.
const KEYPAD: [isize; 10] = [0x52, 0x4f, 0x50, 0x51, 0x4b, 0x4c, 0x4d, 0x47, 0x48, 0x49];

/// A key message's `lparam`: its scan code, Alt held or not, and up (released) or down.
fn lparam(scan: isize, alt: bool, up: bool) -> isize {
    let up = isize::from(up);
    1 | scan << 16 | isize::from(alt) << 29 | up << 30 | up << 31
}

/// The messages of an Alt code, as a keyboard sends them: Alt held, each digit of `digits`
/// pressed and let go on the keypad, Alt let go. Built once per step: a few messages.
pub(super) fn alt_code(digits: &str) -> Vec<Press> {
    let alt = Modifiers {
        alt: true,
        ..Modifiers::default()
    };
    let mut out = Vec::with_capacity(2 + 2 * digits.len());
    out.push(Press {
        held: alt,
        digit: None,
        msg: WM_SYSKEYDOWN,
        wparam: VK_MENU,
        lparam: lparam(ALT_SCAN, true, false),
    });
    for d in digits.bytes().filter(u8::is_ascii_digit).map(|b| b - b'0') {
        let (vk, scan) = (VK_NUMPAD0 + usize::from(d), KEYPAD[usize::from(d)]);
        out.push(Press {
            held: alt,
            digit: Some(d),
            msg: WM_SYSKEYDOWN,
            wparam: vk,
            lparam: lparam(scan, true, false),
        });
        out.push(Press {
            held: alt,
            digit: None,
            msg: WM_SYSKEYUP,
            wparam: vk,
            lparam: lparam(scan, true, true),
        });
    }
    // Alt let go after another key: a plain key's message, as the system sends it.
    out.push(Press {
        held: Modifiers::default(),
        digit: None,
        msg: WM_KEYUP,
        wparam: VK_MENU,
        lparam: lparam(ALT_SCAN, false, true),
    });
    out
}

pub(super) use platform::{caret, hold, post};

#[cfg(windows)]
mod platform {
    use gpui::Modifiers;

    use super::{Press, VK_NUMPAD0};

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
    struct GuiThreadInfo {
        size: u32,
        flags: u32,
        active: usize,
        focus: usize,
        capture: usize,
        menu_owner: usize,
        move_size: usize,
        caret_window: usize,
        caret: Rect,
    }

    #[link(name = "user32")]
    unsafe extern "system" {
        fn GetKeyboardState(keys: *mut u8) -> i32;
        fn SetKeyboardState(keys: *const u8) -> i32;
        fn PostMessageW(h: *mut std::ffi::c_void, msg: u32, w: usize, l: isize) -> i32;
        fn GetGUIThreadInfo(thread: u32, info: *mut GuiThreadInfo) -> i32;
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetCurrentThreadId() -> u32;
    }

    const DOWN: u8 = 0x80;

    /// This thread's keyboard state says `held` (Ctrl, Shift and Alt, left keys) and the keypad's
    /// `digit` down, everything else as it was.
    fn set(held: Modifiers, digit: Option<u8>) {
        const SHIFT: [usize; 2] = [0x10, 0xa0];
        const CONTROL: [usize; 2] = [0x11, 0xa2];
        const ALT: [usize; 2] = [0x12, 0xa4];
        let mut keys = [0u8; 256];
        // SAFETY: the system writes 256 bytes, the array's size.
        if unsafe { GetKeyboardState(keys.as_mut_ptr()) } == 0 {
            return;
        }
        for (vks, on) in [
            (SHIFT, held.shift),
            (CONTROL, held.control),
            (ALT, held.alt),
        ] {
            for vk in vks {
                keys[vk] = if on {
                    keys[vk] | DOWN
                } else {
                    keys[vk] & !DOWN
                };
            }
        }
        for d in 0..10u8 {
            let vk = VK_NUMPAD0 + usize::from(d);
            keys[vk] = if digit == Some(d) {
                keys[vk] | DOWN
            } else {
                keys[vk] & !DOWN
            };
        }
        // SAFETY: the system reads 256 bytes, the array's size; only this thread's state changes.
        unsafe { SetKeyboardState(keys.as_ptr()) };
    }

    /// The modifiers held from now on, as this thread's keyboard state says (what GPUI reads
    /// under a pointer's message).
    pub(in crate::script) fn hold(held: Modifiers) {
        set(held, None);
    }

    /// Posts `press` to the app's window, its keys held as the window will read it: the next
    /// press waits for this one to be read.
    pub(in crate::script) fn post(press: &Press) {
        let Some(h) = super::super::pointer::main_window() else {
            return;
        };
        set(press.held, press.digit);
        // SAFETY: `h` is a live window of this thread; posting only queues the message.
        unsafe { PostMessageW(h, press.msg, press.wparam, press.lparam) };
    }

    /// The system's caret on this thread, as what looks for it reads it: a line of the log
    /// (owned: written once per step).
    pub(in crate::script) fn caret() -> String {
        let mut info = GuiThreadInfo {
            // A struct of a few words: its size fits in 32 bits.
            size: std::mem::size_of::<GuiThreadInfo>() as u32,
            ..GuiThreadInfo::default()
        };
        // SAFETY: the system fills the struct, whose size it is told, for this very thread.
        if unsafe { GetGUIThreadInfo(GetCurrentThreadId(), &mut info) } == 0 {
            return "caret: unread".to_owned();
        }
        let r = &info.caret;
        match info.caret_window {
            0 => "caret: none".to_owned(),
            _ => format!(
                "caret: at {},{} size {}x{} (client pixels)",
                r.left,
                r.top,
                r.right - r.left,
                r.bottom - r.top
            ),
        }
    }
}

#[cfg(not(windows))]
mod platform {
    use gpui::Modifiers;

    use super::Press;

    /// Elsewhere these checks are Windows' own: nothing is played.
    pub(in crate::script) fn hold(_: Modifiers) {}

    pub(in crate::script) fn post(_: &Press) {}

    pub(in crate::script) fn caret() -> String {
        "caret: Windows only".to_owned()
    }
}
