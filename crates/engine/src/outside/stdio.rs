//! The protocol's own pipes: this process's standard input and output, taken for the protocol
//! alone before anything else runs. What the engine starts here afterwards (a CLI for a turn, a
//! console to sign in, an installer) inherits the process's standard handles, which then read
//! nothing and write to the error stream: it never takes a request, nor writes in the middle of
//! an answer.

use std::fs::File;
use std::io;

/// The protocol's input and output, each a handle of its own; the process's standard input then
/// reads nothing and its standard output writes to the error stream.
pub(super) fn take() -> io::Result<(File, File)> {
    let (input, output) = own::both()?;
    own::redirect()?;
    Ok((input, output))
}

#[cfg(windows)]
mod own {
    use std::ffi::c_void;
    use std::fs::File;
    use std::io;
    use std::os::windows::io::{AsHandle, AsRawHandle, IntoRawHandle};

    unsafe extern "system" {
        fn SetStdHandle(which: u32, handle: *mut c_void) -> i32;
        fn SetHandleInformation(handle: *mut c_void, mask: u32, flags: u32) -> i32;
    }

    const HANDLE_FLAG_INHERIT: u32 = 1;

    const STD_INPUT_HANDLE: u32 = -10i32 as u32;
    const STD_OUTPUT_HANDLE: u32 = -11i32 as u32;

    pub(super) fn both() -> io::Result<(File, File)> {
        // Duplicated (not inheritable): the protocol keeps its pipes whatever the standard
        // handles become.
        let input = io::stdin().as_handle().try_clone_to_owned()?;
        let output = io::stdout().as_handle().try_clone_to_owned()?;
        // The CLI's own handles, inheritable as it passed them, stay open with the process: no
        // longer inherited, a child started later never holds the protocol's pipes.
        for raw in [io::stdin().as_raw_handle(), io::stdout().as_raw_handle()] {
            // SAFETY: a flag change on a handle this process holds open for its whole life (the
            // standard handles are never closed); nothing else reads the flag.
            unsafe { SetHandleInformation(raw, HANDLE_FLAG_INHERIT, 0) };
        }
        Ok((File::from(input), File::from(output)))
    }

    pub(super) fn redirect() -> io::Result<()> {
        let null = File::options().read(true).write(true).open("NUL")?;
        // The process's standard input from now on, for its whole life: never closed.
        let null = null.into_raw_handle();
        let err = io::stderr().as_raw_handle();
        let out = if err.is_null() { null } else { err };
        // SAFETY: SetStdHandle only records the handle for the process; both are open handles
        // this process owns for its whole life (the null device just opened and leaked, the
        // standard error stream it was given), and nothing here reads them concurrently: no
        // other thread has started yet.
        let set = unsafe {
            SetStdHandle(STD_INPUT_HANDLE, null) != 0 && SetStdHandle(STD_OUTPUT_HANDLE, out) != 0
        };
        match set {
            true => Ok(()),
            false => Err(io::Error::last_os_error()),
        }
    }
}

#[cfg(unix)]
mod own {
    use std::ffi::c_int;
    use std::fs::File;
    use std::io;
    use std::os::fd::{AsFd, AsRawFd};

    unsafe extern "C" {
        fn dup2(old: c_int, new: c_int) -> c_int;
    }

    pub(super) fn both() -> io::Result<(File, File)> {
        // Duplicated (closed on exec): the protocol keeps its pipes whatever descriptors 0 and 1
        // become.
        let input = io::stdin().as_fd().try_clone_to_owned()?;
        let output = io::stdout().as_fd().try_clone_to_owned()?;
        Ok((File::from(input), File::from(output)))
    }

    pub(super) fn redirect() -> io::Result<()> {
        let null = File::options().read(true).write(true).open("/dev/null")?;
        // SAFETY: dup2 replaces descriptors 0 and 1 with copies of open descriptors this process
        // owns (the null device, open until the end of this function, and the standard error
        // stream, or the null device when that one is closed); no other thread has started yet, and the protocol reads and writes its own
        // duplicates, never 0 or 1.
        let set = unsafe {
            dup2(null.as_raw_fd(), 0) >= 0 && (dup2(2, 1) >= 0 || dup2(null.as_raw_fd(), 1) >= 0)
        };
        match set {
            true => Ok(()),
            false => Err(io::Error::last_os_error()),
        }
    }
}

#[cfg(not(any(windows, unix)))]
mod own {
    use std::fs::File;
    use std::io;

    pub(super) fn both() -> io::Result<(File, File)> {
        Err(io::Error::other(
            "no standard pipes to take on this platform",
        ))
    }

    pub(super) fn redirect() -> io::Result<()> {
        Ok(())
    }
}
