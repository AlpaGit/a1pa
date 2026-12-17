//! A process and everything it started, ended at once (Windows): what `taskkill /T /F` does,
//! without starting a program for it (taskkill took from 650 to 800 ms here, and a stop must
//! be at once). What shows a window is left running, with all it started (`spare`).

use std::ffi::c_void;

type Handle = *mut c_void;

/// `TH32CS_SNAPPROCESS`.
const SNAP_PROCESSES: u32 = 0x0000_0002;
/// `PROCESS_TERMINATE | PROCESS_QUERY_LIMITED_INFORMATION | SYNCHRONIZE`: ended, read, and
/// waited for until it has exited (`Opened::ended_within`).
const ACCESS: u32 = 0x0001 | 0x1000 | 0x0010_0000;
/// `INVALID_HANDLE_VALUE`.
const INVALID: isize = -1;
/// How many times the process list is read at most: each look after the first catches what
/// the tree started while the one before was being ended.
const LOOKS: usize = 3;

/// `PROCESSENTRY32W`.
#[repr(C)]
struct Entry {
    size: u32,
    usage: u32,
    pid: u32,
    heap: usize,
    module: u32,
    threads: u32,
    parent: u32,
    priority: i32,
    flags: u32,
    exe: [u16; 260],
}

/// `FILETIME`.
#[repr(C)]
#[derive(Default, Clone, Copy)]
struct FileTime {
    low: u32,
    high: u32,
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn CreateToolhelp32Snapshot(flags: u32, pid: u32) -> Handle;
    fn Process32FirstW(snapshot: Handle, entry: *mut Entry) -> i32;
    fn Process32NextW(snapshot: Handle, entry: *mut Entry) -> i32;
    fn OpenProcess(access: u32, inherit: i32, pid: u32) -> Handle;
    fn GetProcessTimes(
        process: Handle,
        created: *mut FileTime,
        exited: *mut FileTime,
        kernel: *mut FileTime,
        user: *mut FileTime,
    ) -> i32;
    fn TerminateProcess(process: Handle, code: u32) -> i32;
    fn WaitForSingleObject(handle: Handle, ms: u32) -> u32;
    fn GetSystemTimeAsFileTime(now: *mut FileTime);
    fn CloseHandle(handle: Handle) -> i32;
}

/// A process opened to be ended: while its handle is open, its id names no other process.
pub(super) struct Opened {
    handle: Handle,
    /// When it started, as the system counts process start times.
    pub(super) created: u64,
}

impl Opened {
    pub(super) fn open(pid: u32) -> Option<Opened> {
        // SAFETY: a plain call; a process gone or out of reach gives a null handle.
        let handle = unsafe { OpenProcess(ACCESS, 0, pid) };
        if handle.is_null() {
            return None;
        }
        let mut t = [FileTime::default(); 4];
        let [created, exited, kernel, user] = &mut t;
        // SAFETY: `handle` is live (opened above, closed on drop) and each pointer is to a
        // FILETIME of ours that outlives the call.
        let ok = unsafe { GetProcessTimes(handle, created, exited, kernel, user) };
        let opened = Opened {
            handle,
            created: (u64::from(t[0].high) << 32) | u64::from(t[0].low),
        };
        (ok != 0).then_some(opened)
    }

    pub(super) fn end(&self) {
        // SAFETY: `handle` is live and was opened with PROCESS_TERMINATE.
        unsafe { TerminateProcess(self.handle, 1) };
    }

    /// Whether it has exited, waiting `ms` at most: an ended process stays in its job until then.
    pub(super) fn ended_within(&self, ms: u32) -> bool {
        // SAFETY: `handle` is live and was opened with SYNCHRONIZE; `WAIT_OBJECT_0` is 0.
        unsafe { WaitForSingleObject(self.handle, ms) == 0 }
    }

    /// Its handle, live while `self` is.
    pub(super) fn handle(&self) -> std::os::windows::io::RawHandle {
        self.handle
    }
}

impl Drop for Opened {
    fn drop(&mut self) {
        // SAFETY: `handle` was opened by `open` and is closed only here.
        unsafe { CloseHandle(self.handle) };
    }
}

/// The system's time now, as process start times count it.
fn now() -> u64 {
    let mut t = FileTime::default();
    // SAFETY: the pointer is to a FILETIME of ours that outlives the call.
    unsafe { GetSystemTimeAsFileTime(&mut t) };
    (u64::from(t.high) << 32) | u64::from(t.low)
}

/// Every process now running, with its parent's id. A list the system does not give: none.
pub(super) fn processes() -> Vec<(u32, u32)> {
    // The pairs, a few hundred: each pass walks them for every process it ends.
    let mut all = Vec::with_capacity(512);
    each(|e| all.push((e.pid, e.parent)));
    all
}

/// Every process now running among `pids`, with its parent's id and its program's name
/// (`node.exe`): what the user is shown of a conversation's processes (`machine`).
pub(super) fn named(pids: &[u32]) -> Vec<(u32, u32, String)> {
    // A handful, those asked for.
    let mut found = Vec::with_capacity(pids.len());
    each(|e| {
        if pids.contains(&e.pid) {
            let end = e.exe.iter().position(|&c| c == 0).unwrap_or(e.exe.len());
            // Allocated: the name the user reads, once a look.
            found.push((e.pid, e.parent, String::from_utf16_lossy(&e.exe[..end])));
        }
    });
    found
}

/// Calls `f` with each process now running, as the system lists them. None listed: never.
fn each(mut f: impl FnMut(&Entry)) {
    // SAFETY: a plain call; its handle is checked, then closed below.
    let snapshot = unsafe { CreateToolhelp32Snapshot(SNAP_PROCESSES, 0) };
    if snapshot.is_null() || snapshot as isize == INVALID {
        return;
    }
    // SAFETY: an all-zero PROCESSENTRY32W is a valid value (integers and an array of them).
    let mut entry: Entry = unsafe { std::mem::zeroed() };
    entry.size = size_of::<Entry>() as u32;
    // SAFETY: `snapshot` is live and `entry` is a PROCESSENTRY32W of ours, its size set.
    let mut more = unsafe { Process32FirstW(snapshot, &mut entry) } != 0;
    while more {
        f(&entry);
        // SAFETY: as above.
        more = unsafe { Process32NextW(snapshot, &mut entry) } != 0;
    }
    // SAFETY: `snapshot` is live and closed only here.
    unsafe { CloseHandle(snapshot) };
}

/// Ends `root` and every process it started, theirs too, but a process that shows a window and
/// all it started (`spare`); `root` itself too when `spare_root` (a process a stopped command
/// left, never one a1pa started: a CLI is always ended). A process is taken as a child only if it
/// started after its parent did and before the list was read: an id a dead process left may name
/// a process since, even between the list and its opening. `root` first, so it starts nothing
/// more; another look catches what the tree started meanwhile.
pub(super) fn kill(root: u32, spare_root: bool) {
    let mut windowed = match super::spare::windowed() {
        Ok(windowed) => windowed,
        Err(error) => {
            tracing::warn!("Window inventory failed; processes were retained: {error}");
            return;
        }
    };
    if !spare_root {
        windowed.remove(&root);
    }
    if windowed.contains(&root) {
        return;
    }
    let Some(first) = Opened::open(root) else {
        return;
    };
    first.end();
    // Each process ended, held open to the end (its id stays its own): a CLI's tree, a handful.
    let mut ended: Vec<(u32, Opened)> = vec![(root, first)];
    for _ in 0..LOOKS {
        let listed = now();
        let all = processes();
        let before = ended.len();
        let mut i = 0;
        while i < ended.len() {
            let (parent, born) = (ended[i].0, ended[i].1.created);
            i += 1;
            for &(pid, _) in all.iter().filter(|&&(_, p)| p == parent) {
                if ended.iter().any(|(seen, _)| *seen == pid) {
                    continue;
                }
                let Some(child) = Opened::open(pid) else {
                    continue;
                };
                // A window's process is left, and with it all it started: never walked.
                if child.created < born || child.created > listed || windowed.contains(&pid) {
                    continue;
                }
                child.end();
                ended.push((pid, child));
            }
        }
        if ended.len() == before {
            break;
        }
    }
}

#[cfg(test)]
mod tests {
    use std::process::Stdio;
    use std::time::Duration;

    use tokio::io::{AsyncBufReadExt, AsyncReadExt, BufReader};

    /// A CLI's tree ends with it, down to the grandchild that still holds its output.
    #[tokio::test]
    async fn a_tree_ends_with_its_first_process() {
        let mut cmd = crate::platform::command(std::path::Path::new("cmd.exe"));
        // As typed: cmd reads its own quoting.
        cmd.raw_arg("/C cmd /C \"echo grandchild & ping -n 30 127.0.0.1 >NUL\"");
        let mut child = cmd
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let mut out = BufReader::new(child.stdout.take().unwrap());
        let mut line = String::new();
        // The bounds are only reached if something is broken.
        tokio::time::timeout(Duration::from_secs(20), out.read_line(&mut line))
            .await
            .expect("the grandchild starts")
            .unwrap();
        assert!(line.contains("grandchild"), "{line}");
        crate::platform::kill(&mut child).await;
        let mut rest = Vec::new();
        assert!(
            tokio::time::timeout(Duration::from_secs(10), out.read_to_end(&mut rest))
                .await
                .is_ok(),
            "a process of the tree still holds its output"
        );
    }
}
