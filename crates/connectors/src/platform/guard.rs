//! What a CLI starts dies with the app: if the app is killed, crashes or is ended from the task
//! manager, nothing it started keeps running (a CLI, the shell commands and servers it launched).
//! A call that ends leaves what its CLI started running (a dev server the user asked for): only
//! the app's end takes it.
//!
//! On Windows every CLI goes into one job object of the app's, which kills every process still
//! in it once its only handle closes: when the system closes the app's handles, however the app
//! ends. Elsewhere, one watchdog shell, in a group of its own, is told each CLI's process group
//! and reads a pipe only the app writes to: the pipe closes when the app ends, and the watchdog
//! then kills every group it was told.

use std::sync::{Mutex, OnceLock};

use tokio::process::Child;

/// Puts `child`'s tree under the app's guard: call it right after the spawn, before the CLI
/// starts anything (a child it starts in between is not caught). A guard that cannot be set up
/// (a system refusing jobs, no shell) only logs: the CLI still runs, killed with its call as
/// before.
pub(crate) fn guard(child: &Child) {
    #[cfg(windows)]
    let process = child.raw_handle();
    #[cfg(unix)]
    let process = child.id();
    add(process);
}

/// The same for a process the app starts with the standard library (dictation's worker, which
/// leads a process group of its own on Unix): it dies with the app, however the app ends.
pub fn guard_process(child: &std::process::Child) {
    #[cfg(windows)]
    let process = Some(std::os::windows::io::AsRawHandle::as_raw_handle(child));
    #[cfg(unix)]
    let process = Some(child.id());
    add(process);
}

/// A process guarded with `guard_process` that has ended: elsewhere than on Windows, the
/// watchdog forgets its group, so that a group number used again later is never killed. On
/// Windows the job lets go of an ended process by itself.
pub fn release_process(child: &std::process::Child) {
    #[cfg(unix)]
    if let Some(guard) = GUARD.get().and_then(Option::as_ref) {
        let mut guard = guard.lock().unwrap_or_else(|p| p.into_inner());
        if let Err(e) = guard.forget(child.id()) {
            tracing::debug!("a process could not be released from the guard: {e}");
        }
    }
    #[cfg(windows)]
    let _ = child;
}

/// The app's guard: set up at the first process guarded.
static GUARD: OnceLock<Option<Mutex<imp::Guard>>> = OnceLock::new();

/// A process to guard: its handle on Windows, the group it leads elsewhere. None: it has
/// already exited.
#[cfg(windows)]
type Process = Option<std::os::windows::io::RawHandle>;
#[cfg(unix)]
type Process = Option<u32>;

fn add(process: Process) {
    let Some(guard) = GUARD.get_or_init(|| {
        imp::Guard::new()
            .inspect_err(|e| tracing::debug!("the CLIs' guard could not be set up: {e}"))
            .ok()
            .map(Mutex::new)
    }) else {
        return;
    };
    let mut guard = guard.lock().unwrap_or_else(|p| p.into_inner());
    if let Err(e) = guard.add(process) {
        tracing::debug!("a process tree could not be guarded: {e}");
    }
}

#[cfg(windows)]
mod imp {
    use std::ffi::c_void;
    use std::io;

    type Handle = *mut c_void;

    /// `JobObjectExtendedLimitInformation`.
    const EXTENDED_LIMITS: i32 = 9;
    /// `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`: the job's last handle closed, its processes die.
    const KILL_ON_CLOSE: u32 = 0x2000;
    /// `JOB_OBJECT_LIMIT_BREAKAWAY_OK`: a process a CLI starts with `CREATE_BREAKAWAY_FROM_JOB`
    /// (a sandbox of its own) may still start; without it, that start would fail.
    const BREAKAWAY_OK: u32 = 0x0800;

    #[repr(C)]
    #[derive(Default)]
    struct BasicLimits {
        per_process_user_time: i64,
        per_job_user_time: i64,
        limit_flags: u32,
        minimum_working_set: usize,
        maximum_working_set: usize,
        active_process_limit: u32,
        affinity: usize,
        priority_class: u32,
        scheduling_class: u32,
    }

    #[repr(C)]
    #[derive(Default)]
    struct IoCounters {
        counts: [u64; 6],
    }

    #[repr(C)]
    #[derive(Default)]
    struct ExtendedLimits {
        basic: BasicLimits,
        io: IoCounters,
        process_memory: usize,
        job_memory: usize,
        peak_process_memory: usize,
        peak_job_memory: usize,
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn CreateJobObjectW(attributes: *const c_void, name: *const u16) -> Handle;
        fn SetInformationJobObject(job: Handle, class: i32, info: *const c_void, len: u32) -> i32;
        fn AssignProcessToJobObject(job: Handle, process: Handle) -> i32;
    }

    /// The app's job; its handle is never closed by the app: the system closes it when the app
    /// ends, and that is what kills the CLIs.
    pub(super) struct Guard(Handle);

    // SAFETY: a job handle is a kernel object handle, usable from any thread; it is only passed
    // to `AssignProcessToJobObject`, under the guard's lock.
    unsafe impl Send for Guard {}

    impl Guard {
        pub(super) fn new() -> io::Result<Guard> {
            // SAFETY: no security attributes and no name: both may be null.
            let handle = unsafe { CreateJobObjectW(std::ptr::null(), std::ptr::null()) };
            if handle.is_null() {
                return Err(io::Error::last_os_error());
            }
            let limits = ExtendedLimits {
                basic: BasicLimits {
                    limit_flags: KILL_ON_CLOSE | BREAKAWAY_OK,
                    ..Default::default()
                },
                ..Default::default()
            };
            // SAFETY: `handle` is the live job just created; `limits` has the layout of
            // JOBOBJECT_EXTENDED_LIMIT_INFORMATION (repr(C), same fields in the same order),
            // outlives the call, and its size is given.
            let set = unsafe {
                SetInformationJobObject(
                    handle,
                    EXTENDED_LIMITS,
                    &limits as *const ExtendedLimits as *const c_void,
                    size_of::<ExtendedLimits>() as u32,
                )
            };
            if set == 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(Guard(handle))
        }

        pub(super) fn add(&mut self, process: super::Process) -> io::Result<()> {
            let process =
                process.ok_or_else(|| io::Error::other("the process has already exited"))?;
            // SAFETY: both handles are live: the job is never closed by the app, and `process`
            // is the child's handle, kept open by its owner, borrowed for this call.
            if unsafe { AssignProcessToJobObject(self.0, process as Handle) } == 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(())
        }
    }
}

#[cfg(unix)]
mod imp {
    use std::io::{self, Write};
    use std::process::{Child, ChildStdin, Command, Stdio};

    /// The watchdog and the pipe it reads: each line a process group to kill when it closes, or
    /// one to forget (`-` before it).
    pub(super) struct Guard {
        pipe: ChildStdin,
        /// Never waited for nor killed: it outlives the app to do its work.
        _shell: Child,
    }

    impl Guard {
        pub(super) fn new() -> io::Result<Guard> {
            use std::os::unix::process::CommandExt;
            // In a group of its own, so a signal to the app's group (Ctrl+C in a terminal) does
            // not end it first.
            let mut shell = Command::new("/bin/sh")
                .args([
                    "-c",
                    "gs=' '; while read -r g; do case \"$g\" in \
                     -*) gs=$(printf '%s' \"$gs\" | sed \"s/ ${g#-} / /\") ;; \
                     *) gs=\"$gs$g \" ;; esac; done; \
                     for g in $gs; do kill -s KILL -- \"-$g\" 2>/dev/null; done",
                ])
                .stdin(Stdio::piped())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .process_group(0)
                .spawn()?;
            let pipe = shell
                .stdin
                .take()
                .ok_or_else(|| io::Error::other("the watchdog started without its pipe"))?;
            Ok(Guard {
                pipe,
                _shell: shell,
            })
        }

        pub(super) fn add(&mut self, process: super::Process) -> io::Result<()> {
            let group =
                process.ok_or_else(|| io::Error::other("the process has already exited"))?;
            // One short line per process: its group (it leads one, `platform::command`).
            writeln!(self.pipe, "{group}")?;
            self.pipe.flush()
        }

        pub(super) fn forget(&mut self, group: u32) -> io::Result<()> {
            writeln!(self.pipe, "-{group}")?;
            self.pipe.flush()
        }
    }
}

#[cfg(test)]
mod tests {
    use std::process::Stdio;
    use std::time::Duration;

    use tokio::io::{AsyncBufReadExt, AsyncReadExt, BufReader};

    use super::*;
    use crate::platform;

    /// Set in the process this test starts to play an app holding a CLI's tree.
    const HELPER: &str = "A1PA_GUARD_HELPER";

    /// A process that starts a child of its own, which says it started; both keep the inherited
    /// output open for 30 s.
    fn tree() -> tokio::process::Command {
        #[cfg(windows)]
        {
            let mut cmd = platform::command(std::path::Path::new("cmd.exe"));
            // As typed: cmd reads its own quoting.
            cmd.raw_arg("/C cmd /C \"echo grandchild & ping -n 30 127.0.0.1 >NUL\"");
            cmd
        }
        #[cfg(not(windows))]
        {
            let mut cmd = platform::command(std::path::Path::new("/bin/sh"));
            cmd.args(["-c", "sh -c 'echo grandchild; sleep 30'; true"]);
            cmd
        }
    }

    #[tokio::test]
    async fn a_tree_dies_with_the_app_that_holds_it() {
        if std::env::var_os(HELPER).is_some() {
            // The app: a tree on its own output, guarded, then it hangs until killed.
            let child = tree().stdout(Stdio::inherit()).spawn().unwrap();
            guard(&child);
            println!("guard-helper-ready");
            std::future::pending::<()>().await;
        }
        let exe = std::env::current_exe().unwrap();
        let mut app = tokio::process::Command::new(exe)
            .args([
                "--exact",
                "platform::guard::tests::a_tree_dies_with_the_app_that_holds_it",
                "--nocapture",
                "--test-threads=1",
            ])
            .env(HELPER, "1")
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .spawn()
            .unwrap();
        let mut lines = BufReader::new(app.stdout.take().unwrap());
        let (mut ready, mut started) = (false, false);
        let mut line = String::new();
        // The bounds are only reached if something is broken.
        while !(ready && started) {
            line.clear();
            let read = tokio::time::timeout(Duration::from_secs(20), lines.read_line(&mut line))
                .await
                .expect("the helper and its tree say when they are ready")
                .unwrap();
            assert!(read > 0, "the helper ended before it was ready");
            ready |= line.contains("guard-helper-ready");
            started |= line.contains("grandchild");
        }
        // As a crash: no chance to clean anything up.
        app.start_kill().unwrap();
        let _ = app.wait().await;
        let mut rest = Vec::new();
        assert!(
            tokio::time::timeout(Duration::from_secs(10), lines.read_to_end(&mut rest))
                .await
                .is_ok(),
            "a process the dead app started still runs"
        );
    }
}
