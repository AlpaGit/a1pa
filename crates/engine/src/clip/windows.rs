//! Windows' clipboard, read in every form a paste may join (`Forms`): the registered "PNG",
//! "JFIF" and "GIF" formats, CF_DIBV5 and CF_DIB, "HTML Format", CF_HDROP and CF_UNICODETEXT.

use std::ffi::c_void;
use std::path::PathBuf;

use super::{Clip, Forms, Pasted, pick};

const CF_UNICODETEXT: u32 = 13;
const CF_DIB: u32 = 8;
const CF_DIBV5: u32 = 17;
const CF_HDROP: u32 = 15;

/// Memory the clipboard takes from `SetClipboardData` (movable, as it asks).
const GMEM_MOVEABLE: u32 = 0x0002;

#[link(name = "user32")]
unsafe extern "system" {
    fn OpenClipboard(owner: *mut c_void) -> i32;
    fn CloseClipboard() -> i32;
    fn EmptyClipboard() -> i32;
    fn IsClipboardFormatAvailable(format: u32) -> i32;
    fn GetClipboardData(format: u32) -> *mut c_void;
    fn SetClipboardData(format: u32, mem: *mut c_void) -> *mut c_void;
    fn RegisterClipboardFormatW(name: *const u16) -> u32;
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GlobalAlloc(flags: u32, bytes: usize) -> *mut c_void;
    fn GlobalFree(mem: *mut c_void) -> *mut c_void;
    fn GlobalLock(mem: *mut c_void) -> *mut c_void;
    fn GlobalUnlock(mem: *mut c_void) -> i32;
    fn GlobalSize(mem: *mut c_void) -> usize;
    fn Sleep(ms: u32);
}

/// Puts `text` on the clipboard as Unicode text. False: the clipboard stayed held by another
/// program, or refused it.
pub(super) fn write(text: &str) -> bool {
    // Allocated: the text in UTF-16 with Windows' line ends, NUL-ended, copied into the
    // clipboard's own memory.
    let mut wide: Vec<u16> = Vec::with_capacity(text.len() + 1);
    let mut before = 0u16;
    for unit in text.encode_utf16() {
        if unit == u16::from(b'\n') && before != u16::from(b'\r') {
            wide.push(u16::from(b'\r'));
        }
        wide.push(unit);
        before = unit;
    }
    wide.push(0);
    let Some(_open) = Open::new() else {
        return false;
    };
    // SAFETY: the clipboard is open (`_open`) on this thread; the memory is allocated for the
    // whole text and written only within it while locked; once `SetClipboardData` takes it, the
    // clipboard owns it (freed here only when it was not taken).
    unsafe {
        if EmptyClipboard() == 0 {
            return false;
        }
        let mem = GlobalAlloc(GMEM_MOVEABLE, wide.len() * 2);
        if mem.is_null() {
            return false;
        }
        let to = GlobalLock(mem) as *mut u16;
        if to.is_null() {
            GlobalFree(mem);
            return false;
        }
        std::ptr::copy_nonoverlapping(wide.as_ptr(), to, wide.len());
        GlobalUnlock(mem);
        if SetClipboardData(CF_UNICODETEXT, mem).is_null() {
            GlobalFree(mem);
            return false;
        }
    }
    true
}

#[link(name = "shell32")]
unsafe extern "system" {
    fn DragQueryFileW(drop: *mut c_void, index: u32, file: *mut u16, len: u32) -> u32;
}

/// The clipboard, open while it lives: another program may hold it a moment (it is then tried
/// again a few times, briefly).
struct Open;

impl Open {
    fn new() -> Option<Open> {
        for _ in 0..5 {
            // SAFETY: no owner window; the clipboard is closed when `Open` drops.
            if unsafe { OpenClipboard(std::ptr::null_mut()) } != 0 {
                return Some(Open);
            }
            // SAFETY: a plain wait.
            unsafe { Sleep(10) };
        }
        None
    }
}

impl Drop for Open {
    fn drop(&mut self) {
        // SAFETY: opened by `Open::new`, on this thread.
        unsafe { CloseClipboard() };
    }
}

fn registered(name: &str) -> u32 {
    // Allocated: the name in UTF-16, NUL-ended, for the call (a few names, a few bytes each).
    let wide: Vec<u16> = name.encode_utf16().chain(Some(0)).collect();
    // SAFETY: a NUL-terminated UTF-16 string that lives through the call.
    unsafe { RegisterClipboardFormatW(wide.as_ptr()) }
}

/// The bytes of a format the clipboard holds, copied out (the clipboard owns its memory).
fn bytes(_open: &Open, format: u32) -> Option<Vec<u8>> {
    // SAFETY: the clipboard is open (`_open`); a handle it gives is valid until it closes, and
    // locked memory is read only within its size.
    unsafe {
        if IsClipboardFormatAvailable(format) == 0 {
            return None;
        }
        let handle = GetClipboardData(format);
        if handle.is_null() {
            return None;
        }
        let size = GlobalSize(handle);
        let data = GlobalLock(handle) as *const u8;
        if data.is_null() {
            return None;
        }
        // Copied: the clipboard's memory is its own, and gone once it closes.
        let out = std::slice::from_raw_parts(data, size).to_vec();
        GlobalUnlock(handle);
        Some(out)
    }
}

fn text(open: &Open) -> Option<String> {
    let raw = bytes(open, CF_UNICODETEXT)?;
    // Allocated: the UTF-16 units, to be read as a string (the bytes may not be aligned).
    let wide: Vec<u16> = raw
        .chunks_exact(2)
        .map(|c| u16::from_le_bytes([c[0], c[1]]))
        .take_while(|&c| c != 0)
        .collect();
    Some(String::from_utf16_lossy(&wide))
}

fn files(_open: &Open) -> Vec<PathBuf> {
    // SAFETY: the clipboard is open; a CF_HDROP handle is read by DragQueryFileW alone, each
    // name into a buffer one longer than its length.
    unsafe {
        if IsClipboardFormatAvailable(CF_HDROP) == 0 {
            return Vec::new();
        }
        let drop = GetClipboardData(CF_HDROP);
        if drop.is_null() {
            return Vec::new();
        }
        let count = DragQueryFileW(drop, u32::MAX, std::ptr::null_mut(), 0);
        // Allocated: the paths, owned past the clipboard's close.
        let mut out = Vec::new();
        for k in 0..count {
            let len = DragQueryFileW(drop, k, std::ptr::null_mut(), 0);
            // Allocated: one name's buffer, the system writing into it.
            let mut buf = vec![0u16; len as usize + 1];
            if DragQueryFileW(drop, k, buf.as_mut_ptr(), len + 1) == len {
                out.push(PathBuf::from(String::from_utf16_lossy(
                    &buf[..len as usize],
                )));
            }
        }
        out
    }
}

/// The encoded images the clipboard may name, and their extension.
const IMAGES: [(&str, &str); 4] = [
    ("PNG", "png"),
    ("image/png", "png"),
    ("JFIF", "jpg"),
    ("GIF", "gif"),
];
const HTML: &str = "HTML Format";

pub(super) fn has_text() -> bool {
    // SAFETY: asks only whether a format is named; it needs no open clipboard. The system names
    // the Unicode form of any text it holds.
    unsafe { IsClipboardFormatAvailable(CF_UNICODETEXT) != 0 }
}

pub(super) fn joinable() -> bool {
    // SAFETY: asks only whether a format is named; it needs no open clipboard.
    let named = |format: u32| unsafe { IsClipboardFormatAvailable(format) } != 0;
    [CF_HDROP, CF_DIBV5, CF_DIB].into_iter().any(named)
        || IMAGES
            .iter()
            .map(|(name, _)| *name)
            .chain([HTML])
            .any(|name| named(registered(name)))
}

pub(super) fn read() -> Pasted {
    let Some(open) = Open::new() else {
        tracing::warn!("the clipboard is held by another program");
        return Pasted::Nothing;
    };
    // Each form read only if the ones before it leave the question open: a bitmap is large,
    // and a program may draw it only when asked (a spreadsheet's range).
    let files = files(&open);
    if !files.is_empty() {
        return Pasted::Join(vec![Clip::Files(files)]);
    }
    let text = text(&open);
    let html = bytes(&open, registered(HTML)).map(|b| {
        // Allocated: the page's text, owned past the clipboard's close.
        String::from_utf8_lossy(&b)
            .trim_end_matches('\0')
            .to_string()
    });
    if super::words(text.as_deref(), html.as_deref()) {
        return text.map_or(Pasted::Nothing, Pasted::Text);
    }
    let image = IMAGES
        .into_iter()
        .find_map(|(name, ext)| bytes(&open, registered(name)).map(|b| (ext, b)));
    let dib = match image {
        Some(_) => None,
        None => bytes(&open, CF_DIBV5).or_else(|| bytes(&open, CF_DIB)),
    };
    drop(open);
    pick(Forms {
        files: Vec::new(),
        image,
        dib,
        html,
        text,
    })
}
