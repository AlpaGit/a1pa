//! The system's notification (`alpaa_engine::notify` decides when, the workspace asks): one at a
//! time, its title the conversation's, its words what happened. GPUI 0.2.2 has none, so each
//! system's own way (AGENTS.md §10: one module per platform):
//! - Windows: the notification area's balloon (`Shell_NotifyIconW`), shown by the system as a
//!   notification, with the app's own icon; it needs no shortcut in the Start menu, as a toast
//!   would. A click on it brings the window forward on its conversation. The icon it needs in
//!   the notification area stays while the user is away (the notification with it, in the
//!   system's list), goes when the window is back in front or the app quits, and a newer
//!   notification replaces it.
//! - macOS: `osascript`'s `display notification`.
//! - Linux: `notify-send`, the desktop's notification service, when it is installed.
//!
//! While a capture or a script runs (`scripted`), on any system, nothing reaches the system: the
//! line goes to the script's log (`A1PA_SCRIPT_LOG`), unless `A1PA_NOTIFY_REAL` asks for the
//! real one.

use gpui::Window;

/// Shows a notification: `title` above `body`, for conversation `conversation`.
pub fn show(window: &Window, title: &str, body: &str, conversation: &str) {
    if scripted() {
        // Allocated: the log's line, in a capture only.
        logged(&format!("notified: {title}: {body}"));
        if std::env::var_os("A1PA_NOTIFY_REAL").is_none() {
            return;
        }
    }
    platform::show(window, title, body, conversation);
}

/// The notification left for the user goes: the window is back in front.
pub fn withdraw() {
    platform::withdraw();
}

/// The same as the app quits, done before it returns: no icon is left behind it.
pub fn withdraw_now() {
    platform::withdraw_now();
}

/// A capture or a script runs the app: its notifications never reach the system.
pub(crate) fn scripted() -> bool {
    crate::screen::capture()
        || std::env::var_os("A1PA_CAPTURE").is_some()
        || std::env::var_os("A1PA_SCRIPT").is_some()
}

/// The conversations whose notification the user clicked, in order: taken once, by the
/// workspace, which opens each.
pub fn clicks() -> Option<tokio::sync::mpsc::UnboundedReceiver<String>> {
    platform::clicks()
}

/// A line of the script's log, while a capture runs (`A1PA_SCRIPT_LOG`).
pub(crate) fn logged(line: &str) {
    use std::io::Write;
    let Some(path) = std::env::var_os("A1PA_SCRIPT_LOG") else {
        return;
    };
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
    {
        let _ = writeln!(f, "{line}");
    }
}

/// `text` in UTF-16 in `out` with its ending zero; cut to fit, never in the middle of a pair, it
/// ends with an ellipsis.
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn wide_into(text: &str, out: &mut [u16]) {
    let total: usize = text.chars().map(char::len_utf16).sum();
    // Room for the zero, and for the ellipsis when the text is cut.
    let room = match total < out.len() {
        true => out.len() - 1,
        false => out.len().saturating_sub(2),
    };
    let mut n = 0;
    for c in text.chars() {
        let mut buf = [0u16; 2];
        let units = c.encode_utf16(&mut buf);
        if n + units.len() > room {
            break;
        }
        out[n..n + units.len()].copy_from_slice(units);
        n += units.len();
    }
    if total >= out.len() && n < out.len() {
        out[n] = '\u{2026}' as u16;
        n += 1;
    }
    if let Some(end) = out.get_mut(n) {
        *end = 0;
    }
}

#[cfg(windows)]
pub(crate) mod platform {
    use std::ffi::c_void;
    use std::sync::{Mutex, OnceLock};

    use gpui::Window;
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};

    pub(crate) type Hwnd = *mut c_void;
    pub(crate) type Subclass =
        unsafe extern "system" fn(Hwnd, u32, usize, isize, usize, usize) -> isize;

    /// `NOTIFYICONDATAW` as the system reads it (Vista and later).
    #[repr(C)]
    pub(crate) struct IconData {
        size: u32,
        hwnd: Hwnd,
        id: u32,
        pub(crate) flags: u32,
        pub(crate) callback: u32,
        pub(crate) icon: *mut c_void,
        pub(crate) tip: [u16; 128],
        state: u32,
        state_mask: u32,
        pub(crate) info: [u16; 256],
        pub(crate) version: u32,
        pub(crate) info_title: [u16; 64],
        pub(crate) info_flags: u32,
        guid: [u32; 4],
        pub(crate) balloon_icon: *mut c_void,
    }

    // The structure is the system's to the byte (976 on 64 bits, as `NOTIFYICONDATAW`).
    #[cfg(target_pointer_width = "64")]
    const _: () = assert!(std::mem::size_of::<IconData>() == 976);

    #[link(name = "shell32")]
    unsafe extern "system" {
        pub(crate) fn Shell_NotifyIconW(message: u32, data: *mut IconData) -> i32;
    }

    #[link(name = "user32")]
    unsafe extern "system" {
        fn LoadImageW(
            instance: *mut c_void,
            name: *const u16,
            kind: u32,
            cx: i32,
            cy: i32,
            flags: u32,
        ) -> *mut c_void;
        fn GetSystemMetrics(index: i32) -> i32;
        pub(crate) fn IsIconic(hwnd: Hwnd) -> i32;
        fn IsWindowVisible(hwnd: Hwnd) -> i32;
        pub(crate) fn ShowWindow(hwnd: Hwnd, cmd: i32) -> i32;
        pub(crate) fn SetForegroundWindow(hwnd: Hwnd) -> i32;
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetModuleHandleW(name: *const u16) -> *mut c_void;
    }

    #[link(name = "comctl32")]
    unsafe extern "system" {
        pub(crate) fn SetWindowSubclass(hwnd: Hwnd, proc_: Subclass, id: usize, data: usize)
        -> i32;
        pub(crate) fn RemoveWindowSubclass(hwnd: Hwnd, proc_: Subclass, id: usize) -> i32;
        pub(crate) fn DefSubclassProc(hwnd: Hwnd, msg: u32, wparam: usize, lparam: isize) -> isize;
    }

    pub(crate) const NIM_ADD: u32 = 0;
    pub(crate) const NIM_DELETE: u32 = 2;
    pub(crate) const NIM_SETVERSION: u32 = 4;
    pub(crate) const NIF_MESSAGE: u32 = 0x1;
    pub(crate) const NIF_ICON: u32 = 0x2;
    pub(crate) const NIF_TIP: u32 = 0x4;
    pub(crate) const NIF_INFO: u32 = 0x10;
    pub(crate) const NIF_SHOWTIP: u32 = 0x80;
    pub(crate) const NIIF_USER: u32 = 0x4;
    pub(crate) const NIIF_LARGE_ICON: u32 = 0x20;
    pub(crate) const VERSION_4: u32 = 4;
    /// A click (or Enter) on the icon itself, in the notification area.
    pub(crate) const NIN_SELECT: u32 = 0x400;
    pub(crate) const NIN_KEYSELECT: u32 = 0x401;
    pub(crate) const NIN_BALLOONUSERCLICK: u32 = 0x405;
    /// The message the notification area sends the window back (`WM_APP` and a number of ours).
    const CALLBACK: u32 = 0x8000 + 0x1A1;
    pub(crate) const WM_NCDESTROY: u32 = 0x0082;
    /// The subclass's id, apart from the resize bands' (`edges`).
    const SUBCLASS: usize = 0xa1_0002;
    /// The executable's icon, resource 1 (`build.rs`).
    const APP_ICON: usize = 1;
    const IMAGE_ICON: u32 = 1;
    pub(crate) const SM_CXICON: i32 = 11;
    pub(crate) const SM_CXSMICON: i32 = 49;
    pub(crate) const SW_RESTORE: i32 = 9;
    const SW_SHOW: i32 = 5;

    /// The icon of the notification showing and its conversation. Two ids in turn: what the
    /// system says late of the former never takes the newer away, and the system keeps no trail
    /// of a new icon per notification. Only the worker changes it, but for the window's end.
    static SHOWN: Mutex<Option<(u32, String)>> = Mutex::new(None);
    /// The window whose procedure hears the notification area (once), as a number: the worker
    /// names it to the system.
    static HEARD: OnceLock<isize> = OnceLock::new();
    /// What the worker is asked, in order.
    enum Ask {
        Show {
            title: String,
            body: String,
            conversation: String,
        },
        /// The notification left for the user goes (the window back in front).
        Withdraw,
        /// Icon `id`'s notification was clicked: it goes, and its conversation opens.
        Clicked(u32),
    }
    /// The one thread that calls the notification area (it answers when Explorer does: never on
    /// the UI thread), each ask after the other: no two notifications take the same id, and a
    /// withdraw asked after a show always finds it.
    static WORKER: OnceLock<Mutex<std::sync::mpsc::Sender<Ask>>> = OnceLock::new();
    /// Where the clicks go, and the end the workspace takes once.
    type Clicks = (
        UnboundedSender<String>,
        Mutex<Option<UnboundedReceiver<String>>>,
    );
    static CLICKS: OnceLock<Clicks> = OnceLock::new();

    fn channel() -> &'static Clicks {
        CLICKS.get_or_init(|| {
            let (tx, rx) = unbounded_channel();
            (tx, Mutex::new(Some(rx)))
        })
    }

    pub(super) fn clicks() -> Option<UnboundedReceiver<String>> {
        channel().1.lock().ok()?.take()
    }

    /// Hands `ask` to the worker, started on the first ask once the window is known.
    fn ask(ask: Ask) {
        let Some(&hwnd) = HEARD.get() else {
            return;
        };
        let worker = WORKER.get_or_init(|| {
            let (tx, rx) = std::sync::mpsc::channel::<Ask>();
            std::thread::spawn(move || {
                for ask in rx {
                    work(hwnd as Hwnd, ask);
                }
            });
            Mutex::new(tx)
        });
        if let Ok(tx) = worker.lock() {
            let _ = tx.send(ask);
        }
    }

    fn work(hwnd: Hwnd, ask: Ask) {
        match ask {
            Ask::Show {
                title,
                body,
                conversation,
            } => shown(hwnd, &title, &body, conversation),
            Ask::Withdraw => {
                gone(hwnd, None);
            }
            Ask::Clicked(id) => {
                if let Some(conversation) = gone(hwnd, Some(id)) {
                    let _ = channel().0.send(conversation);
                }
            }
        }
    }

    /// The app's icons at the system's two sizes, loaded once each for the process (a shared load
    /// would give the size loaded first, whatever the size asked). Null when it cannot be: the
    /// notification shows without.
    pub(crate) fn icon(metric: i32) -> *mut c_void {
        static SMALL: OnceLock<usize> = OnceLock::new();
        static LARGE: OnceLock<usize> = OnceLock::new();
        let kept = if metric == SM_CXSMICON {
            &SMALL
        } else {
            &LARGE
        };
        // SAFETY: reads a metric and loads the executable's own icon resource at that size; the
        // handle is kept for the process and never freed (two icons in all).
        let handle = *kept.get_or_init(|| unsafe {
            let side = GetSystemMetrics(metric);
            LoadImageW(
                GetModuleHandleW(std::ptr::null()),
                APP_ICON as *const u16,
                IMAGE_ICON,
                side,
                side,
                0,
            ) as usize
        });
        handle as *mut c_void
    }

    pub(crate) fn data(hwnd: Hwnd, id: u32) -> IconData {
        IconData {
            size: std::mem::size_of::<IconData>() as u32,
            hwnd,
            id,
            flags: 0,
            callback: CALLBACK,
            icon: std::ptr::null_mut(),
            tip: [0; 128],
            state: 0,
            state_mask: 0,
            info: [0; 256],
            version: 0,
            info_title: [0; 64],
            info_flags: 0,
            guid: [0; 4],
            balloon_icon: std::ptr::null_mut(),
        }
    }

    pub(super) fn show(window: &Window, title: &str, body: &str, conversation: &str) {
        let Ok(handle) = HasWindowHandle::window_handle(window) else {
            return;
        };
        let RawWindowHandle::Win32(h) = handle.as_raw() else {
            return;
        };
        let hwnd = h.hwnd.get() as Hwnd;
        if HEARD.get().is_none() && HEARD.set(hwnd as isize).is_ok() {
            // SAFETY: `hwnd` is this live window's handle, and this is its thread, as the
            // subclass asks; it runs on that thread and removes itself as the window is
            // destroyed (WM_NCDESTROY).
            if unsafe { SetWindowSubclass(hwnd, heard, SUBCLASS, 0) } == 0 {
                tracing::warn!("notify: the notification's clicks will not be heard");
            }
        }
        // Owned: they cross to the worker (a title, a line, an id).
        ask(Ask::Show {
            title: title.to_string(),
            body: body.to_string(),
            conversation: conversation.to_string(),
        });
    }

    /// One at a time: the one showing goes, the newer takes its place (on the worker).
    fn shown(hwnd: Hwnd, title: &str, body: &str, conversation: String) {
        let former = SHOWN.lock().ok().and_then(|mut s| s.take());
        if let Some((id, _)) = former {
            let mut d = data(hwnd, id);
            // SAFETY: `d` names an icon this window added; it lives through the call.
            unsafe { Shell_NotifyIconW(NIM_DELETE, &mut d) };
        }
        let id = match former {
            Some((1, _)) => 2,
            _ => 1,
        };
        let mut d = data(hwnd, id);
        d.flags = NIF_MESSAGE | NIF_ICON | NIF_TIP | NIF_INFO | NIF_SHOWTIP;
        d.icon = icon(SM_CXSMICON);
        d.balloon_icon = icon(SM_CXICON);
        d.info_flags = NIIF_USER | NIIF_LARGE_ICON;
        super::wide_into(crate::strings::app(), &mut d.tip);
        super::wide_into(title, &mut d.info_title);
        super::wide_into(body, &mut d.info);
        // SAFETY: `d` and `v` are whole `NOTIFYICONDATAW`s that live through each call.
        let ok = unsafe {
            let mut v = data(hwnd, id);
            v.version = VERSION_4;
            Shell_NotifyIconW(NIM_ADD, &mut d) != 0
                && Shell_NotifyIconW(NIM_SETVERSION, &mut v) != 0
        };
        if ok && let Ok(mut shown) = SHOWN.lock() {
            *shown = Some((id, conversation));
        } else if !ok {
            tracing::warn!("notify: the system did not take the notification");
        }
        if super::scripted() {
            super::logged(if ok {
                "notify: shown"
            } else {
                "notify: refused"
            });
        }
    }

    /// The notification left for the user goes, with its icon: the window back in front.
    pub(super) fn withdraw() {
        ask(Ask::Withdraw);
    }

    /// The same as the app quits, before it returns: no icon is left behind it.
    pub(super) fn withdraw_now() {
        if let Some(&hwnd) = HEARD.get() {
            gone(hwnd as Hwnd, None);
        }
    }

    /// Icon `id` goes from the notification area (`None`: the one showing, whichever): its
    /// conversation, if it was the one showing. While the user is away it stays, and its
    /// notification with it in the system's list: what calls them back is there when they look.
    fn gone(hwnd: Hwnd, id: Option<u32>) -> Option<String> {
        // The lock let go before the system is called.
        let (id, conversation) = {
            let mut shown = SHOWN.lock().ok()?;
            match (&*shown, id) {
                (Some((showing, _)), Some(id)) if *showing != id => return None,
                _ => shown.take()?,
            }
        };
        let mut d = data(hwnd, id);
        // SAFETY: `d` names the icon this window added; deleting one already gone is harmless.
        unsafe { Shell_NotifyIconW(NIM_DELETE, &mut d) };
        Some(conversation)
    }

    /// What the notification area says of the notification; everything else goes on.
    unsafe extern "system" fn heard(
        hwnd: Hwnd,
        msg: u32,
        wparam: usize,
        lparam: isize,
        _id: usize,
        _data: usize,
    ) -> isize {
        if msg == CALLBACK {
            // Version 4: the event in the low word, the icon's id in the high word.
            let icon = ((lparam >> 16) & 0xffff) as u32;
            let clicked = matches!(
                (lparam & 0xffff) as u32,
                NIN_BALLOONUSERCLICK | NIN_SELECT | NIN_KEYSELECT
            );
            let showing = SHOWN
                .lock()
                .is_ok_and(|s| s.as_ref().is_some_and(|(id, _)| *id == icon));
            if clicked && showing {
                // The window forward now, while the click is the last input: the system lets
                // the app that was clicked take the foreground (no key pressed for it).
                // Hidden while a1pa worked behind it: shown again, and a1pa does not quit meanwhile.
                // SAFETY: `hwnd` is this window, on its own thread.
                unsafe {
                    if IsIconic(hwnd) != 0 {
                        ShowWindow(hwnd, SW_RESTORE);
                    } else if IsWindowVisible(hwnd) == 0 {
                        crate::background::opening();
                        ShowWindow(hwnd, SW_SHOW);
                    }
                    SetForegroundWindow(hwnd);
                }
                // The icon goes and the conversation opens through the worker, in order.
                ask(Ask::Clicked(icon));
            }
            return 0;
        }
        if msg == WM_NCDESTROY {
            gone(hwnd, None);
            // SAFETY: the subclass set on this window, removed as it goes.
            unsafe { RemoveWindowSubclass(hwnd, heard, SUBCLASS) };
        }
        // SAFETY: the message as it came, to the next procedure of this window.
        unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) }
    }
}

#[cfg(target_os = "macos")]
mod platform {
    use gpui::Window;

    pub(super) fn show(_: &Window, title: &str, body: &str, _conversation: &str) {
        // AppleScript strings: a quote and a backslash escaped.
        let quote = |s: &str| s.replace('\\', "\\\\").replace('"', "\\\"");
        // Allocated: the one line the script runs.
        let script = format!(
            "display notification \"{}\" with title \"{}\"",
            quote(body),
            quote(title)
        );
        // Waited for off the UI thread, so no child is left behind.
        std::thread::spawn(move || {
            let _ = std::process::Command::new("osascript")
                .args(["-e", &script])
                .status();
        });
    }

    pub(super) fn clicks() -> Option<tokio::sync::mpsc::UnboundedReceiver<String>> {
        None
    }

    pub(super) fn withdraw() {}

    pub(super) fn withdraw_now() {}
}

#[cfg(all(unix, not(target_os = "macos")))]
mod platform {
    use gpui::Window;

    pub(super) fn show(_: &Window, title: &str, body: &str, _conversation: &str) {
        // Owned: they cross to the thread that waits for the command.
        let (title, body) = (title.to_string(), body.to_string());
        // Waited for off the UI thread, so no child is left behind; absent, nothing shows.
        std::thread::spawn(move || {
            let ran = std::process::Command::new("notify-send")
                // After `--`, a title that starts with a dash is a title, not an option.
                .args([
                    "--app-name=a1pa",
                    "--icon=a1pa",
                    "--hint=string:desktop-entry:a1pa",
                    "--",
                    &title,
                    &body,
                ])
                .status();
            if let Err(e) = ran {
                tracing::debug!("notify: notify-send: {e}");
            }
        });
    }

    pub(super) fn clicks() -> Option<tokio::sync::mpsc::UnboundedReceiver<String>> {
        None
    }

    pub(super) fn withdraw() {}

    pub(super) fn withdraw_now() {}
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A text too long is cut to its buffer with an ellipsis and its ending zero, never inside
    /// a surrogate pair; one that fits is whole.
    #[test]
    fn a_text_is_cut_to_its_buffer_whole_characters_only() {
        let mut out = [7u16; 5];
        wide_into("ab\u{20000}", &mut out);
        assert_eq!(out, [97, 98, 0xd840, 0xdc00, 0], "it fits");
        let mut out = [7u16; 5];
        wide_into("ab\u{20000}c", &mut out);
        assert_eq!(
            out,
            [97, 98, 0x2026, 0, 7],
            "the pair does not fit: left out whole"
        );
        let mut out = [7u16; 8];
        wide_into("é", &mut out);
        assert_eq!(&out[..2], &[0xe9, 0]);
    }
}
