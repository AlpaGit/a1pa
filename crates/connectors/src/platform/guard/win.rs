//! The guard on Windows: the app's job, a job of its own per guarded process, and the watchdog
//! (`super`).

use std::ffi::c_void;
use std::io;

#[path = "win/bench.rs"]
mod bench;
pub(crate) use bench::BenchProcesses;
#[path = "win/hold.rs"]
mod hold;
pub use hold::Hold;
pub(in crate::platform) use hold::Job;
#[path = "win/tie.rs"]
mod tie;
pub(crate) use tie::tie;

type Handle = *mut c_void;

/// `JobObjectExtendedLimitInformation`.
const EXTENDED_LIMITS: i32 = 9;
/// `JobObjectBasicAccountingInformation`.
const BASIC_ACCOUNTING: i32 = 1;
/// `JobObjectBasicProcessIdList`.
const PROCESS_IDS: i32 = 3;
/// `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`: the job's last handle closed, its processes die. No
/// `JOB_OBJECT_LIMIT_BREAKAWAY_OK` beside it (see the module's head): a program that asks to
/// break away checks first (Git Bash, Codex), and one that does not would fail to start.
const KILL_ON_CLOSE: u32 = 0x2000;
/// `CREATE_NO_WINDOW | CREATE_BREAKAWAY_FROM_JOB`: the watchdog outlives a job the app may be
/// in (a terminal's, a launcher's), when that job allows it.
const NO_WINDOW: u32 = 0x0800_0000;
const BREAKAWAY: u32 = 0x0100_0000;
/// `SYNCHRONIZE`: enough to wait for the app's end.
const SYNCHRONIZE: u32 = 0x0010_0000;
/// `DUPLICATE_SAME_ACCESS`.
const SAME_ACCESS: u32 = 0x2;
/// `INFINITE`.
const FOREVER: u32 = u32::MAX;
/// `JOB_OBJECT_LIMIT_BREAKAWAY_OK | JOB_OBJECT_LIMIT_SILENT_BREAKAWAY_OK`: set once the job has
/// lost its kill, so that what a program kept for its window starts later runs outside it.
const BREAKAWAY_OK: u32 = 0x0800;
const SILENT_BREAKAWAY_OK: u32 = 0x1000;
/// `SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION`: enough to see a process end.
const WATCH: u32 = 0x0010_0000 | 0x1000;
/// `WAIT_OBJECT_0`: the process waited on has ended.
const ENDED: u32 = 0;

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
    fn QueryInformationJobObject(
        job: Handle,
        class: i32,
        info: *mut c_void,
        len: u32,
        returned: *mut u32,
    ) -> i32;
    fn IsProcessInJob(process: Handle, job: Handle, result: *mut i32) -> i32;
    fn GetProcessId(process: Handle) -> u32;
    fn GetCurrentProcess() -> Handle;
    fn DuplicateHandle(
        from_process: Handle,
        from: Handle,
        to_process: Handle,
        to: *mut Handle,
        access: u32,
        inherit: i32,
        options: u32,
    ) -> i32;
    fn WaitForSingleObject(handle: Handle, ms: u32) -> u32;
    fn CloseHandle(handle: Handle) -> i32;
}

#[link(name = "user32")]
unsafe extern "system" {
    fn PeekMessageW(msg: *mut c_void, window: Handle, min: u32, max: u32, remove: u32) -> i32;
}

/// The app's job, and each guarded process's own. The app's handle is never closed by the
/// app: the system closes it when the app ends, and that is what kills the CLIs.
pub(in crate::platform) struct Guard {
    app: Handle,
    /// A handful at a time: one per CLI running, a call's worth.
    calls: Vec<Call>,
    /// The watchdog was asked to start (once, after the first process is in the job: never
    /// while a CLI runs outside it).
    watched: bool,
}

/// A guarded process and its job of its own, nested in the app's: with no limits, so the end
/// of a call (its handle closed) leaves what it started running, in the app's job.
pub(in crate::platform) struct Call {
    pid: u32,
    /// Held to see it end; while it is open, `pid` names no other process.
    process: Handle,
    job: Handle,
    /// The conversation it works for, when it does (`guard_for`).
    conversation: Option<String>,
}

impl Call {
    fn new(process: Handle, conversation: Option<&str>) -> io::Result<Call> {
        // SAFETY: no security attributes and no name: both may be null.
        let job = unsafe { CreateJobObjectW(std::ptr::null(), std::ptr::null()) };
        if job.is_null() {
            return Err(io::Error::last_os_error());
        }
        let mut held: Handle = std::ptr::null_mut();
        // SAFETY: `job` is the live job just created and `process` the child's live handle,
        // borrowed for these calls; `held` is ours to write and is closed on drop.
        let ok = unsafe {
            AssignProcessToJobObject(job, process) != 0
                && DuplicateHandle(
                    GetCurrentProcess(),
                    process,
                    GetCurrentProcess(),
                    &mut held,
                    WATCH,
                    0,
                    0,
                ) != 0
        };
        if !ok {
            let e = io::Error::last_os_error();
            // SAFETY: `job` is live and closed only here on this path.
            unsafe { CloseHandle(job) };
            return Err(e);
        }
        // SAFETY: `held` is live, duplicated above.
        let pid = unsafe { GetProcessId(held) };
        Ok(Call {
            pid,
            process: held,
            job,
            // Owned: kept as long as the call's job lives, a short id.
            conversation: conversation.map(str::to_string),
        })
    }

    /// The ids of the processes in its job now (its CLI, what it started, theirs), `MOST` at
    /// most. None read: none.
    fn listed(&self) -> Vec<u32> {
        /// More than an agent's work starts at once.
        const MOST: usize = 256;
        // `JOBOBJECT_BASIC_PROCESS_ID_LIST` with room for `MOST` ids.
        #[repr(C)]
        struct Ids {
            assigned: u32,
            listed: u32,
            ids: [usize; MOST],
        }
        let mut list = Ids {
            assigned: 0,
            listed: 0,
            ids: [0; MOST],
        };
        // SAFETY: `job` is live until drop; `list` is a writable buffer of the size given,
        // laid out as the system's structure.
        let ok = unsafe {
            QueryInformationJobObject(
                self.job,
                PROCESS_IDS,
                (&mut list as *mut Ids).cast(),
                std::mem::size_of::<Ids>() as u32,
                std::ptr::null_mut(),
            )
        };
        // A job of more than `MOST` fills the list and says it is short: those are enough to
        // show (the rest stay in the count).
        if ok == 0 && list.listed == 0 {
            return Vec::new();
        }
        let n = (list.listed as usize).min(MOST);
        // Allocated: the ids, read out of the system's buffer.
        list.ids[..n].iter().map(|&id| id as u32).collect()
    }

    /// Ends what is in its job but what shows a window and all it started (`spare`): its CLI
    /// exited first too (told to stop, it exits on its input closed), what it left ends all the
    /// same. The CLI itself is always ended, whatever window it shows.
    pub(in crate::platform) fn end(&self) {
        let started = crate::platform::spare::Started {
            root: Some(self.pid),
            app: None,
        };
        // `job` is live until `self` drops.
        crate::platform::spare::end_in(self.job, started);
    }

    fn ended(&self) -> bool {
        // SAFETY: `process` is live until drop; a zero wait only looks.
        unsafe { WaitForSingleObject(self.process, 0) == ENDED }
    }

    /// Whether nothing runs in its job any more (its CLI and all it started gone). Unread:
    /// something may.
    fn idle(&self) -> bool {
        // `JOBOBJECT_BASIC_ACCOUNTING_INFORMATION`: four times, then the counts; the active
        // processes the seventh field.
        #[repr(C)]
        #[derive(Default)]
        struct Accounting {
            _times: [i64; 4],
            _page_faults: u32,
            _total: u32,
            active: u32,
            _terminated: u32,
        }
        let mut info = Accounting::default();
        // SAFETY: `job` is live until drop; `info` is a writable buffer of the size given.
        let ok = unsafe {
            QueryInformationJobObject(
                self.job,
                BASIC_ACCOUNTING,
                (&mut info as *mut Accounting).cast(),
                std::mem::size_of::<Accounting>() as u32,
                std::ptr::null_mut(),
            )
        };
        ok != 0 && info.active == 0
    }
}

impl Drop for Call {
    fn drop(&mut self) {
        // SAFETY: both handles were opened by `Call::new` and are closed only here.
        unsafe {
            CloseHandle(self.process);
            CloseHandle(self.job);
        }
    }
}

// SAFETY: job and process handles are kernel object handles, usable from any thread; they
// are only used under the guard's lock.
unsafe impl Send for Guard {}

/// Starts the watchdog (`WATCHDOG`), with no window and out of the app's own job when it may,
/// and hands it the app's job and the app itself: duplicated into it, their values written to
/// its input. Not served: nothing.
fn start_watchdog(job: Handle) -> io::Result<()> {
    use std::io::Write;
    use std::os::windows::io::AsRawHandle;
    use std::os::windows::process::CommandExt;
    let Some(make) = super::WATCHDOG.get() else {
        return Ok(());
    };
    let Some(mut cmd) = make() else {
        return Ok(());
    };
    cmd.stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    let mut watchdog = match cmd.creation_flags(NO_WINDOW | BREAKAWAY).spawn() {
        Ok(w) => w,
        // A job of the app's that allows no breakaway: inside it, then.
        Err(_) => cmd.creation_flags(NO_WINDOW).spawn()?,
    };
    let there = watchdog.as_raw_handle() as Handle;
    let (mut job_there, mut app_there): (Handle, Handle) =
        (std::ptr::null_mut(), std::ptr::null_mut());
    // SAFETY: `job` is the live job, `there` the watchdog's live handle (all access, its
    // creator's), and the pseudo-handle of this process is always valid; the handles made
    // belong to the watchdog, closed when it ends.
    let ok = unsafe {
        DuplicateHandle(
            GetCurrentProcess(),
            job,
            there,
            &mut job_there,
            0,
            0,
            SAME_ACCESS,
        ) != 0
            && DuplicateHandle(
                GetCurrentProcess(),
                GetCurrentProcess(),
                there,
                &mut app_there,
                SYNCHRONIZE,
                0,
                0,
            ) != 0
    };
    if !ok {
        // Its input closes with nothing on it: it exits, closing what it was given.
        return Err(io::Error::last_os_error());
    }
    let mut input = watchdog
        .stdin
        .take()
        .ok_or_else(|| io::Error::other("the watchdog started without its input"))?;
    // One short line: the two handles' values in the watchdog. Then its input closes.
    writeln!(input, "{} {}", job_there as usize, app_there as usize)
}

/// The watchdog's work (`super::watchdog`): the app's job and the app, as `start_watchdog`
/// handed them; once the app has ended, what has no window in the job ends, and only if all that
/// is left shows a window (with what it started) does the job lose its kill (and let what those
/// start later run outside it, as if the user had started it); the watchdog then exits. Given
/// nothing, or a wait that fails: it exits at once, and the job keeps its kill. Answers why, as
/// the watchdog's exit code: 0 the job lost its kill, 1 nothing handed or the wait failed, 2 more
/// than windows left in the job, 3 the kill could not be lifted.
pub(super) fn watch() -> i32 {
    // A program without a window of its own: the busy cursor stops at its first look at its
    // messages, here at once.
    let mut msg = [0u8; 64];
    // SAFETY: `msg` is a writable buffer at least as large as MSG; nothing is removed (`PM_NOREMOVE`).
    unsafe { PeekMessageW(msg.as_mut_ptr().cast(), std::ptr::null_mut(), 0, 0, 0) };
    // Allocated: one short line, read once.
    let mut line = String::new();
    if std::io::stdin().read_line(&mut line).is_err() {
        return 1;
    }
    let mut values = line.split_whitespace().map(str::parse::<usize>);
    let (Some(Ok(job)), Some(Ok(app))) = (values.next(), values.next()) else {
        return 1;
    };
    let (job, app) = (job as Handle, app as Handle);
    // SAFETY: `app` was duplicated into this process by the app with SYNCHRONIZE access; it is
    // ours, closed when this process ends.
    if unsafe { WaitForSingleObject(app, FOREVER) } != ENDED {
        return 1;
    }
    // SAFETY: as above.
    let app_pid = unsafe { GetProcessId(app) };
    let started = crate::platform::spare::Started {
        root: None,
        // Every CLI and agent the app started is ended, whatever window it shows.
        app: (app_pid != 0).then_some(app_pid),
    };
    let ended = crate::platform::spare::end_in(job, started);
    if !crate::platform::spare::only_kept_left(job, started, ended) {
        return 2;
    }
    let limits = ExtendedLimits {
        basic: BasicLimits {
            limit_flags: BREAKAWAY_OK | SILENT_BREAKAWAY_OK,
            ..Default::default()
        },
        ..Default::default()
    };
    // SAFETY: `job` was duplicated into this process with the app's own access to it; `limits`
    // has the layout of JOBOBJECT_EXTENDED_LIMIT_INFORMATION and outlives the call.
    let cleared = unsafe {
        SetInformationJobObject(
            job,
            EXTENDED_LIMITS,
            &limits as *const ExtendedLimits as *const c_void,
            size_of::<ExtendedLimits>() as u32,
        )
    };
    if cleared == 0 {
        return 3;
    }
    // What started between the last look and the clearing.
    crate::platform::spare::end_in(job, started);
    0
}

impl Guard {
    pub(super) fn new() -> io::Result<Guard> {
        // SAFETY: no security attributes and no name: both may be null.
        let handle = unsafe { CreateJobObjectW(std::ptr::null(), std::ptr::null()) };
        if handle.is_null() {
            return Err(io::Error::last_os_error());
        }
        let limits = ExtendedLimits {
            basic: BasicLimits {
                limit_flags: KILL_ON_CLOSE,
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
        Ok(Guard {
            app: handle,
            calls: Vec::new(),
            watched: false,
        })
    }

    pub(super) fn add(
        &mut self,
        process: super::Process,
        conversation: Option<&str>,
    ) -> io::Result<()> {
        let process = process.ok_or_else(|| io::Error::other("the process has already exited"))?;
        // SAFETY: both handles are live: the job is never closed by the app, and `process`
        // is the child's handle, kept open by its owner, borrowed for this call.
        if unsafe { AssignProcessToJobObject(self.app, process as Handle) } == 0 {
            return Err(io::Error::last_os_error());
        }
        // The process is in the job: now the watchdog, once.
        if !std::mem::replace(&mut self.watched, true)
            && let Err(e) = start_watchdog(self.app)
        {
            tracing::debug!("the CLIs' watchdog did not start: {e}");
        }
        // In the app's job first: its own then nests inside it. Without one (a system that
        // does not nest jobs), a stop walks the process tree as before.
        let call = match Call::new(process as Handle, conversation) {
            Ok(call) => call,
            Err(e) => {
                tracing::debug!("a process's own job could not be set up: {e}");
                return Err(e);
            }
        };
        // Those whose process and all it started ended go; one whose id is this one's ended
        // long ago (an id is reused only once its process is gone): what it started stays in
        // the app's job, and a stop of this one never names it.
        self.calls
            .retain(|c| c.pid != call.pid && !(c.ended() && c.idle()));
        self.calls.push(call);
        Ok(())
    }

    /// The guarded process `pid` and its job of its own, out of the guard: ended outside its lock
    /// (`Call::end`), so that no other CLI waits to enter the job meanwhile.
    pub(super) fn take(&mut self, pid: u32) -> Option<Call> {
        let k = self.calls.iter().position(|c| c.pid == pid)?;
        Some(self.calls.swap_remove(k))
    }

    pub(super) fn prune_empty(&mut self) {
        // An unread job remains owned; only a confirmed empty job releases its handles.
        self.calls.retain(|call| !call.idle());
    }

    pub(in crate::platform) fn keep_survivors(&mut self, call: Call) {
        self.prune_empty();
        if !call.idle() {
            // Move the original job owner back into its inventory. Reusing the call avoids
            // duplicating handles or sharing mutable ownership merely to preserve attribution.
            self.calls.push(call);
        }
    }

    /// Each conversation's processes now, by the jobs of the calls that work for it: those
    /// whose job still runs something.
    pub(in crate::platform) fn conversations(&self) -> Vec<(&str, Vec<u32>)> {
        self.calls
            .iter()
            .filter_map(|c| Some((c.conversation.as_deref()?, c)))
            .map(|(id, c)| (id, c.listed()))
            .filter(|(_, ids)| !ids.is_empty())
            // Allocated: each conversation with its ids, once a look.
            .collect()
    }

    /// The calls that work for conversation `id`, out of the guard: ended outside its lock, as
    /// `take` does.
    pub(in crate::platform) fn take_conversation(&mut self, id: &str) -> Vec<Call> {
        // Allocated: the calls split in two, a handful.
        let (theirs, rest) = std::mem::take(&mut self.calls)
            .into_iter()
            .partition(|c| c.conversation.as_deref() == Some(id));
        self.calls = rest;
        theirs
    }

    pub(super) fn started_by(&self, cli: Option<u32>, process: super::RawHandle) -> bool {
        let job = cli
            .and_then(|pid| self.calls.iter().find(|c| c.pid == pid))
            .map_or(self.app, |c| c.job);
        let mut inside = 0;
        // SAFETY: `job` is live (the app's is never closed, a call's until it drops, not
        // while the lock is held) and `process` is the caller's live handle, borrowed.
        let ok = unsafe { IsProcessInJob(process as Handle, job, &mut inside) };
        ok != 0 && inside != 0
    }
}
