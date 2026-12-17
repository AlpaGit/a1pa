//! A path with each folder's long name (Windows). A folder may come in its short form
//! (`C:\Users\RUNNER~1`, as %TEMP% names it for a long user name, or as an older program hands
//! it over), while git and a folder dialog give the long one, and a1pa compares folders part by
//! part (`copies::same_place`): one folder would be two. Taken once, where a folder enters (a
//! conversation's folders, the data folder). Elsewhere, the path as it is.

use std::path::{Path, PathBuf};

/// `path` with the long name of each part that exists; a part that does not exist yet is kept
/// as given, after the long form of what exists before it.
pub fn long(path: &Path) -> PathBuf {
    #[cfg(windows)]
    return windows::long(path);
    #[cfg(not(windows))]
    // Owned: the caller keeps it.
    path.to_path_buf()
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

    pub(super) fn long(path: &Path) -> PathBuf {
        if let Some(whole) = existing(path) {
            return whole;
        }
        match (path.parent(), path.file_name()) {
            (Some(parent), Some(name)) if !parent.as_os_str().is_empty() => long(parent).join(name),
            // Owned: the caller keeps it.
            _ => path.to_path_buf(),
        }
    }

    /// The long form of a path that exists; None for one that does not (or a call that fails).
    fn existing(path: &Path) -> Option<PathBuf> {
        // Allocated: the wide path with its terminator, once per folder that enters.
        let wide: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
        // Allocated: the answer, grown once if the path is longer than MAX_PATH.
        let mut out: Vec<u16> = vec![0; 260];
        loop {
            let room = u32::try_from(out.len()).ok()?;
            // SAFETY: `wide` ends with a NUL; `out` holds `room` characters, which the call
            // writes at most.
            let n = unsafe { GetLongPathNameW(wide.as_ptr(), out.as_mut_ptr(), room) };
            let n = usize::try_from(n).ok()?;
            match n {
                0 => return None,
                // Written whole: `n` characters, the NUL left out.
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

#[cfg(all(test, windows))]
mod tests {
    use std::ffi::OsString;
    use std::os::windows::ffi::{OsStrExt, OsStringExt};
    use std::path::{Path, PathBuf};

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetShortPathNameW(long: *const u16, short: *mut u16, len: u32) -> u32;
    }

    /// The short form of a folder that exists, if its volume keeps short names.
    fn short(path: &Path) -> Option<PathBuf> {
        let wide: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
        let mut out = vec![0u16; 1024];
        // SAFETY: `wide` ends with a NUL; `out` holds 1024 characters, which the call writes at
        // most.
        let n = unsafe { GetShortPathNameW(wide.as_ptr(), out.as_mut_ptr(), 1024) } as usize;
        if n == 0 || n >= out.len() {
            return None;
        }
        out.truncate(n);
        let short = PathBuf::from(OsString::from_wide(&out));
        (short != path).then_some(short)
    }

    /// A folder named in its short form (a temporary folder for a long user name) is kept in its
    /// long one, and so is a part not made yet under it. A volume that keeps no short names (one
    /// set so by its owner) has no such name to read: nothing to check there.
    #[test]
    fn a_short_name_is_kept_long() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("a folder with a long name");
        std::fs::create_dir(&folder).unwrap();
        let Some(given) = short(&folder) else {
            return;
        };
        assert_eq!(super::long(&given), folder);
        assert_eq!(
            super::long(&given.join("not made yet")),
            folder.join("not made yet")
        );
    }
}
