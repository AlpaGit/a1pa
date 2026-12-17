//! The system's temporary folder in its long form (Windows): %TEMP% may name it short
//! (`C:\Users\RUNNER~1\...`, a build machine's), while a1pa keeps every folder long
//! (`alpaa_engine::long_path`), and a test comparing what it gave with what a1pa says back would
//! depend on the machine. The same call as a1pa's, written again: this crate takes none of
//! a1pa's. Elsewhere, the folder as the system names it.

use std::path::PathBuf;
use std::sync::OnceLock;

/// Read once per process.
pub(crate) fn temp() -> &'static PathBuf {
    static TEMP: OnceLock<PathBuf> = OnceLock::new();
    TEMP.get_or_init(|| {
        let temp = std::env::temp_dir();
        #[cfg(windows)]
        if let Some(long) = windows::long(&temp) {
            return long;
        }
        temp
    })
}

#[cfg(windows)]
mod windows {
    use std::ffi::OsString;
    use std::os::windows::ffi::{OsStrExt, OsStringExt};
    use std::path::{Path, PathBuf};

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetLongPathNameW(short: *const u16, long: *mut u16, len: u32) -> u32;
    }

    /// The long form of a folder that exists; None if the call fails.
    pub(super) fn long(path: &Path) -> Option<PathBuf> {
        // Allocated: the wide path and the answer, once per process.
        let wide: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
        let mut out: Vec<u16> = vec![0; 260];
        loop {
            let room = u32::try_from(out.len()).ok()?;
            // SAFETY: `wide` ends with a NUL; `out` holds `room` characters, which the call
            // writes at most.
            let n = unsafe { GetLongPathNameW(wide.as_ptr(), out.as_mut_ptr(), room) };
            let n = usize::try_from(n).ok()?;
            match n {
                0 => return None,
                n if n < out.len() => {
                    out.truncate(n);
                    return Some(PathBuf::from(OsString::from_wide(&out)));
                }
                // Too short: `n` is the room it needs, the NUL counted.
                n => out.resize(n, 0),
            }
        }
    }
}
