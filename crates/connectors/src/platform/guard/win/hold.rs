//! What a background command runs in (`platform::hold`): a job of its own, outside the app's, so
//! that it outlives a1pa. Its keeper holds the only lasting handle: the keeper gone, however it
//! went, the job takes everything with it. The job has a name, by which any a1pa ends it or lists
//! what it runs, the one that started it or a later one.

use std::ffi::c_void;
use std::io;
use std::os::windows::io::AsRawHandle;
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::{Child, Command};

use super::{
    AssignProcessToJobObject, BasicLimits, CloseHandle, CreateJobObjectW, EXTENDED_LIMITS,
    ExtendedLimits, Handle, KILL_ON_CLOSE, SetInformationJobObject,
};
use crate::platform::hold::Finished;
use crate::platform::{spare, tree};

/// `JOB_OBJECT_ALL_ACCESS`.
const ALL: u32 = 0x001f_001f;
/// `CREATE_NO_WINDOW | CREATE_SUSPENDED`: a hidden console, which all the command starts shares;
/// it runs nothing before it is in its job.
const HIDDEN_SUSPENDED: u32 = 0x0800_0000 | 0x0000_0004;
/// What draws a console, hidden or not: no program of the command's own.
const CONSOLES: [&str; 2] = ["conhost.exe", "OpenConsole.exe"];

#[link(name = "kernel32")]
unsafe extern "system" {
    fn OpenJobObjectW(access: u32, inherit: i32, name: *const u16) -> Handle;
}

#[link(name = "ntdll")]
unsafe extern "system" {
    /// Resumes every thread of a process: the standard library keeps no handle on its first one.
    fn NtResumeProcess(process: Handle) -> i32;
}

/// A job's handle, closed as it drops.
pub(in crate::platform) struct Job(Handle);

impl Job {
    /// The job of that name, while something holds it.
    pub(in crate::platform) fn open(name: &str) -> Option<Job> {
        let name = wide(name);
        // SAFETY: a NUL-terminated name that outlives the call; a null handle is checked.
        let job = unsafe { OpenJobObjectW(ALL, 0, name.as_ptr()) };
        (!job.is_null()).then_some(Job(job))
    }

    pub(super) fn handle(&self) -> Handle {
        self.0
    }

    fn limit(&self, flags: u32) -> io::Result<()> {
        let limits = ExtendedLimits {
            basic: BasicLimits {
                limit_flags: flags,
                ..Default::default()
            },
            ..Default::default()
        };
        // SAFETY: the job is live until `self` drops; `limits` has the layout of
        // JOBOBJECT_EXTENDED_LIMIT_INFORMATION, outlives the call, and its size is given.
        let set = unsafe {
            SetInformationJobObject(
                self.0,
                EXTENDED_LIMITS,
                &limits as *const ExtendedLimits as *const c_void,
                size_of::<ExtendedLimits>() as u32,
            )
        };
        match set {
            0 => Err(io::Error::last_os_error()),
            _ => Ok(()),
        }
    }

    /// Ends all it runs but what shows a window (`spare`).
    pub(in crate::platform) fn end(&self) {
        spare::end_in(self.0, spare::Started::default());
    }
}

impl Drop for Job {
    fn drop(&mut self) {
        // SAFETY: opened by `Job::open` or `Hold::of`, closed only here.
        unsafe { CloseHandle(self.0) };
    }
}

// SAFETY: a job handle is a kernel object handle, usable from any thread.
unsafe impl Send for Job {}

/// Allocated: the name as the system reads it, once per call.
fn wide(name: &str) -> Vec<u16> {
    name.encode_utf16().chain(Some(0)).collect()
}

/// A background command and its job, in its keeper.
pub struct Hold {
    child: Child,
    job: Job,
}

impl Hold {
    /// Starts `cmd` in a job named `name`, with all it will start: a shell may start its first
    /// program within microseconds, which must not be out of it.
    pub fn start(cmd: &mut Command, name: &str, _ask: &Path) -> io::Result<Hold> {
        let mut child = cmd.creation_flags(HIDDEN_SUSPENDED).spawn()?;
        let held = Hold::job(&child, name).and_then(|job| {
            // SAFETY: the child's handle is live, with every access (its creator's).
            match unsafe { NtResumeProcess(child.as_raw_handle() as Handle) } {
                status if status < 0 => Err(io::Error::other(format!(
                    "the command did not start (status {status:#x})"
                ))),
                _ => Ok(job),
            }
        });
        match held {
            Ok(job) => Ok(Hold { child, job }),
            Err(e) => {
                // It ran nothing: never left suspended.
                let _ = child.kill();
                let _ = child.wait();
                Err(e)
            }
        }
    }

    fn job(child: &Child, name: &str) -> io::Result<Job> {
        let name = wide(name);
        // SAFETY: no security attributes, a NUL-terminated name that outlives the call.
        let job = unsafe { CreateJobObjectW(std::ptr::null(), name.as_ptr()) };
        if job.is_null() {
            return Err(io::Error::last_os_error());
        }
        let job = Job(job);
        job.limit(KILL_ON_CLOSE)?;
        // SAFETY: the job is live, and the child's handle is held by its owner for the call.
        if unsafe { AssignProcessToJobObject(job.0, child.as_raw_handle() as Handle) } == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(job)
    }

    /// Waits for the command's end.
    pub fn wait(&mut self) -> io::Result<()> {
        self.child.wait().map(|_| ())
    }

    /// The command ended: what it left running ends too, but what shows a window, which goes on
    /// as if the user had opened it, still in this job.
    pub fn finish(&mut self) -> Finished {
        // Waited for already: it answers at once.
        let code = self.child.wait().ok().and_then(|s| s.code());
        let ids = self.runs();
        if ids.is_empty() {
            return Finished {
                code,
                left: Vec::new(),
                windows: false,
            };
        }
        // Read before they end: an ended process has no name any more.
        let named = tree::named(&ids);
        let started = spare::Started::default();
        let ended = spare::end_in(self.job.0, started);
        let gone = ended.ids();
        let windows = spare::only_kept_left(self.job.0, started, ended)
            && !self.runs().is_empty()
            // Those windows no longer close with the keeper.
            && self
                .job
                .limit(0)
                .inspect_err(|e| {
                    tracing::debug!("a background command's windows close with it: {e}");
                })
                .is_ok();
        let left = gone
            .into_iter()
            .map(|pid| {
                let known = named.iter().find(|(p, _, _)| *p == pid);
                // Owned: said in the report. One that began since the names were read has none.
                known.map_or_else(|| "a program".to_string(), |(_, _, name)| name.clone())
            })
            .filter(|name| !CONSOLES.contains(&name.as_str()))
            .collect();
        Finished {
            code,
            left,
            windows,
        }
    }

    #[cfg(test)]
    pub(in crate::platform) fn child(&mut self) -> &mut Child {
        &mut self.child
    }

    /// The processes in its job now. A list the system does not give: none.
    fn runs(&self) -> Vec<u32> {
        spare::in_job(self.job.0).map_or_else(Vec::new, |(ids, _)| ids)
    }

    /// Waits until nothing of the command's is left: its job, which this holds, names its windows
    /// until then.
    pub fn windows_closed(&self) {
        // One that ends between the list and its opening is not found: listed again, a few times.
        let mut missed = 0;
        while missed < 5 {
            let ids = self.runs();
            if ids.is_empty() {
                return;
            }
            match ids.iter().find_map(|&pid| tree::Opened::open(pid)) {
                // `INFINITE`.
                Some(one) => {
                    one.ended_within(u32::MAX);
                }
                None => missed += 1,
            }
        }
    }
}
