//! One private desktop per application, with windows attributed by each conversation's jobs.
//! Handles are not inherited; children connect through their launcher's STARTUPINFO.

use std::ffi::{OsStr, c_void};
use std::io;
use std::os::windows::ffi::OsStrExt;
use std::path::Path;
use std::sync::{Mutex, OnceLock};

use super::{Command, Frame, Window};

mod capture;
mod input;
mod inventory;
mod launch;
pub(super) use capture::capture;
pub(super) use input::act;
pub(super) use inventory::{has_windows, windowed};
pub(crate) use launch::Started;
#[cfg(test)]
pub(crate) use launch::tied;
pub(super) use launch::{launch, start_apart};

type Handle = *mut c_void;

fn failed(api: &str) -> io::Error {
    let error = io::Error::last_os_error();
    // Owned diagnostic crosses the runtime boundary; an API name makes an OS error actionable.
    io::Error::new(error.kind(), format!("{api}: {error}"))
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn SetLastError(error: u32);
}

#[repr(C)]
#[derive(Default, Clone, Copy)]
struct Rect {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
}

#[link(name = "user32")]
unsafe extern "system" {
    fn CreateDesktopW(
        name: *const u16,
        device: *const u16,
        mode: *const c_void,
        flags: u32,
        access: u32,
        attributes: *const c_void,
    ) -> Handle;
    fn EnumDesktopWindows(
        desktop: Handle,
        each: unsafe extern "system" fn(Handle, isize) -> i32,
        data: isize,
    ) -> i32;
    fn IsWindowVisible(window: Handle) -> i32;
    fn IsWindowEnabled(window: Handle) -> i32;
    fn GetWindowRect(window: Handle, rect: *mut Rect) -> i32;
    fn GetWindowTextW(window: Handle, text: *mut u16, len: i32) -> i32;
    fn GetClassNameW(window: Handle, text: *mut u16, len: i32) -> i32;
    fn GetWindowThreadProcessId(window: Handle, pid: *mut u32) -> u32;
    fn SetThreadDesktop(desktop: Handle) -> i32;
    fn SetThreadDpiAwarenessContext(context: Handle) -> Handle;
    fn GetWindowDpiAwarenessContext(window: Handle) -> Handle;
}

/// A worker's scoped coordinate space: list starts in physical space, then matches each target.
struct Dpi(Handle);

impl Dpi {
    fn physical() -> Self {
        // SAFETY: DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2 is a documented pseudo-handle.
        Self(unsafe { SetThreadDpiAwarenessContext(-4isize as Handle) })
    }

    fn for_window(window: Handle) -> Self {
        // SAFETY: a window's context is a borrowed pseudo-handle. Matching its coordinate
        // space keeps PrintWindow and input consistent, including DPI-unaware Win32 apps.
        Self(unsafe { SetThreadDpiAwarenessContext(GetWindowDpiAwarenessContext(window)) })
    }
}

impl Drop for Dpi {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: restore the DPI context returned for this same thread.
            unsafe { SetThreadDpiAwarenessContext(self.0) };
        }
    }
}

struct Desktop {
    handle: usize,
    name: String,
}

// A fixed process-lifetime OS resource, closed by Windows at process exit. It never grows with
// conversations and remains available to a GUI that outlives its CLI's turn.
static DESKTOP: OnceLock<Mutex<Option<Desktop>>> = OnceLock::new();

fn desktop() -> &'static Mutex<Option<Desktop>> {
    DESKTOP.get_or_init(|| Mutex::new(None))
}

fn wide(text: &OsStr) -> Vec<u16> {
    // Owned NUL-terminated buffer: Win32 borrows it only during its call.
    text.encode_wide().chain(Some(0)).collect()
}

/// The desktop's name, made at the first program that needs it.
pub(super) fn named() -> io::Result<String> {
    let mut held = desktop().lock().unwrap_or_else(|e| e.into_inner());
    if held.is_none() {
        // Allocated once, at the first actual agent launch, with no OS resource per owner.
        *held = Some(made(format!("{NAME}{}", std::process::id()))?);
    }
    held.as_ref()
        // Owned: said past the lock, once per program started.
        .map(|d| d.name.clone())
        .ok_or_else(|| io::Error::other("The bench desktop was not retained."))
}

/// `name`, an earlier run's, is this process's desktop, which has none yet.
pub(super) fn adopt(name: &str) {
    let mut held = desktop().lock().unwrap_or_else(|e| e.into_inner());
    if held.is_none() && name.starts_with(NAME) {
        // Owned: kept as long as this process.
        *held = made(name.to_owned())
            .inspect_err(|e| tracing::warn!("{name} is not reached: {e}"))
            .ok();
    }
}

/// What every desktop of a1pa's is named, then the process that made it.
const NAME: &str = "a1pa-bench-";

/// The desktop of that name: the one a program still runs on, else a new one.
fn made(name: String) -> io::Result<Desktop> {
    let wide = wide(OsStr::new(&name));
    // SAFETY: a NUL-terminated name, no device/mode/security, desktop rights only. It is
    // never switched to the input desktop, nor marked inheritable.
    let handle = unsafe {
        CreateDesktopW(
            wide.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            0,
            0x1ff,
            std::ptr::null(),
        )
    };
    if handle.is_null() {
        return Err(io::Error::last_os_error());
    }
    Ok(Desktop {
        handle: handle as usize,
        name,
    })
}

pub(super) fn command(program: &Path, _owner: &str) -> io::Result<tokio::process::Command> {
    let desktop = named()?;
    // The helper is the running program, which implements the ARG entry point before its UI.
    // Current exe still names its loaded image after an installation moved it aside.
    let executable = super::LAUNCHER
        .get()
        .ok_or_else(|| io::Error::other("The application bench launcher is not registered."))?;
    let mut cmd = crate::platform::command(&executable()?);
    cmd.arg(super::ARG).arg(&desktop).arg(program);
    Ok(cmd)
}

pub(super) fn list(owner: &str) -> io::Result<Vec<Window>> {
    let _dpi = Dpi::physical();
    let held = desktop().lock().unwrap_or_else(|e| e.into_inner());
    let Some(desktop) = held.as_ref() else {
        return Ok(Vec::new());
    };
    let pids = crate::platform::bench_processes(owner)?;
    struct Enumeration<'a> {
        pids: &'a crate::platform::BenchProcesses,
        windows: Vec<Window>,
    }
    // Allocated per snapshot: the interface owns its small list without keeping an OS lock.
    let mut result = Enumeration {
        pids: &pids,
        windows: Vec::new(),
    };
    unsafe extern "system" fn each(window: Handle, data: isize) -> i32 {
        // SAFETY: EnumDesktopWindows borrows the live vector passed below for this callback.
        let result = unsafe { &mut *(data as *mut Enumeration<'_>) };
        let mut pid = 0;
        // SAFETY: the enumerated HWND is checked by Windows, and pid is writable. Filter
        // ownership before reading any other conversation's title or window state.
        unsafe { GetWindowThreadProcessId(window, &mut pid) };
        if !result.pids.contains(pid) {
            return 1;
        }
        // SAFETY: enumeration supplies a window handle; a window gone meanwhile fails cleanly.
        if unsafe { IsWindowVisible(window) } == 0 {
            return 1;
        }
        let _dpi = Dpi::for_window(window);
        let mut rect = Rect::default();
        // SAFETY: rect is a writable RECT.
        if unsafe { GetWindowRect(window, &mut rect) } == 0
            || rect.right <= rect.left
            || rect.bottom <= rect.top
        {
            return 1;
        }
        let mut title = [0u16; 1024];
        let mut class = [0u16; 64];
        // SAFETY: both stack buffers have the sizes passed to Win32.
        let (n, c, enabled) = unsafe {
            (
                GetWindowTextW(window, title.as_mut_ptr(), title.len() as i32),
                GetClassNameW(window, class.as_mut_ptr(), class.len() as i32),
                IsWindowEnabled(window),
            )
        };
        if class[..c.max(0) as usize]
            .iter()
            .copied()
            .eq("ConsoleWindowClass".encode_utf16())
        {
            return 1;
        }
        // Owned display title: the stack buffer is reused by the next callback.
        let title = String::from_utf16_lossy(&title[..n.max(0) as usize]);
        let dialog = class[..c.max(0) as usize]
            .iter()
            .copied()
            .eq("#32770".encode_utf16());
        result.windows.push(Window {
            id: window as u64,
            title,
            width: (rect.right - rect.left) as u32,
            height: (rect.bottom - rect.top) as u32,
            waiting: enabled == 0 || dialog,
        });
        1
    }
    // SAFETY: the desktop remains owned under this lock; result lives through enumeration.
    // An empty desktop may return zero without setting an error, so clear the thread's stale
    // error first and distinguish that empty result from an actual failure.
    unsafe { SetLastError(0) };
    if unsafe {
        EnumDesktopWindows(
            desktop.handle as Handle,
            each,
            &mut result as *mut _ as isize,
        )
    } == 0
    {
        let error = io::Error::last_os_error();
        if error.raw_os_error() != Some(0) {
            return Err(failed("EnumDesktopWindows"));
        }
    }
    Ok(result.windows)
}

/// Only a fresh worker without windows or hooks may call this. The retained desktop handle is
/// ours, unlike GetThreadDesktop for another process, which may lack query rights on Windows.
fn enter(_owner: &str) -> io::Result<()> {
    let held = desktop().lock().unwrap_or_else(|e| e.into_inner());
    let desktop = held
        .as_ref()
        .ok_or_else(|| io::Error::other("The bench desktop is gone."))?;
    // SAFETY: our owned desktop remains alive through process exit. This changes only this
    // fresh worker's desktop, never the interactive desktop or another thread's input.
    if unsafe { SetThreadDesktop(desktop.handle as Handle) } == 0 {
        return Err(failed("SetThreadDesktop"));
    }
    Ok(())
}

/// Re-enumerate for every action, bracketed by the window's thread/process identity. A handle
/// recycled into another desktop cannot pass with its old identity. No foreign desktop query
/// rights are required, and a window-owning thread cannot change desktops while it has windows.
fn checked(owner: &str, id: u64) -> io::Result<Handle> {
    let window = id as Handle;
    let mut before_pid = 0;
    // SAFETY: Windows validates HWNDs; a disappeared window returns zero.
    let before = unsafe { GetWindowThreadProcessId(window, &mut before_pid) };
    if before == 0 {
        return Err(failed("GetWindowThreadProcessId"));
    }
    if !list(owner)?.iter().any(|w| w.id == id) {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            "This window is no longer on this conversation's bench.",
        ));
    }
    let mut after_pid = 0;
    // SAFETY: repeat the identity read after enumeration to reject a recycled handle.
    let after = unsafe { GetWindowThreadProcessId(window, &mut after_pid) };
    if after != before || after_pid != before_pid {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            "This bench window was replaced.",
        ));
    }
    Ok(window)
}
