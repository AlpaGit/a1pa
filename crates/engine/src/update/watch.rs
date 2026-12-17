//! Knowing, without looking again and again, that a newer version was put in place of the one
//! this process runs: by an install by hand (`tools/install.ps1`, the Windows installer) as by
//! the updater. The folder of the program is watched by the system (Windows: a change
//! notification, a thread asleep until something there changes); a quiet moment after a change,
//! the program at the path this process started from is compared with the file it runs (an
//! install renames the running one aside and puts the new one at its path), and the new version
//! counts once its trial mark is there (`versions`: written last, the version whole).
//!
//! Outside Windows no install puts a version in place yet: nothing is watched.

use std::fs::File;
use std::path::Path;
use std::time::Duration;

/// How long the folder stays quiet after a change before it is looked at: an install renames a
/// few files in a row.
pub(super) const QUIET: Duration = Duration::from_millis(750);

/// Whether the program at `path` is no longer the file `own` (opened when this process started):
/// another file was put there.
pub(super) fn replaced(own: &File, path: &Path) -> bool {
    let Ok(there) = File::open(path) else {
        // Nothing there (an install between two renames): nothing in place yet.
        return false;
    };
    match (identity(own), identity(&there)) {
        (Some(a), Some(b)) => a != b,
        _ => false,
    }
}

#[cfg(windows)]
fn identity(file: &File) -> Option<(u32, u32, u32)> {
    imp::identity(file)
}

#[cfg(unix)]
fn identity(file: &File) -> Option<(u64, u64, u32)> {
    use std::os::unix::fs::MetadataExt;
    let m = file.metadata().ok()?;
    Some((m.dev(), m.ino(), 0))
}

#[cfg(not(any(windows, unix)))]
fn identity(_file: &File) -> Option<(u32, u32, u32)> {
    None
}

/// Stops a watch, or lets it go (the same): its thread ends at once, and its handles go with the
/// last of them.
pub(super) struct Stop {
    #[cfg(windows)]
    watch: std::sync::Arc<imp::Watch>,
    /// Waited for by a test alone: dropped, the thread ends on its own.
    #[cfg(all(test, windows))]
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Stop {
    pub(super) fn stop(&self) {
        #[cfg(windows)]
        self.watch.stop();
    }

    /// Stops it and waits for its thread's end (a test's folder goes after).
    #[cfg(all(test, windows))]
    pub(super) fn end(mut self) {
        self.stop();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

impl Drop for Stop {
    fn drop(&mut self) {
        // Never waits: the thread wakes on the event and ends by itself.
        self.stop();
    }
}

/// Watches `dir` (and what it holds) on a thread of its own: after each change, once the folder
/// is `quiet` that long, asks `ready`; the first time it says yes, `then` runs and the watch ends.
#[cfg(windows)]
pub(super) fn follow(
    dir: &Path,
    quiet: Duration,
    ready: impl Fn() -> bool + Send + 'static,
    then: impl FnOnce() + Send + 'static,
) -> std::io::Result<Stop> {
    // Shared: the thread waits on it, the keeper stops it.
    let watch = std::sync::Arc::new(imp::Watch::new(dir)?);
    let on_thread = std::sync::Arc::clone(&watch);
    let quiet = u32::try_from(quiet.as_millis()).unwrap_or(u32::MAX);
    #[cfg_attr(not(test), allow(unused_variables))]
    let thread = std::thread::Builder::new()
        // Owned: the thread's name, once per process.
        .name("a1pa-update-watch".into())
        .spawn(move || {
            if on_thread.until(quiet, ready) {
                then();
            }
        })?;
    Ok(Stop {
        watch,
        #[cfg(test)]
        thread: Some(thread),
    })
}

#[cfg(not(windows))]
pub(super) fn follow(
    _dir: &Path,
    _quiet: Duration,
    _ready: impl Fn() -> bool + Send + 'static,
    _then: impl FnOnce() + Send + 'static,
) -> std::io::Result<Stop> {
    Ok(Stop {})
}

#[cfg(windows)]
mod imp {
    use std::ffi::c_void;
    use std::fs::File;
    use std::io;
    use std::os::windows::ffi::OsStrExt;
    use std::os::windows::io::AsRawHandle;
    use std::path::Path;

    #[repr(C)]
    #[derive(Default)]
    struct ByHandle {
        attributes: u32,
        created: [u32; 2],
        accessed: [u32; 2],
        written: [u32; 2],
        volume: u32,
        size_high: u32,
        size_low: u32,
        links: u32,
        index_high: u32,
        index_low: u32,
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn FindFirstChangeNotificationW(path: *const u16, subtree: i32, filter: u32)
        -> *mut c_void;
        fn FindNextChangeNotification(handle: *mut c_void) -> i32;
        fn FindCloseChangeNotification(handle: *mut c_void) -> i32;
        fn CreateEventW(
            attributes: *mut c_void,
            manual: i32,
            initial: i32,
            name: *const u16,
        ) -> *mut c_void;
        fn SetEvent(event: *mut c_void) -> i32;
        fn CloseHandle(handle: *mut c_void) -> i32;
        fn WaitForMultipleObjects(n: u32, handles: *const *mut c_void, all: i32, ms: u32) -> u32;
        fn GetFileInformationByHandle(file: *mut c_void, info: *mut ByHandle) -> i32;
    }

    const INVALID: *mut c_void = -1isize as *mut c_void;
    /// A file or a folder made, renamed or removed: what an install does.
    const NAMES: u32 = 0x1 | 0x2;
    const INFINITE: u32 = u32::MAX;
    const WAIT_OBJECT_0: u32 = 0;
    const WAIT_TIMEOUT: u32 = 0x102;

    /// The volume and the file's index: the same file, wherever it was renamed.
    pub(super) fn identity(file: &File) -> Option<(u32, u32, u32)> {
        let mut info = ByHandle::default();
        // SAFETY: the handle is the open file's, alive for the call; `info` is a structure of
        // the size and layout the call fills.
        let ok = unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) };
        (ok != 0).then_some((info.volume, info.index_high, info.index_low))
    }

    /// The system's watch of a folder, and the event that stops it.
    pub(super) struct Watch {
        change: *mut c_void,
        stop: *mut c_void,
    }

    // SAFETY: both are kernel handles, usable from any thread; they are closed once, on drop,
    // when no thread uses them any more (the last `Arc`).
    unsafe impl Send for Watch {}
    // SAFETY: as above; waiting on them and setting the event are safe from several threads.
    unsafe impl Sync for Watch {}

    impl Watch {
        pub(super) fn new(dir: &Path) -> io::Result<Watch> {
            // Owned: the path as the system reads it, nul-terminated, once per watch.
            let wide: Vec<u16> = dir.as_os_str().encode_wide().chain([0]).collect();
            // SAFETY: a nul-terminated path that lives for the call.
            let change = unsafe { FindFirstChangeNotificationW(wide.as_ptr(), 1, NAMES) };
            if change == INVALID {
                return Err(io::Error::last_os_error());
            }
            // SAFETY: no attributes, no name: a plain event, manual, not set.
            let stop = unsafe { CreateEventW(std::ptr::null_mut(), 1, 0, std::ptr::null()) };
            if stop.is_null() {
                let e = io::Error::last_os_error();
                // SAFETY: the watch just made, closed once.
                unsafe { FindCloseChangeNotification(change) };
                return Err(e);
            }
            Ok(Watch { change, stop })
        }

        pub(super) fn stop(&self) {
            // SAFETY: the event lives as long as `self`.
            unsafe { SetEvent(self.stop) };
        }

        /// Waits: a change, the stop, or `ms` gone by.
        fn wait(&self, ms: u32) -> Waited {
            let handles = [self.change, self.stop];
            // SAFETY: two handles alive as long as `self`, in an array of that length.
            let got = unsafe { WaitForMultipleObjects(2, handles.as_ptr(), 0, ms) };
            match got {
                WAIT_OBJECT_0 => Waited::Changed,
                WAIT_TIMEOUT => Waited::Quiet,
                _ => Waited::Stopped,
            }
        }

        fn rearm(&self) -> bool {
            // SAFETY: the watch lives as long as `self`.
            unsafe { FindNextChangeNotification(self.change) != 0 }
        }

        /// Asleep until a change; then, once the folder is quiet `quiet` milliseconds, `ready` is
        /// asked. True: it said yes; false: stopped (or the watch failed).
        pub(super) fn until(&self, quiet: u32, ready: impl Fn() -> bool) -> bool {
            loop {
                match self.wait(INFINITE) {
                    Waited::Changed => {}
                    _ => return false,
                }
                loop {
                    if !self.rearm() {
                        return false;
                    }
                    match self.wait(quiet) {
                        Waited::Changed => continue,
                        Waited::Quiet => break,
                        Waited::Stopped => return false,
                    }
                }
                if ready() {
                    return true;
                }
            }
        }
    }

    impl Drop for Watch {
        fn drop(&mut self) {
            // SAFETY: both handles were opened by `new` and are closed here once.
            unsafe {
                FindCloseChangeNotification(self.change);
                CloseHandle(self.stop);
            }
        }
    }

    enum Waited {
        Changed,
        Quiet,
        Stopped,
    }
}
