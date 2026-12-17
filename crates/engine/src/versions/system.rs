//! What the launcher and a run ask of the system (Windows only; elsewhere next to nothing).
//!
//! A run on trial that crashes ends at once, without the system's crash dialog (which would
//! hold it until someone closes the dialog), and a library it cannot load fails its load without
//! a dialog either: the system's error mode is inherited by the process started, so it is set
//! around the start, then the launcher's own is put back; the run clears both once its trial
//! passes, as a run started from the shell has them. The run may come to the front, as the
//! launcher itself could: Windows keeps the front for the process the user started, and lets it
//! hand it to that run alone.
//!
//! `own_exe`: the program this process runs, where it is now. An install, or a rollback, renames
//! a running program aside and puts another version at its path: what it starts of itself (the
//! dictation's worker) must be its own version, never the one now at that path.

use std::io;
use std::path::PathBuf;

#[cfg(windows)]
mod imp {
    use std::fs::File;
    use std::io;
    use std::os::windows::ffi::OsStringExt;
    use std::os::windows::io::AsRawHandle;
    use std::path::PathBuf;
    use std::sync::OnceLock;
    use std::sync::atomic::{AtomicU32, Ordering};

    #[link(name = "user32")]
    unsafe extern "system" {
        fn AllowSetForegroundWindow(process: u32) -> i32;
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn SetErrorMode(mode: u32) -> u32;
        fn GetErrorMode() -> u32;
        fn GetFinalPathNameByHandleW(
            file: *mut std::ffi::c_void,
            path: *mut u16,
            len: u32,
            flags: u32,
        ) -> u32;
    }

    const SEM_FAILCRITICALERRORS: u32 = 0x0001;
    const SEM_NOGPFAULTERRORBOX: u32 = 0x0002;
    const OFF: u32 = SEM_FAILCRITICALERRORS | SEM_NOGPFAULTERRORBOX;

    /// The launcher's own error mode while a run on trial is being started.
    static KEPT: AtomicU32 = AtomicU32::new(u32::MAX);
    /// The program this process runs, opened at its start: a handle follows the file through a
    /// rename (opened sharing deletion, it never keeps an install from renaming it).
    static EXE: OnceLock<File> = OnceLock::new();

    pub fn before_spawn(on_trial: bool) {
        if on_trial {
            // SAFETY: plain calls on the process's own error mode, no pointer. The first reads
            // the mode as it was (the call returns the previous one), the second sets it with
            // the two dialogs off.
            let was = unsafe {
                let was = SetErrorMode(OFF);
                SetErrorMode(was | OFF);
                was
            };
            KEPT.store(was, Ordering::Relaxed);
        }
    }

    pub fn after_spawn(child: Option<u32>) {
        let was = KEPT.swap(u32::MAX, Ordering::Relaxed);
        if was != u32::MAX {
            // SAFETY: a plain call putting back the mode read in `before_spawn`, no pointer.
            unsafe { SetErrorMode(was) };
        }
        if let Some(child) = child {
            // SAFETY: a plain call with a process's number, no pointer; a refusal changes
            // nothing else.
            unsafe { AllowSetForegroundWindow(child) };
        }
    }

    pub fn errors_shown_again() {
        // SAFETY: plain calls on the process's own error mode, no pointer.
        unsafe { SetErrorMode(GetErrorMode() & !OFF) };
    }

    pub fn remember_exe() {
        if let Ok(exe) = std::env::current_exe()
            && let Ok(file) = File::open(exe)
        {
            let _ = EXE.set(file);
        }
    }

    pub fn own_file() -> Option<&'static File> {
        EXE.get()
    }

    pub fn own_exe() -> io::Result<PathBuf> {
        let Some(file) = EXE.get() else {
            return std::env::current_exe();
        };
        // Owned: the path's characters, grown once when longer than a usual path.
        let mut path = vec![0u16; 300];
        loop {
            let len = u32::try_from(path.len()).unwrap_or(u32::MAX);
            // SAFETY: the handle is the open file's, alive as long as the process; the buffer
            // is `len` characters long, and the call writes at most that many.
            let n = unsafe {
                GetFinalPathNameByHandleW(file.as_raw_handle(), path.as_mut_ptr(), len, 0)
            };
            let n = n as usize;
            if n == 0 {
                return Err(io::Error::last_os_error());
            }
            if n < path.len() {
                path.truncate(n);
                break;
            }
            // Too short: `n` is the length it needs, its last nul included.
            path.resize(n, 0);
        }
        // `\\?\C:\...` and `\\?\UNC\server\...` as a program's path is usually written.
        // Owned: the two beginnings, a few characters, once per call (a worker's start).
        let unc: Vec<u16> = r"\\?\UNC\".encode_utf16().collect();
        let long: Vec<u16> = r"\\?\".encode_utf16().collect();
        let path = if path.starts_with(&unc) {
            // Owned: the path without its long form, once per call.
            let mut short: Vec<u16> = r"\\".encode_utf16().collect();
            short.extend_from_slice(&path[unc.len()..]);
            short
        } else if path.starts_with(&long) {
            path.split_off(long.len())
        } else {
            path
        };
        Ok(PathBuf::from(std::ffi::OsString::from_wide(&path)))
    }
}

#[cfg(not(windows))]
mod imp {
    use std::io;
    use std::path::PathBuf;

    pub fn before_spawn(_on_trial: bool) {}
    pub fn after_spawn(_child: Option<u32>) {}
    pub fn errors_shown_again() {}
    pub fn remember_exe() {}

    pub fn own_file() -> Option<&'static std::fs::File> {
        None
    }

    pub fn own_exe() -> io::Result<PathBuf> {
        // Linux keeps the binary as it runs here, even replaced on disk since.
        if cfg!(target_os = "linux") {
            Ok(PathBuf::from("/proc/self/exe"))
        } else {
            std::env::current_exe()
        }
    }
}

pub(super) use imp::{after_spawn, before_spawn, errors_shown_again, own_file, remember_exe};

/// The program this process runs, where it is now (a path that starts it, even after an install
/// renamed it aside and put another version at the path it started from).
pub fn own_exe() -> io::Result<PathBuf> {
    imp::own_exe()
}
