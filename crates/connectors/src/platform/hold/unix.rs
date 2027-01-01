//! A background command's processes in its keeper, elsewhere than on Windows: the group its first
//! one leads. That group's number is ours as long as its leader, ended or not, is not reaped: the
//! keeper alone ends the group, always before it reaps, and is asked to through a named pipe.

use std::ffi::{CString, c_char, c_void};
use std::fs::File;
use std::io::{self, Read, Write};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::OpenOptionsExt;
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Child, Command};
use std::sync::{Arc, Mutex, PoisonError};

use super::Finished;
use crate::platform::unix_tree;

/// `mode_t`, `WNOWAIT` and `O_NONBLOCK`: each system's own.
#[cfg(target_os = "linux")]
type Mode = u32;
#[cfg(not(target_os = "linux"))]
type Mode = u16;
const NOT_REAPED: i32 = if cfg!(target_os = "linux") {
    0x0100_0000
} else {
    0x20
};
const NO_WAIT: i32 = if cfg!(target_os = "linux") {
    0x800
} else {
    0x4
};
/// `P_PID` and `WEXITED`, the same on both.
const ONE: i32 = 1;
const EXITED: i32 = 4;

unsafe extern "C" {
    fn waitid(kind: i32, id: u32, info: *mut c_void, options: i32) -> i32;
    fn mkfifo(path: *const c_char, mode: Mode) -> i32;
}

pub struct Hold {
    child: Child,
    /// The group is still ours to end. Shared with the thread that is asked to.
    ours: Arc<Mutex<bool>>,
}

impl Hold {
    /// Starts `cmd`, which leads a group of its own; the pipe `ask` ends it (`end_held`).
    pub fn start(cmd: &mut Command, _name: &str, ask: &Path) -> io::Result<Hold> {
        let path = CString::new(ask.as_os_str().as_bytes())?;
        // SAFETY: a NUL-terminated path that outlives the call.
        if unsafe { mkfifo(path.as_ptr(), 0o600) } != 0 {
            return Err(io::Error::last_os_error());
        }
        // Open for both: it never reads as ended when no one asks.
        let mut asked = File::options().read(true).write(true).open(ask)?;
        let child = cmd.process_group(0).spawn()?;
        let ours = Arc::new(Mutex::new(true));
        // Shared with the thread, which lives as long as the keeper.
        let (still, group) = (Arc::clone(&ours), child.id());
        std::thread::spawn(move || {
            while asked.read_exact(&mut [0u8]).is_ok() {
                let ours = still.lock().unwrap_or_else(PoisonError::into_inner);
                if *ours {
                    unix_tree::end_now(group);
                }
            }
        });
        Ok(Hold { child, ours })
    }

    /// Waits for the command's end, without reaping it.
    pub fn wait(&mut self) -> io::Result<()> {
        // `siginfo_t`: 128 bytes at most, aligned as its widest field.
        let mut info = [0u64; 16];
        loop {
            // SAFETY: `info` is writable and at least as large as the system's structure; the id
            // is our own child's.
            let waited = unsafe {
                waitid(
                    ONE,
                    self.child.id(),
                    info.as_mut_ptr().cast(),
                    EXITED | NOT_REAPED,
                )
            };
            if waited == 0 {
                return Ok(());
            }
            let e = io::Error::last_os_error();
            if e.kind() != io::ErrorKind::Interrupted {
                return Err(e);
            }
        }
    }

    /// Ends what the command left running in its group, then reaps it. The programs' names are
    /// not read here, and none is spared for a window.
    pub fn finish(&mut self) -> Finished {
        let mut ours = self.ours.lock().unwrap_or_else(PoisonError::into_inner);
        unix_tree::end_group(self.child.id());
        *ours = false;
        let code = self.child.wait().ok().and_then(|s| s.code());
        Finished {
            code,
            left: Vec::new(),
            windows: false,
        }
    }

    pub fn windows_closed(&self) {}
}

/// Asks the keeper that reads `ask` to end its command: whether one does.
pub(super) fn end(ask: &Path) -> bool {
    File::options()
        .write(true)
        .custom_flags(NO_WAIT)
        .open(ask)
        .and_then(|mut to| to.write_all(b"x"))
        .is_ok()
}
