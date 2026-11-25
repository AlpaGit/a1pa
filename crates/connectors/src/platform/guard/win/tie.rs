//! A program started through one of a1pa's own launchers (the application bench's) dies with
//! that launcher, as a program a1pa starts itself dies with it: ending the launcher alone (a held
//! CLI let go once its work is done, a dropped child) must never leave the program running with
//! nobody to read it, its memory taken until the app ends.

use std::ffi::c_void;
use std::io;
use std::os::windows::io::RawHandle;

use super::{
    AssignProcessToJobObject, BasicLimits, CloseHandle, CreateJobObjectW, EXTENDED_LIMITS,
    ExtendedLimits, KILL_ON_CLOSE, SILENT_BREAKAWAY_OK, SetInformationJobObject,
};

/// Ties `process` to the calling process: a job of its own that kills it once its last handle
/// closes, that handle left to the system, which closes it when the caller ends, however it ends
/// (its exit, a kill, a crash). What `process` starts leaves that job in silence for the job
/// above it (the call's, which lets nothing out): only `process` itself dies with the caller, and
/// a command or a server it started outlives it as before.
pub(crate) fn tie(process: RawHandle) -> io::Result<()> {
    // SAFETY: no security attributes and no name: both may be null.
    let job = unsafe { CreateJobObjectW(std::ptr::null(), std::ptr::null()) };
    if job.is_null() {
        return Err(io::Error::last_os_error());
    }
    let limits = ExtendedLimits {
        basic: BasicLimits {
            limit_flags: KILL_ON_CLOSE | SILENT_BREAKAWAY_OK,
            ..Default::default()
        },
        ..Default::default()
    };
    // SAFETY: `job` is the live job just created and `process` a live handle the caller lends
    // for the call; `limits` has the layout of JOBOBJECT_EXTENDED_LIMIT_INFORMATION (repr(C),
    // same fields in the same order), outlives the call, and its size is given.
    let tied = unsafe {
        SetInformationJobObject(
            job,
            EXTENDED_LIMITS,
            &limits as *const ExtendedLimits as *const c_void,
            size_of::<ExtendedLimits>() as u32,
        ) != 0
            && AssignProcessToJobObject(job, process) != 0
    };
    if !tied {
        let e = io::Error::last_os_error();
        // SAFETY: `job` is live, holds no process, and is closed only here on this path.
        unsafe { CloseHandle(job) };
        return Err(e);
    }
    // Never closed here: the system closes it at the caller's end, and that is what ends
    // `process`.
    Ok(())
}
