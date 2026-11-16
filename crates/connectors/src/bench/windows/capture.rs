//! A full-window DIB, read without touching the screen's pixels or its foreground window.

use std::collections::HashSet;
use std::ffi::c_void;
use std::io;
use std::sync::{Mutex, OnceLock};

use image::ImageEncoder;

use super::{Dpi, Frame, GetWindowRect, Handle, Rect, checked};

#[repr(C)]
struct BitmapInfo {
    size: u32,
    width: i32,
    height: i32,
    planes: u16,
    bits: u16,
    compression: u32,
    image_size: u32,
    x_pixels: i32,
    y_pixels: i32,
    used: u32,
    important: u32,
    colors: [u32; 1],
}

#[link(name = "user32")]
unsafe extern "system" {
    fn PrintWindow(window: Handle, dc: Handle, flags: u32) -> i32;
    fn IsHungAppWindow(window: Handle) -> i32;
}

#[link(name = "gdi32")]
unsafe extern "system" {
    fn CreateCompatibleDC(dc: Handle) -> Handle;
    fn CreateDIBSection(
        dc: Handle,
        info: *const BitmapInfo,
        usage: u32,
        bits: *mut *mut c_void,
        section: Handle,
        offset: u32,
    ) -> Handle;
    fn SelectObject(dc: Handle, object: Handle) -> Handle;
    fn DeleteObject(object: Handle) -> i32;
    fn DeleteDC(dc: Handle) -> i32;
    fn GdiFlush() -> i32;
}

struct Dib {
    dc: Handle,
    bitmap: Handle,
    previous: Handle,
}

impl Drop for Dib {
    fn drop(&mut self) {
        // SAFETY: all handles came from GDI; restore its old selection before deleting our DIB.
        unsafe {
            if !self.previous.is_null() {
                SelectObject(self.dc, self.previous);
            }
            if !self.bitmap.is_null() {
                DeleteObject(self.bitmap);
            }
            if !self.dc.is_null() {
                DeleteDC(self.dc);
            }
        }
    }
}

static CAPTURING: OnceLock<Mutex<HashSet<u64>>> = OnceLock::new();

struct Capturing(u64);

impl Drop for Capturing {
    fn drop(&mut self) {
        if let Some(active) = CAPTURING.get() {
            active
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .remove(&self.0);
        }
    }
}

pub(in crate::bench) fn capture(owner: &str, id: u64) -> io::Result<Frame> {
    checked(owner, id)?;
    if !CAPTURING
        .get_or_init(|| Mutex::new(HashSet::new()))
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(id)
    {
        return Err(io::Error::new(
            io::ErrorKind::WouldBlock,
            "This window's previous capture has not returned yet.",
        ));
    }
    let capturing = Capturing(id);
    // Owned: a capture worker can outlive its caller when a target hangs in PrintWindow. At most
    // one worker exists per window; later requests report busy rather than leaking more threads.
    let owner = owner.to_owned();
    let (send, receive) = std::sync::mpsc::sync_channel(1);
    std::thread::Builder::new().spawn(move || {
        let _capturing = capturing;
        let _ = send.send(capture_frame(&owner, id));
    })?;
    receive
        .recv_timeout(std::time::Duration::from_secs(2))
        .map_err(|_| {
            io::Error::new(
                io::ErrorKind::TimedOut,
                "The application did not return its capture within two seconds.",
            )
        })?
}

fn capture_frame(owner: &str, id: u64) -> io::Result<Frame> {
    super::enter(owner)?;
    let window = checked(owner, id)?;
    let _dpi = Dpi::for_window(window);
    let mut rect = Rect::default();
    // SAFETY: a checked target window, writable RECT; a gone target only fails.
    if unsafe { GetWindowRect(window, &mut rect) } == 0 {
        return Err(io::Error::last_os_error());
    }
    let (width, height) = (rect.right - rect.left, rect.bottom - rect.top);
    // A corrupt size must not overflow pointer arithmetic or ask for unbounded image memory.
    if width <= 0 || height <= 0 || i64::from(width) * i64::from(height) > 268_435_456 {
        return Err(io::Error::other("The window has no capturable size."));
    }
    // SAFETY: a checked target. A known hung app cannot render a synchronous PrintWindow.
    if unsafe { IsHungAppWindow(window) } != 0 {
        return Err(io::Error::other(
            "This application is not responding to capture.",
        ));
    }
    // SAFETY: a memory DC is independent of the user's desktop DC.
    let dc = unsafe { CreateCompatibleDC(std::ptr::null_mut()) };
    if dc.is_null() {
        return Err(io::Error::last_os_error());
    }
    let mut dib = Dib {
        dc,
        bitmap: std::ptr::null_mut(),
        previous: std::ptr::null_mut(),
    };
    let info = BitmapInfo {
        size: 40,
        width,
        height: -height,
        planes: 1,
        bits: 32,
        compression: 0,
        image_size: 0,
        x_pixels: 0,
        y_pixels: 0,
        used: 0,
        important: 0,
        colors: [0],
    };
    let mut bits = std::ptr::null_mut();
    // SAFETY: the BITMAPINFOHEADER describes a top-down, 32-bit RGB DIB; bits is writable.
    dib.bitmap = unsafe { CreateDIBSection(dc, &info, 0, &mut bits, std::ptr::null_mut(), 0) };
    if dib.bitmap.is_null() || bits.is_null() {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: this bitmap belongs to us and is not selected into any other DC.
    dib.previous = unsafe { SelectObject(dc, dib.bitmap) };
    // SAFETY: only this checked window is asked to render into our memory DC.
    if unsafe { PrintWindow(window, dc, 2) } == 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: flush this thread's GDI batch before reading the DIB memory directly.
    unsafe { GdiFlush() };
    let len = width as usize * height as usize * 4;
    // SAFETY: the live DIB contains exactly width * height BGRA pixels; none escape its owner.
    let pixels = unsafe { std::slice::from_raw_parts_mut(bits.cast::<u8>(), len) };
    for pixel in pixels.chunks_exact_mut(4) {
        pixel.swap(0, 2);
        pixel[3] = 255;
    }
    // Owned compressed output: a capture survives the memory DIB and crosses the engine boundary.
    let mut png = Vec::new();
    image::codecs::png::PngEncoder::new(&mut png)
        .write_image(
            pixels,
            width as u32,
            height as u32,
            image::ExtendedColorType::Rgba8,
        )
        .map_err(io::Error::other)?;
    Ok(Frame {
        window: id,
        width: width as u32,
        height: height as u32,
        png,
    })
}
