//! A command that goes on without a1pa (`alpaa_engine::longrun`): its keeper started apart from
//! the app (`start_apart`), out of the job or the groups that end what a1pa starts, and all the
//! command starts held together (`Hold`), so that a stop ends it whole.

use std::io;
use std::path::Path;

#[cfg(unix)]
mod unix;
#[cfg(windows)]
pub use super::guard::Hold;
#[cfg(unix)]
pub use unix::Hold;

/// How a command ended, what it had left running dealt with (`Hold::finish`).
pub struct Finished {
    /// None: by a signal.
    pub code: Option<i32>,
    /// The programs it had left running, ended, by name.
    pub left: Vec<String>,
    /// Others show a window and go on (`Hold::windows_closed`).
    pub windows: bool,
}

/// Has the background command held as `name` ended, with all it started but what shows a window:
/// by its job, or by its keeper, asked through `ask`. False: neither is there, and nothing is
/// ended. No process is ever named by a number kept from before: it may be another's by now.
pub fn end_held(name: &str, ask: &Path) -> bool {
    #[cfg(windows)]
    {
        let _ = ask;
        super::guard::Job::open(name)
            .inspect(super::guard::Job::end)
            .is_some()
    }
    #[cfg(unix)]
    {
        let _ = name;
        unix::end(ask)
    }
}

/// A process started apart, watched only until it says it is ready.
pub struct Apart(
    #[cfg(windows)] crate::bench::Started,
    #[cfg(unix)] std::process::Child,
);

impl Apart {
    pub fn ended(&mut self) -> bool {
        #[cfg(windows)]
        return self.0.ended();
        #[cfg(unix)]
        !matches!(self.0.try_wait(), Ok(None))
    }

    pub fn kill(&mut self) {
        #[cfg(windows)]
        self.0.kill();
        #[cfg(unix)]
        super::end_tree(self.0.id());
    }

    /// Waits for its end, now that it is known, so that the system lets go of it: elsewhere than
    /// on Windows, a child no one waits for stays listed as long as a1pa runs.
    pub fn reap(self) {
        #[cfg(unix)]
        {
            let mut child = self.0;
            let _ = child.wait();
        }
    }
}

/// Starts `program` with `args` in `dir` so that nothing of a1pa's end reaches it: no job, no
/// group, no handle and no console of a1pa's. `desktop`: the private one of the agents' programs
/// (`bench::desktop`), where what it starts opens its windows.
pub fn start_apart(
    program: &Path,
    args: &[&str],
    dir: &Path,
    desktop: Option<&str>,
) -> io::Result<Apart> {
    #[cfg(windows)]
    return crate::bench::start_apart(program, args, dir, desktop).map(Apart);
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        use std::process::Stdio;
        unsafe extern "C" {
            /// The C library's, which the standard library links on every Unix.
            fn setsid() -> i32;
        }
        let _ = desktop;
        let mut cmd = std::process::Command::new(program);
        cmd.args(args)
            .current_dir(dir)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        // SAFETY: `setsid` only, between fork and exec, which is async-signal-safe.
        unsafe {
            cmd.pre_exec(|| match setsid() {
                -1 => Err(io::Error::last_os_error()),
                _ => Ok(()),
            });
        }
        cmd.spawn().map(Apart)
    }
}
