//! The edges that resize the window where it draws its own title bar (Windows): a band of the
//! system's width (`SM_CXSIZEFRAME` plus `SM_CXPADDEDBORDER`, about 8 px at 100 %, scaled with
//! the screen) on every side, the top included, over the title bar's drag area and its buttons,
//! as the system's own windows have it; each corner reaches twice as far along its edges as the
//! band is wide, so a corner is easy to catch. Maximized or full screen, there is no band: the
//! top moves the window again. GPUI answers the system's hit test from the title bar's places
//! first, so the top band was the drag area: the window's procedure is subclassed to answer the
//! bands before GPUI does.

use gpui::Window;

/// Gives `window` its resize bands (once, as it opens).
pub fn widen(window: &Window) {
    platform::widen(window);
}

/// The edge a point resizes, as the system names it (`HT*`), for a point `(x, y)` of a window
/// `w` by `h` (physical pixels, from its top left corner) with bands `band` wide; None inside.
#[cfg_attr(not(windows), allow(dead_code))]
fn hit(x: i32, y: i32, w: i32, h: i32, band: i32) -> Option<u32> {
    const LEFT: u32 = 10;
    const RIGHT: u32 = 11;
    const TOP: u32 = 12;
    const TOP_LEFT: u32 = 13;
    const TOP_RIGHT: u32 = 14;
    const BOTTOM: u32 = 15;
    const BOTTOM_LEFT: u32 = 16;
    const BOTTOM_RIGHT: u32 = 17;
    if x < 0 || y < 0 || x >= w || y >= h || band <= 0 {
        return None;
    }
    let corner = 2 * band;
    let (top, bottom) = (y < band, y >= h - band);
    let (left, right) = (x < band, x >= w - band);
    let (near_top, near_bottom) = (y < corner, y >= h - corner);
    let (near_left, near_right) = (x < corner, x >= w - corner);
    Some(match () {
        _ if (top && near_left) || (left && near_top) => TOP_LEFT,
        _ if (top && near_right) || (right && near_top) => TOP_RIGHT,
        _ if (bottom && near_left) || (left && near_bottom) => BOTTOM_LEFT,
        _ if (bottom && near_right) || (right && near_bottom) => BOTTOM_RIGHT,
        _ if top => TOP,
        _ if bottom => BOTTOM,
        _ if left => LEFT,
        _ if right => RIGHT,
        _ => return None,
    })
}

#[cfg(windows)]
mod platform {
    use std::ffi::c_void;

    use gpui::Window;
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};

    type Subclass =
        unsafe extern "system" fn(*mut c_void, u32, usize, isize, usize, usize) -> isize;

    #[link(name = "comctl32")]
    unsafe extern "system" {
        fn SetWindowSubclass(hwnd: *mut c_void, proc_: Subclass, id: usize, data: usize) -> i32;
        fn RemoveWindowSubclass(hwnd: *mut c_void, proc_: Subclass, id: usize) -> i32;
        fn DefSubclassProc(hwnd: *mut c_void, msg: u32, wparam: usize, lparam: isize) -> isize;
    }

    #[link(name = "user32")]
    unsafe extern "system" {
        fn GetWindowRect(hwnd: *mut c_void, rect: *mut Rect) -> i32;
        fn IsZoomed(hwnd: *mut c_void) -> i32;
        fn GetWindowLongPtrW(hwnd: *mut c_void, index: i32) -> isize;
        fn GetDpiForWindow(hwnd: *mut c_void) -> u32;
        fn GetSystemMetricsForDpi(index: i32, dpi: u32) -> i32;
    }

    #[repr(C)]
    #[derive(Default)]
    struct Rect {
        left: i32,
        top: i32,
        right: i32,
        bottom: i32,
    }

    const WM_NCHITTEST: u32 = 0x0084;
    const WM_NCDESTROY: u32 = 0x0082;
    const GWL_STYLE: i32 = -16;
    /// Full screen takes it off (GPUI), and the band with it.
    const WS_THICKFRAME: isize = 0x0004_0000;
    const SM_CXSIZEFRAME: i32 = 32;
    const SM_CXPADDEDBORDER: i32 = 92;
    /// This subclass's number among the window's.
    const ID: usize = 0xa1;

    pub(super) fn widen(window: &Window) {
        let Ok(handle) = HasWindowHandle::window_handle(window) else {
            return;
        };
        let RawWindowHandle::Win32(h) = handle.as_raw() else {
            return;
        };
        let hwnd = h.hwnd.get() as *mut c_void;
        // SAFETY: `hwnd` is this live window's handle; the subclass is called on its thread,
        // and removes itself as the window is destroyed (WM_NCDESTROY).
        if unsafe { SetWindowSubclass(hwnd, bands, ID, 0) } == 0 {
            tracing::warn!("window: the resize bands could not be set");
        }
    }

    /// Answers the hit test in the bands; everything else goes on to GPUI.
    unsafe extern "system" fn bands(
        hwnd: *mut c_void,
        msg: u32,
        wparam: usize,
        lparam: isize,
        _: usize,
        _: usize,
    ) -> isize {
        if msg == WM_NCHITTEST
            && let Some(code) = band_at(hwnd, lparam)
        {
            return code as isize;
        }
        if msg == WM_NCDESTROY {
            // SAFETY: the same window, procedure and number as set in `widen`.
            unsafe { RemoveWindowSubclass(hwnd, bands, ID) };
        }
        // SAFETY: passes the message on, unchanged, to the next procedure of this window.
        unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) }
    }

    fn band_at(hwnd: *mut c_void, lparam: isize) -> Option<u32> {
        // SAFETY: `hwnd` is the window whose message this is; each call only reads its state.
        let (zoomed, style, dpi) = unsafe {
            (
                IsZoomed(hwnd) != 0,
                GetWindowLongPtrW(hwnd, GWL_STYLE),
                GetDpiForWindow(hwnd),
            )
        };
        if zoomed || style & WS_THICKFRAME == 0 {
            return None;
        }
        let mut r = Rect::default();
        // SAFETY: writes one RECT through the pointer, to a local that outlives the call.
        if unsafe { GetWindowRect(hwnd, &mut r) } == 0 {
            return None;
        }
        // SAFETY: reads two system metrics for this window's DPI.
        let band = unsafe {
            GetSystemMetricsForDpi(SM_CXSIZEFRAME, dpi)
                + GetSystemMetricsForDpi(SM_CXPADDEDBORDER, dpi)
        };
        // The pointer, in screen coordinates, signed (a second screen may sit left or above).
        let x = i32::from(lparam as u16 as i16);
        let y = i32::from((lparam >> 16) as u16 as i16);
        super::hit(
            x - r.left,
            y - r.top,
            r.right - r.left,
            r.bottom - r.top,
            band,
        )
    }
}

#[cfg(not(windows))]
mod platform {
    /// The system or the self-drawn frame (`workspace::chrome`) resizes the window there.
    pub(super) fn widen(_: &gpui::Window) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A band of the system's width on each side, the top included; corners reach twice as far;
    /// nothing inside.
    #[test]
    fn every_edge_resizes_and_the_corners_reach_further() {
        let at = |x, y| hit(x, y, 1000, 800, 8);
        assert_eq!(at(500, 0), Some(12), "the top, over the title bar");
        assert_eq!(at(500, 7), Some(12));
        assert_eq!(at(500, 8), None, "inside");
        assert_eq!(at(10, 2), Some(13), "a corner reaches along the top");
        assert_eq!(at(2, 12), Some(13), "and along the side");
        assert_eq!(at(990, 3), Some(14));
        assert_eq!(at(3, 400), Some(10));
        assert_eq!(at(995, 400), Some(11));
        assert_eq!(at(500, 795), Some(15));
        assert_eq!(at(5, 790), Some(16));
        assert_eq!(at(985, 799), Some(17));
        assert_eq!(at(500, 400), None);
        assert_eq!(at(-1, 400), None, "outside");
    }
}
