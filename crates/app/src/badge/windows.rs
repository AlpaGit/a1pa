//! The badge on Windows: the overlay icon of the window's button in the taskbar
//! (`ITaskbarList3::SetOverlayIcon`), drawn at the system's small icon size (`draw`), with its
//! words for a screen reader.
//!
//! The taskbar answers when Explorer does: the calls go from a thread of their own, never from
//! the interface's. It is an apartment of COM, which pumps its messages (an apartment's thread
//! must), and reads the latest badge asked whenever it is woken: a burst of changes is one call.
//! A button made again (the window shown after it was hidden, Explorer started again) has lost
//! its overlay: the window hears it (`TaskbarButtonCreated`) and the badge is put back. With no
//! taskbar yet (a1pa started before Explorer), the badge goes on with the first button made.
//! No dependency: the system's own calls, as the notifications make them (`crate::notify`).

use std::ffi::c_void;
use std::sync::atomic::{AtomicIsize, AtomicU32, Ordering};
use std::sync::{Mutex, Once, OnceLock};

use gpui::Window;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};

use super::draw::{self, Inks};
use super::{Badge, Tally, Tone};
use crate::notify::platform::{
    DefSubclassProc, Hwnd, RemoveWindowSubclass, SM_CXSMICON, SetWindowSubclass, WM_NCDESTROY,
};

/// A COM class or interface id, as the system reads it.
#[repr(C)]
struct Guid {
    data1: u32,
    data2: u16,
    data3: u16,
    data4: [u8; 8],
}

/// `CLSID_TaskbarList`.
const TASKBAR_LIST: Guid = Guid {
    data1: 0x56fd_f344,
    data2: 0xfd6d,
    data3: 0x11d0,
    data4: [0x95, 0x8a, 0x00, 0x60, 0x97, 0xc9, 0xa0, 0x90],
};
/// `IID_ITaskbarList3`.
const TASKBAR_LIST3: Guid = Guid {
    data1: 0xea1a_fb91,
    data2: 0x9e28,
    data3: 0x4b86,
    data4: [0x90, 0xe9, 0x9e, 0x9f, 0x8a, 0x5e, 0xef, 0xaf],
};

/// `ITaskbarList3`'s table of methods, up to the overlay: the ones called typed, the others
/// kept as their places.
#[repr(C)]
struct TaskbarMethods {
    query_interface: usize,
    add_ref: usize,
    release: unsafe extern "system" fn(*mut Taskbar) -> u32,
    hr_init: unsafe extern "system" fn(*mut Taskbar) -> i32,
    /// From `AddTab` to `ThumbBarSetImageList`, through `ITaskbarList2` and `ITaskbarList3`.
    between: [usize; 14],
    set_overlay_icon: unsafe extern "system" fn(*mut Taskbar, Hwnd, *mut c_void, *const u16) -> i32,
}

/// An `ITaskbarList3` object: its table first, as every COM object.
#[repr(C)]
struct Taskbar {
    methods: *const TaskbarMethods,
}

#[repr(C)]
struct Point {
    x: i32,
    y: i32,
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

/// `BITMAPINFO` for a 32-bit picture, no colors table.
#[repr(C)]
struct BitmapInfo {
    size: u32,
    width: i32,
    height: i32,
    planes: u16,
    bit_count: u16,
    compression: u32,
    size_image: u32,
    x_per_meter: i32,
    y_per_meter: i32,
    colors_used: u32,
    colors_important: u32,
    colors: [u32; 1],
}

/// `ICONINFO`.
#[repr(C)]
struct IconInfo {
    icon: i32,
    x_hotspot: u32,
    y_hotspot: u32,
    mask: *mut c_void,
    color: *mut c_void,
}

#[link(name = "ole32")]
unsafe extern "system" {
    fn CoInitializeEx(reserved: *mut c_void, flags: u32) -> i32;
    fn CoCreateInstance(
        class: *const Guid,
        outer: *mut c_void,
        context: u32,
        interface: *const Guid,
        out: *mut *mut c_void,
    ) -> i32;
}

#[link(name = "user32")]
unsafe extern "system" {
    fn GetMessageW(msg: *mut Msg, hwnd: Hwnd, min: u32, max: u32) -> i32;
    fn PeekMessageW(msg: *mut Msg, hwnd: Hwnd, min: u32, max: u32, remove: u32) -> i32;
    fn TranslateMessage(msg: *const Msg) -> i32;
    fn DispatchMessageW(msg: *const Msg) -> isize;
    fn PostThreadMessageW(thread: u32, msg: u32, wparam: usize, lparam: isize) -> i32;
    fn RegisterWindowMessageW(name: *const u16) -> u32;
    fn GetSystemMetrics(index: i32) -> i32;
    fn GetSystemMetricsForDpi(index: i32, dpi: u32) -> i32;
    fn GetDpiForWindow(hwnd: Hwnd) -> u32;
    fn DestroyIcon(icon: *mut c_void) -> i32;
    fn GetDC(hwnd: Hwnd) -> *mut c_void;
    fn ReleaseDC(hwnd: Hwnd, dc: *mut c_void) -> i32;
    fn CreateIconIndirect(info: *const IconInfo) -> *mut c_void;
}

#[link(name = "gdi32")]
unsafe extern "system" {
    fn CreateDIBSection(
        dc: *mut c_void,
        info: *const BitmapInfo,
        usage: u32,
        bits: *mut *mut c_void,
        section: *mut c_void,
        offset: u32,
    ) -> *mut c_void;
    fn CreateBitmap(
        width: i32,
        height: i32,
        planes: u32,
        bit_count: u32,
        bits: *const c_void,
    ) -> *mut c_void;
    fn DeleteObject(object: *mut c_void) -> i32;
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetCurrentThreadId() -> u32;
}

const COINIT_APARTMENTTHREADED: u32 = 0x2;
const COINIT_DISABLE_OLE1DDE: u32 = 0x4;
const CLSCTX_INPROC_SERVER: u32 = 0x1;
const PM_NOREMOVE: u32 = 0;
const WM_USER: u32 = 0x0400;
/// The window's scale changed: moved to a screen of another scale, or that screen's changed.
const WM_DPICHANGED: u32 = 0x02E0;
/// What wakes the badge's thread (`WM_APP` and a number of ours); `wparam` 1: put it back even
/// if unchanged (the button was made again).
const WM_BADGE: u32 = 0x8000 + 0x1A5;
/// The subclass's id, apart from the resize bands' (`edges`) and the notifications' (`notify`).
const SUBCLASS: usize = 0xa1_0003;

/// The window whose button wears the badge, as a number (0: none yet, or gone).
static APP: AtomicIsize = AtomicIsize::new(0);
/// The latest badge asked and its words, read by the thread when woken.
static WANTED: Mutex<Option<(Option<Badge>, String)>> = Mutex::new(None);
/// The badge's thread, once its messages can be posted to it (0: not yet, or it could not
/// start).
static THREAD: AtomicU32 = AtomicU32::new(0);
static STARTED: Once = Once::new();

/// The window hears its button made (`heard`), from as early as the app can listen: the taskbar
/// takes a badge only once it has made the button. A badge put before (the button made before
/// the window listened) is tried once, and put back when the button is made again.
pub(super) fn watch(window: &Window) {
    let Some(hwnd) = hwnd_of(window) else {
        return;
    };
    if APP.swap(hwnd as isize, Ordering::SeqCst) != hwnd as isize {
        // SAFETY: `hwnd` is this live window's handle, and this is its thread, as the subclass
        // asks; it runs on that thread and removes itself as the window is destroyed.
        if unsafe { SetWindowSubclass(hwnd, heard, SUBCLASS, 0) } == 0 {
            tracing::warn!("badge: a button made again will not get its badge back");
        }
    }
}

/// The window's button shows `tally`: asked to the badge's thread, never waited on.
pub(super) fn show(window: &Window, tally: Tally) {
    watch(window);
    if APP.load(Ordering::SeqCst) == 0 {
        return;
    }
    if let Ok(mut wanted) = WANTED.lock() {
        // Owned: the words cross to the badge's thread.
        *wanted = Some((tally.badge(), tally.said()));
    }
    STARTED.call_once(|| {
        let started = std::thread::Builder::new()
            // Allocated: the thread's name, once a run.
            .name("a1pa-badge".into())
            .spawn(run);
        if let Err(e) = started {
            tracing::warn!("badge: its thread did not start: {e}");
        }
    });
    wake(false);
}

fn hwnd_of(window: &Window) -> Option<Hwnd> {
    let handle = HasWindowHandle::window_handle(window).ok()?;
    let RawWindowHandle::Win32(h) = handle.as_raw() else {
        return None;
    };
    Some(h.hwnd.get() as Hwnd)
}

/// The badge's thread reads the badge asked; `again`: puts it back even if unchanged. Before the
/// thread can hear it, it reads the badge as it starts.
fn wake(again: bool) {
    let thread = THREAD.load(Ordering::SeqCst);
    if thread != 0 {
        // SAFETY: a message with no pointer in it, to a thread of this process.
        unsafe { PostThreadMessageW(thread, WM_BADGE, usize::from(again), 0) };
    }
}

/// The message the taskbar sends a window whose button it made (0: none could be named).
fn button_made() -> u32 {
    static MADE: OnceLock<u32> = OnceLock::new();
    *MADE.get_or_init(|| {
        // Allocated: the name as the system reads it, once a run.
        let name: Vec<u16> = "TaskbarButtonCreated".encode_utf16().chain([0]).collect();
        // SAFETY: a name ending in a zero, alive through the call.
        unsafe { RegisterWindowMessageW(name.as_ptr()) }
    })
}

/// The window hears its button made again: the badge goes back on it.
unsafe extern "system" fn heard(
    hwnd: Hwnd,
    msg: u32,
    wparam: usize,
    lparam: isize,
    _id: usize,
    _data: usize,
) -> isize {
    let made = button_made();
    if made != 0 && msg == made {
        wake(true);
    }
    // The badge's icons are made at the window's scale: made again, and the badge put anew.
    if msg == WM_DPICHANGED {
        wake(false);
    }
    if msg == WM_NCDESTROY {
        APP.store(0, Ordering::SeqCst);
        // SAFETY: the subclass set on this window, removed as it goes.
        unsafe { RemoveWindowSubclass(hwnd, heard, SUBCLASS) };
    }
    // SAFETY: the message as it came, to the next procedure of this window.
    unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) }
}

/// The badge's thread: the badges asked until the app ends.
fn run() {
    let mut msg = Msg {
        hwnd: std::ptr::null_mut(),
        message: 0,
        wparam: 0,
        lparam: 0,
        time: 0,
        pt: Point { x: 0, y: 0 },
        private: 0,
    };
    // SAFETY: makes this thread's message queue (nothing is taken from it), with a whole `MSG`
    // it owns; then COM for this thread, an apartment of its own, kept as long as the thread.
    let joined = unsafe {
        PeekMessageW(
            &mut msg,
            std::ptr::null_mut(),
            WM_USER,
            WM_USER,
            PM_NOREMOVE,
        );
        CoInitializeEx(
            std::ptr::null_mut(),
            COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE,
        )
    };
    if joined < 0 {
        tracing::warn!("badge: COM did not start ({joined:#x})");
        return;
    }
    // SAFETY: reads this thread's own id.
    THREAD.store(unsafe { GetCurrentThreadId() }, Ordering::SeqCst);
    let mut worn = Worn {
        taskbar: None,
        told: false,
        put: None,
        side: 0,
        icons: [[std::ptr::null_mut(); Badge::MOST as usize]; 2],
    };
    worn.put_on(false);
    // SAFETY: the loop of this thread's messages, with a whole `MSG` it owns.
    unsafe {
        while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
            if msg.hwnd.is_null() && msg.message == WM_BADGE {
                worn.put_on(msg.wparam != 0);
                continue;
            }
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}

/// A new taskbar's object, started; else the step that failed and the system's code.
fn new_taskbar() -> Result<*mut Taskbar, (&'static str, i32)> {
    let mut object: *mut c_void = std::ptr::null_mut();
    // SAFETY: the ids live through the call, which writes the object into `object`; the object
    // is used only as `ITaskbarList3`, the interface asked, and released if it cannot start.
    unsafe {
        let created = CoCreateInstance(
            &TASKBAR_LIST,
            std::ptr::null_mut(),
            CLSCTX_INPROC_SERVER,
            &TASKBAR_LIST3,
            &mut object,
        );
        if created < 0 || object.is_null() {
            return Err(("made", created));
        }
        let taskbar = object.cast::<Taskbar>();
        let started = ((*(*taskbar).methods).hr_init)(taskbar);
        if started < 0 {
            ((*(*taskbar).methods).release)(taskbar);
            return Err(("started", started));
        }
        Ok(taskbar)
    }
}

/// What the button wears, on the badge's thread.
struct Worn {
    /// The taskbar's object, made when a badge is first put on: none while there is no taskbar
    /// (Explorer not started yet, or a desktop without one), tried again at the next badge or the
    /// next button made; let go when it refuses a badge, and made anew.
    taskbar: Option<*mut Taskbar>,
    /// A taskbar missing was said in the log: once a run.
    told: bool,
    /// The badge last put on the button (None: none yet).
    put: Option<(Option<Badge>, String)>,
    /// The size the icons are made at (0: none made yet).
    side: u32,
    /// Each badge's icon, by its tone and its figure, made the first time it shows at `side` and
    /// kept until the window's scale changes (twenty small icons at most).
    icons: [[*mut c_void; Badge::MOST as usize]; 2],
}

impl Worn {
    /// The badge asked goes on the button, unless it wears it already (`again`: it may not).
    fn put_on(&mut self, again: bool) {
        // Copied: the badge asked leaves the lock before the taskbar is called (a count and a
        // few words).
        let Some(wanted) = WANTED.lock().ok().and_then(|w| w.clone()) else {
            return;
        };
        let hwnd = APP.load(Ordering::SeqCst) as Hwnd;
        if hwnd.is_null() {
            return;
        }
        // A scale changed since the last badge makes its icons again, and puts it anew.
        let rescaled = self.rescale(hwnd);
        if !again && !rescaled && self.put.as_ref() == Some(&wanted) {
            return;
        }
        let Some(taskbar) = self.taskbar() else {
            return;
        };
        let (badge, said) = &wanted;
        let icon = match badge {
            Some(b) if self.side > 0 => self.icon(*b),
            _ => std::ptr::null_mut(),
        };
        // Allocated: the words as the system reads them, once per badge put.
        let words: Vec<u16> = said.encode_utf16().chain([0]).collect();
        let words = if icon.is_null() {
            std::ptr::null()
        } else {
            words.as_ptr()
        };
        // SAFETY: the object is alive until released below; `hwnd` names a window (a gone one is
        // refused); the icon and the words live through the call, the taskbar copies the icon.
        let took = unsafe { ((*(*taskbar).methods).set_overlay_icon)(taskbar, hwnd, icon, words) };
        if took >= 0 {
            self.put = Some(wanted);
            return;
        }
        // A button not made yet, or a taskbar gone with Explorer: the badge goes on when a
        // button is made (`heard`), by an object made anew.
        tracing::debug!("badge: the taskbar did not take it ({took:#x})");
        self.taskbar = None;
        // SAFETY: the object this thread made, released once and forgotten.
        unsafe { ((*(*taskbar).methods).release)(taskbar) };
    }

    /// The taskbar's object, made if it is not there yet (None: no taskbar now).
    fn taskbar(&mut self) -> Option<*mut Taskbar> {
        if self.taskbar.is_none() {
            match new_taskbar() {
                Ok(taskbar) => self.taskbar = Some(taskbar),
                Err((step, code)) if !self.told => {
                    self.told = true;
                    tracing::warn!("badge: no taskbar for now, its object not {step} ({code:#x})");
                }
                Err(_) => {}
            }
        }
        self.taskbar
    }

    /// `badge`'s icon, made the first time (null: the system made none, the button stays bare).
    fn icon(&mut self, badge: Badge) -> *mut c_void {
        let side = self.side;
        let tone = match badge.tone {
            Tone::Waiting => 0,
            Tone::Finished => 1,
        };
        // A figure is from 1 to `Badge::MOST` (`Tally::badge`): its place, from 0.
        let Some(slot) = usize::from(badge.figure)
            .checked_sub(1)
            .and_then(|k| self.icons[tone].get_mut(k))
        else {
            return std::ptr::null_mut();
        };
        if slot.is_null() {
            *slot = made(&draw::badge(badge, side, inks()), side);
        }
        *slot
    }

    /// The icons follow the window's scale now: those of another size let go; true when the
    /// size changed (none known: the icons stay as they are, none made at first).
    fn rescale(&mut self, hwnd: Hwnd) -> bool {
        let Some(side) = side(hwnd) else {
            return false;
        };
        if side == self.side {
            return false;
        }
        for icon in self.icons.iter_mut().flatten() {
            if !icon.is_null() {
                // SAFETY: an icon this thread made; the taskbar holds its own copy of the one
                // it wears.
                unsafe { DestroyIcon(*icon) };
                *icon = std::ptr::null_mut();
            }
        }
        self.side = side;
        true
    }
}

/// The size of the badge's icons: the system's small icons at the scale of the window's screen,
/// whose taskbar shows its button (with buttons on every taskbar, the one where the user works),
/// else at the system's (None: no size known). Read at each badge put and each change of scale.
fn side(hwnd: Hwnd) -> Option<u32> {
    // SAFETY: the system's metrics and a window's scale (0 for a window gone).
    let side = unsafe {
        let dpi = GetDpiForWindow(hwnd);
        if dpi > 0 {
            GetSystemMetricsForDpi(SM_CXSMICON, dpi)
        } else {
            GetSystemMetrics(SM_CXSMICON)
        }
    };
    u32::try_from(side).ok().filter(|&side| side > 0)
}

/// The badge's inks: the dark theme's, whatever the app's (the logo under it is dark on every
/// taskbar). Made once.
fn inks() -> &'static Inks {
    static INKS: OnceLock<Inks> = OnceLock::new();
    INKS.get_or_init(|| {
        let theme = alpaa_ui::Theme::new(
            alpaa_ui::Appearance::Dark,
            gpui::SharedString::default(),
            gpui::SharedString::default(),
        );
        let rgb = |c: gpui::Hsla| {
            let c = gpui::Rgba::from(c);
            [c.r, c.g, c.b]
        };
        Inks {
            dark: rgb(theme.bg_app),
            light: rgb(theme.text),
            warning: rgb(theme.warning),
        }
    })
}

/// An icon of `pixels`, `side` pixels square (null: the system made none).
fn made(pixels: &[u32], side: u32) -> *mut c_void {
    let (Ok(width), Ok(rows)) = (i32::try_from(side), usize::try_from(side)) else {
        return std::ptr::null_mut();
    };
    let info = BitmapInfo {
        size: 40,
        width,
        // Rows from the top, as `pixels` holds them.
        height: -width,
        planes: 1,
        bit_count: 32,
        compression: 0,
        size_image: 0,
        x_per_meter: 0,
        y_per_meter: 0,
        colors_used: 0,
        colors_important: 0,
        colors: [0],
    };
    // Allocated: the mask the system asks with a picture of 32 bits, which its alpha makes
    // unused, all clear (rows of whole 16-bit words), once per icon made.
    let mask_bits = vec![0u8; rows.div_ceil(16) * 2 * rows];
    let mut bits: *mut c_void = std::ptr::null_mut();
    // SAFETY: `info` and `mask_bits` live through the calls; the picture's memory holds
    // `side * side` pixels of 32 bits, as many as `pixels` (`draw::badge`), and is written
    // before the icon copies it; both bitmaps are deleted once the icon holds its own copy.
    unsafe {
        let dc = GetDC(std::ptr::null_mut());
        let color = CreateDIBSection(dc, &info, 0, &mut bits, std::ptr::null_mut(), 0);
        ReleaseDC(std::ptr::null_mut(), dc);
        if color.is_null() || bits.is_null() || pixels.len() != rows * rows {
            if !color.is_null() {
                DeleteObject(color);
            }
            return std::ptr::null_mut();
        }
        std::ptr::copy_nonoverlapping(pixels.as_ptr(), bits.cast::<u32>(), pixels.len());
        let mask = CreateBitmap(width, width, 1, 1, mask_bits.as_ptr().cast());
        let icon = CreateIconIndirect(&IconInfo {
            icon: 1,
            x_hotspot: 0,
            y_hotspot: 0,
            mask,
            color,
        });
        DeleteObject(color);
        if !mask.is_null() {
            DeleteObject(mask);
        }
        icon
    }
}
