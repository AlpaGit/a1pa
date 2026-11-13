//! The sign of a1pa working with its window closed, on Windows: an icon of a1pa's own in the
//! notification area, its tooltip saying what keeps a1pa working; a click on it (or Enter) opens
//! a1pa, its menu (the right button, or the menu key) offers Open and Quit. The first time a run
//! hides its window, the icon says once, in a balloon, that a1pa goes on and where it is: a new
//! icon may land in the area's overflow, out of sight.
//!
//! The icon belongs to a small window of its own, never shown, on a thread of its own with its
//! own message loop: the notification area answers when Explorer does (never on the
//! interface's thread), its clicks and its menu are heard there, and the menu, which must own the
//! foreground while it is open, takes it on that window, never on the hidden app window (which
//! would then take the keys typed). Explorer started again (after a crash) gets the icon back.
//! No dependency: the system's own calls, as the notifications make them (`notify`).

use std::ffi::c_void;
use std::sync::atomic::{AtomicIsize, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use gpui::{App, Window};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};

use super::Asked;
use crate::notify::platform::{
    self as area, Hwnd, IsIconic, NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_SHOWTIP, NIF_TIP,
    NIIF_LARGE_ICON, NIIF_USER, NIM_ADD, NIM_DELETE, NIM_SETVERSION, NIN_BALLOONUSERCLICK,
    NIN_KEYSELECT, NIN_SELECT, SM_CXICON, SM_CXSMICON, SW_RESTORE, SetForegroundWindow,
    Shell_NotifyIconW, ShowWindow, VERSION_4,
};

#[repr(C)]
struct Point {
    x: i32,
    y: i32,
}

/// `WNDCLASSW` as the system reads it.
#[repr(C)]
struct WndClass {
    style: u32,
    proc_: unsafe extern "system" fn(Hwnd, u32, usize, isize) -> isize,
    cls_extra: i32,
    wnd_extra: i32,
    instance: *mut c_void,
    icon: *mut c_void,
    cursor: *mut c_void,
    background: *mut c_void,
    menu_name: *const u16,
    class_name: *const u16,
}

/// `MSG` as the system fills it.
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

#[link(name = "user32")]
unsafe extern "system" {
    fn RegisterClassW(class: *const WndClass) -> u16;
    fn CreateWindowExW(
        ex_style: u32,
        class: *const u16,
        name: *const u16,
        style: u32,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        parent: Hwnd,
        menu: *mut c_void,
        instance: *mut c_void,
        param: *mut c_void,
    ) -> Hwnd;
    fn DefWindowProcW(hwnd: Hwnd, msg: u32, wparam: usize, lparam: isize) -> isize;
    fn GetMessageW(msg: *mut Msg, hwnd: Hwnd, min: u32, max: u32) -> i32;
    fn TranslateMessage(msg: *const Msg) -> i32;
    fn DispatchMessageW(msg: *const Msg) -> isize;
    fn PostMessageW(hwnd: Hwnd, msg: u32, wparam: usize, lparam: isize) -> i32;
    fn SendMessageTimeoutW(
        hwnd: Hwnd,
        msg: u32,
        wparam: usize,
        lparam: isize,
        flags: u32,
        timeout: u32,
        result: *mut usize,
    ) -> isize;
    fn ShowWindowAsync(hwnd: Hwnd, cmd: i32) -> i32;
    fn IsWindowVisible(hwnd: Hwnd) -> i32;
    fn CreatePopupMenu() -> *mut c_void;
    fn AppendMenuW(menu: *mut c_void, flags: u32, id: usize, text: *const u16) -> i32;
    fn SetMenuDefaultItem(menu: *mut c_void, item: u32, by_position: u32) -> i32;
    fn TrackPopupMenu(
        menu: *mut c_void,
        flags: u32,
        x: i32,
        y: i32,
        reserved: i32,
        hwnd: Hwnd,
        rect: *const c_void,
    ) -> i32;
    fn DestroyMenu(menu: *mut c_void) -> i32;
    fn RegisterWindowMessageW(name: *const u16) -> u32;
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetModuleHandleW(name: *const u16) -> *mut c_void;
}

/// The icon's id on its own window.
const ID: u32 = 7;
/// The message the notification area sends the sign's window back (`WM_APP` and ours).
const CALLBACK: u32 = 0x8000 + 0x1A2;
/// What the app asks the sign's window: the icon as `WANTED` says, or gone.
const WM_SIGN: u32 = 0x8000 + 0x1A3;
const WM_GONE: u32 = 0x8000 + 0x1A4;
const WM_CONTEXTMENU: u32 = 0x007B;
const WM_NULL: u32 = 0;
const NIM_MODIFY: u32 = 1;
const NIIF_NOSOUND: u32 = 0x10;
const MF_STRING: u32 = 0;
const TPM_RIGHTBUTTON: u32 = 0x2;
const TPM_NONOTIFY: u32 = 0x80;
const TPM_RETURNCMD: u32 = 0x100;
const SW_HIDE: i32 = 0;
const SW_SHOW: i32 = 5;
const SW_SHOWNOACTIVATE: i32 = 4;
const WS_POPUP: u32 = 0x8000_0000;
const WS_EX_TOOLWINDOW: u32 = 0x80;
const SMTO_ABORTIFHUNG: u32 = 0x2;
/// How long the app waits on the sign's window for a yes or no: the notification area answers
/// when Explorer does.
const PATIENCE: Duration = Duration::from_secs(2);
/// The menu's items.
const OPEN: usize = 1;
const QUIT: usize = 2;

/// The sign's own window (0: none could be made), made once with its thread.
static HELPER: OnceLock<isize> = OnceLock::new();
/// The app's window, as a number: brought forward on Open.
static APP: AtomicIsize = AtomicIsize::new(0);
/// A balloon's title and line.
type Balloon = (String, String);
/// What the icon should say, and the balloon to show once with it: written by the app, read by
/// the sign's thread.
static WANTED: Mutex<Option<(String, Option<Balloon>)>> = Mutex::new(None);

/// Where the sign's asks go, and the end the app takes once.
type Asks = (
    UnboundedSender<Asked>,
    Mutex<Option<UnboundedReceiver<Asked>>>,
);
static ASKS: OnceLock<Asks> = OnceLock::new();

fn channel() -> &'static Asks {
    ASKS.get_or_init(|| {
        let (tx, rx) = unbounded_channel();
        (tx, Mutex::new(Some(rx)))
    })
}

pub(super) fn asked() -> Option<UnboundedReceiver<Asked>> {
    channel().1.lock().ok()?.take()
}

fn hwnd_of(window: &Window) -> Option<Hwnd> {
    let handle = HasWindowHandle::window_handle(window).ok()?;
    let RawWindowHandle::Win32(h) = handle.as_raw() else {
        return None;
    };
    Some(h.hwnd.get() as Hwnd)
}

/// The sign's window, made on the first call with the thread that runs it. None: it could not
/// be made (said in the log).
fn helper() -> Option<Hwnd> {
    let hwnd = *HELPER.get_or_init(|| {
        let (tx, rx) = std::sync::mpsc::channel::<isize>();
        let started = std::thread::Builder::new()
            .name("a1pa-sign".into())
            .spawn(move || run(&tx));
        if let Err(e) = started {
            tracing::warn!("background: the sign's thread did not start: {e}");
            return 0;
        }
        rx.recv_timeout(PATIENCE).unwrap_or(0)
    });
    (hwnd != 0).then_some(hwnd as Hwnd)
}

/// The sign's thread: its window, then its messages until the app ends.
fn run(made: &std::sync::mpsc::Sender<isize>) {
    // Allocated: the class's name, once, kept for the process (the class lives as long).
    let class: &'static [u16] = Box::leak("a1pa.sign\0".encode_utf16().collect::<Box<[u16]>>());
    // SAFETY: the class and the window are made on this thread, which runs their messages; the
    // class's name lives for the process; the window is never shown.
    let hwnd = unsafe {
        let instance = GetModuleHandleW(std::ptr::null());
        let wc = WndClass {
            style: 0,
            proc_: heard,
            cls_extra: 0,
            wnd_extra: 0,
            instance,
            icon: std::ptr::null_mut(),
            cursor: std::ptr::null_mut(),
            background: std::ptr::null_mut(),
            menu_name: std::ptr::null(),
            class_name: class.as_ptr(),
        };
        if RegisterClassW(&wc) == 0 {
            std::ptr::null_mut()
        } else {
            // A top-level window (never a message-only one): Explorer's restart is told to
            // top-level windows alone.
            CreateWindowExW(
                WS_EX_TOOLWINDOW,
                class.as_ptr(),
                class.as_ptr(),
                WS_POPUP,
                0,
                0,
                0,
                0,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                instance,
                std::ptr::null_mut(),
            )
        }
    };
    let _ = made.send(hwnd as isize);
    if hwnd.is_null() {
        tracing::warn!("background: the sign's window could not be made");
        return;
    }
    let mut msg = Msg {
        hwnd: std::ptr::null_mut(),
        message: 0,
        wparam: 0,
        lparam: 0,
        time: 0,
        pt: Point { x: 0, y: 0 },
        private: 0,
    };
    // SAFETY: the loop of this thread's own window, with a whole `MSG` it owns.
    unsafe {
        while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}

/// The sign shows `line`, and `first` once (a title and a line): true once the notification area
/// took it. False: no sign, and the window must not hide.
pub(super) fn show(
    window: Option<&Window>,
    line: &str,
    first: Option<Balloon>,
    _: &mut App,
) -> bool {
    if let Some(hwnd) = window.and_then(hwnd_of) {
        APP.store(hwnd as isize, Ordering::SeqCst);
    }
    let Some(helper) = helper() else {
        return false;
    };
    if let Ok(mut wanted) = WANTED.lock() {
        // Owned: the line crosses to the sign's thread.
        *wanted = Some((line.to_string(), first));
    }
    let mut took = 0usize;
    // SAFETY: a message with no pointer in it, to a window of this process; the answer lands in
    // `took`, which outlives the call.
    let sent = unsafe {
        SendMessageTimeoutW(
            helper,
            WM_SIGN,
            0,
            0,
            SMTO_ABORTIFHUNG,
            PATIENCE.as_millis() as u32,
            &mut took,
        )
    };
    sent != 0 && took != 0
}

/// The sign says `line` now, as it can (asked, not waited on).
pub(super) fn update(line: &str, _: &mut App) {
    let Some(helper) = HELPER.get().copied().filter(|h| *h != 0) else {
        return;
    };
    if let Ok(mut wanted) = WANTED.lock() {
        // Owned: as above.
        *wanted = Some((line.to_string(), None));
    }
    // SAFETY: a message with no pointer in it, posted to a window of this process.
    unsafe { PostMessageW(helper as Hwnd, WM_SIGN, 0, 0) };
}

/// The sign goes (asked, not waited on).
pub(super) fn remove(_: &mut App) {
    if let Some(helper) = HELPER.get().copied().filter(|h| *h != 0) {
        // SAFETY: as above.
        unsafe { PostMessageW(helper as Hwnd, WM_GONE, 0, 0) };
    }
}

/// The sign goes now, before the app returns from quitting: none is left behind it.
pub(super) fn remove_now() {
    if let Some(helper) = HELPER.get().copied().filter(|h| *h != 0) {
        let mut done = 0usize;
        // SAFETY: as in `show`.
        unsafe {
            SendMessageTimeoutW(
                helper as Hwnd,
                WM_GONE,
                0,
                0,
                SMTO_ABORTIFHUNG,
                PATIENCE.as_millis() as u32,
                &mut done,
            )
        };
    }
}

/// The window asked to close as its close button asks it.
pub(super) fn ask_close(window: &Window, _: &mut App) {
    const WM_CLOSE: u32 = 0x0010;
    if let Some(hwnd) = hwnd_of(window) {
        // SAFETY: `hwnd` is this live window's handle; the message is queued, not sent.
        unsafe { PostMessageW(hwnd, WM_CLOSE, 0, 0) };
    }
}

/// The app's window hidden or shown again, once the app's current work is over (never inside
/// it: showing a window draws it at once, which an app busy updating cannot).
pub(super) fn set_shown(window: &Window, shown: bool, _: &mut App) {
    let Some(hwnd) = hwnd_of(window) else {
        return;
    };
    let cmd = match (shown, crate::notify::scripted()) {
        (false, _) => SW_HIDE,
        // A capture's window comes back without taking anything from the user.
        (true, true) => SW_SHOWNOACTIVATE,
        (true, false) => SW_SHOW,
    };
    // SAFETY: `hwnd` is this live window's handle; the change is posted to its thread.
    unsafe { ShowWindowAsync(hwnd, cmd) };
}

/// Showing the window always shows it here.
pub(super) fn stays_until_active(_: &App) -> bool {
    false
}

/// Whether the app's window is on screen (shown by the sign's Open before the app heard it).
pub(super) fn window_shown() -> bool {
    let app = APP.load(Ordering::SeqCst);
    // SAFETY: a question about a window of this process, by its handle.
    app != 0 && unsafe { IsWindowVisible(app as Hwnd) } != 0
}

/// What the sign shows: none, or the line it says. Only the sign's thread reads and writes it.
static SHOWING: Mutex<Option<String>> = Mutex::new(None);

/// The icon as `WANTED` says (on the sign's thread): added, or its line changed. Whether the
/// notification area holds it.
fn put(hwnd: Hwnd) -> bool {
    let Some((line, first)) = WANTED.lock().ok().and_then(|w| w.clone()) else {
        return false;
    };
    let mut showing = match SHOWING.lock() {
        Ok(s) => s,
        Err(_) => return false,
    };
    let mut d = area::data(hwnd, ID);
    d.callback = CALLBACK;
    d.flags = NIF_MESSAGE | NIF_ICON | NIF_TIP | NIF_SHOWTIP;
    d.icon = area::icon(SM_CXSMICON);
    crate::notify::wide_into(&line, &mut d.tip);
    if let Some((title, body)) = &first {
        d.flags |= NIF_INFO;
        d.balloon_icon = area::icon(SM_CXICON);
        d.info_flags = NIIF_USER | NIIF_LARGE_ICON | NIIF_NOSOUND;
        crate::notify::wide_into(title, &mut d.info_title);
        crate::notify::wide_into(body, &mut d.info);
    }
    let ok = match showing.is_some() {
        // SAFETY: `d` is a whole `NOTIFYICONDATAW` that lives through the call.
        true => unsafe { Shell_NotifyIconW(NIM_MODIFY, &mut d) != 0 },
        false => {
            let mut v = area::data(hwnd, ID);
            v.version = VERSION_4;
            // SAFETY: `d` and `v` are whole `NOTIFYICONDATAW`s that live through each call.
            unsafe {
                Shell_NotifyIconW(NIM_ADD, &mut d) != 0
                    && Shell_NotifyIconW(NIM_SETVERSION, &mut v) != 0
            }
        }
    };
    if ok {
        *showing = Some(line);
        // Said once: the balloon is not shown again with the next line.
        if first.is_some()
            && let Ok(mut wanted) = WANTED.lock()
            && let Some((_, f)) = wanted.as_mut()
        {
            *f = None;
        }
    } else {
        tracing::warn!("background: the system did not take the sign");
    }
    ok
}

/// The icon goes (on the sign's thread).
fn gone(hwnd: Hwnd) {
    let was = SHOWING.lock().ok().and_then(|mut s| s.take());
    if was.is_some() {
        let mut d = area::data(hwnd, ID);
        // SAFETY: `d` names the icon this window added; one already gone is harmless.
        unsafe { Shell_NotifyIconW(NIM_DELETE, &mut d) };
    }
}

/// The message Explorer sends every top-level window once it started again: its icons were lost.
fn taskbar_created() -> u32 {
    static MSG: OnceLock<u32> = OnceLock::new();
    *MSG.get_or_init(|| {
        // Allocated: the name, once, as the system reads it.
        let name: Vec<u16> = "TaskbarCreated".encode_utf16().chain([0]).collect();
        // SAFETY: `name` is a whole wide string with its ending zero, alive through the call.
        unsafe { RegisterWindowMessageW(name.as_ptr()) }
    })
}

/// Open: the app's window forward now, while the click is the last input (the system lets the
/// app that was clicked take the foreground), restored if it was minimized; the app hears it
/// after.
fn open() {
    super::opening();
    let app = APP.load(Ordering::SeqCst);
    if app != 0 {
        let app = app as Hwnd;
        // SAFETY: a window of this process, by its handle; shown and brought forward from this
        // thread, which the system lets take the foreground after the user's click.
        unsafe {
            let cmd = match IsIconic(app) != 0 {
                true => SW_RESTORE,
                false => SW_SHOW,
            };
            ShowWindow(app, cmd);
            SetForegroundWindow(app);
        }
    }
    let _ = channel().0.send(Asked::Open);
}

/// The sign's menu at `at` (the pointer, or the icon for the keyboard): Open (its default) and
/// Quit. What was chosen.
fn menu(hwnd: Hwnd, at: Point) -> Option<usize> {
    // Allocated: the two texts as the system reads them, once per menu shown.
    let wide = |s: &str| -> Vec<u16> { s.encode_utf16().chain([0]).collect() };
    let open = wide(alpaa_engine::background::said::bg_open());
    let quit = wide(alpaa_engine::background::said::bg_quit());
    // SAFETY: the menu is made, shown and destroyed here, on its window's thread; the texts live
    // through the calls; the sign's own window takes the foreground first, as a menu of the
    // notification area asks (never the app's hidden window), and a message after it lets the
    // menu close when the user clicks elsewhere.
    unsafe {
        let m = CreatePopupMenu();
        if m.is_null() {
            return None;
        }
        AppendMenuW(m, MF_STRING, OPEN, open.as_ptr());
        AppendMenuW(m, MF_STRING, QUIT, quit.as_ptr());
        SetMenuDefaultItem(m, OPEN as u32, 0);
        SetForegroundWindow(hwnd);
        let chosen = TrackPopupMenu(
            m,
            TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_NONOTIFY,
            at.x,
            at.y,
            0,
            hwnd,
            std::ptr::null(),
        );
        PostMessageW(hwnd, WM_NULL, 0, 0);
        DestroyMenu(m);
        usize::try_from(chosen).ok().filter(|c| *c != 0)
    }
}

/// The sign's window: the app's asks, and what the notification area says of the icon.
unsafe extern "system" fn heard(hwnd: Hwnd, msg: u32, wparam: usize, lparam: isize) -> isize {
    match msg {
        WM_SIGN => return isize::from(put(hwnd)),
        WM_GONE => {
            gone(hwnd);
            return 1;
        }
        CALLBACK if ((lparam >> 16) & 0xffff) as u32 == ID => {
            // Version 4: the event in the low word, the icon's id in the high word; for the menu,
            // where it opens in `wparam` (x in its low word, y in its high word, both signed).
            match (lparam & 0xffff) as u32 {
                NIN_SELECT | NIN_KEYSELECT | NIN_BALLOONUSERCLICK => open(),
                WM_CONTEXTMENU => {
                    let at = Point {
                        x: i32::from((wparam & 0xffff) as u16 as i16),
                        y: i32::from(((wparam >> 16) & 0xffff) as u16 as i16),
                    };
                    match menu(hwnd, at) {
                        Some(OPEN) => open(),
                        Some(QUIT) => {
                            let _ = channel().0.send(Asked::Quit);
                        }
                        _ => {}
                    }
                }
                _ => {}
            }
            return 0;
        }
        _ => {}
    }
    if msg == taskbar_created() {
        // The icon was lost with Explorer: put back as it was, on this same thread.
        if SHOWING.lock().ok().and_then(|mut s| s.take()).is_some() {
            put(hwnd);
        }
        return 0;
    }
    // SAFETY: the message as it came, to the system's own handling.
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}
