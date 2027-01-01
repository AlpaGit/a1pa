//! What shows a window is never ended (Windows, docs/CONNECTORS.md §1.2): a browser or an editor
//! an agent's command opened outlives a stop and the app's end, with all it started (a browser's
//! helpers, an editor's); what has no window (a shell, a server, a command) dies as before.
//!
//! A process shows a window when it owns a visible top-level window at the moment of the look; a
//! console's window never counts (a server started in one dies all the same, whichever terminal
//! draws it). One that has not opened its window yet is ended like the rest. Only a process's
//! ancestors in the same job count (every CLI descends from the app, whose window must keep
//! nothing), and what a1pa started itself (a CLI, an agent) is never kept: its windowless shells
//! and servers would be kept with it.

use std::collections::{HashMap, HashSet};
use std::ffi::c_void;
use std::time::{Duration, Instant};

use super::tree::{self, Opened};

type Handle = *mut c_void;

/// `JobObjectBasicProcessIdList`.
const PROCESS_IDS: i32 = 3;
/// `ERROR_MORE_DATA`: the list holds as many ids as fit.
const MORE_DATA: i32 = 234;
/// The ids read at once: a job with more is never called safe to leave (`end_in`).
const MAX_IDS: usize = 1024;
/// How many times a job's processes are read at most: each look after the first catches what
/// its processes started while the one before was being ended.
const LOOKS: usize = 3;
/// A console's window class: its owner is the console's program, never a window of its own.
const CONSOLE: &str = "ConsoleWindowClass";

#[link(name = "user32")]
unsafe extern "system" {
    fn EnumWindows(each: unsafe extern "system" fn(Handle, isize) -> i32, param: isize) -> i32;
    fn IsWindowVisible(window: Handle) -> i32;
    fn GetWindowThreadProcessId(window: Handle, pid: *mut u32) -> u32;
    fn GetClassNameW(window: Handle, name: *mut u16, len: i32) -> i32;
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn SetLastError(error: u32);
    fn QueryInformationJobObject(
        job: Handle,
        class: i32,
        info: *mut c_void,
        len: u32,
        returned: *mut u32,
    ) -> i32;
    fn IsProcessInJob(process: Handle, job: Handle, result: *mut i32) -> i32;
}

/// `JOBOBJECT_BASIC_PROCESS_ID_LIST`, with room for `MAX_IDS`.
#[repr(C)]
struct IdList {
    _assigned: u32,
    listed: u32,
    ids: [usize; MAX_IDS],
}

/// The processes that show a visible top-level window now, consoles left out.
pub(super) fn windowed() -> std::io::Result<HashSet<u32>> {
    unsafe extern "system" fn each(window: Handle, found: isize) -> i32 {
        // SAFETY: `found` is the set `windowed` passes below, alive for the whole enumeration and
        // used by nothing else meanwhile (the enumeration runs on this thread).
        let found = unsafe { &mut *(found as *mut HashSet<u32>) };
        // SAFETY: `window` is a window the system enumerates; a gone one only fails the calls.
        if unsafe { IsWindowVisible(window) } == 0 {
            return 1;
        }
        let mut class = [0u16; 32];
        // SAFETY: as above; the buffer holds `class.len()` characters, the call writes fewer.
        let n = unsafe { GetClassNameW(window, class.as_mut_ptr(), class.len() as i32) };
        let n = usize::try_from(n).unwrap_or(0).min(class.len());
        if class[..n].iter().copied().eq(CONSOLE.encode_utf16()) {
            return 1;
        }
        let mut pid = 0;
        // SAFETY: as above, `pid` ours to write.
        unsafe { GetWindowThreadProcessId(window, &mut pid) };
        if pid != 0 {
            found.insert(pid);
        }
        1
    }
    // Allocated: the owners of the visible windows, a few dozen, once per look.
    let mut found = HashSet::new();
    // SAFETY: `each` reads `found` through the pointer only during this call. Clear a stale
    // error so an empty desktop can be distinguished from a failed window inventory.
    unsafe { SetLastError(0) };
    if unsafe { EnumWindows(each, &mut found as *mut HashSet<u32> as isize) } == 0 {
        let error = std::io::Error::last_os_error();
        if error.raw_os_error() != Some(0) {
            return Err(error);
        }
    }
    crate::bench::windowed(&mut found)?;
    Ok(found)
}

/// The ids of the processes in `job` and the jobs nested in it, and whether that is all of them.
/// A list the system does not give: None.
pub(super) fn in_job(job: Handle) -> Option<(Vec<u32>, bool)> {
    // Boxed: 8 KiB, kept on the heap rather than on the stack of whoever ends a job.
    let mut list = Box::new(IdList {
        _assigned: 0,
        listed: 0,
        ids: [0; MAX_IDS],
    });
    // SAFETY: `job` is the caller's live job handle; `list` has the layout of
    // JOBOBJECT_BASIC_PROCESS_ID_LIST with room for MAX_IDS ids, and its size is given.
    let ok = unsafe {
        QueryInformationJobObject(
            job,
            PROCESS_IDS,
            (&mut *list as *mut IdList).cast(),
            size_of::<IdList>() as u32,
            std::ptr::null_mut(),
        )
    };
    let whole = ok != 0;
    if !whole && std::io::Error::last_os_error().raw_os_error() != Some(MORE_DATA) {
        return None;
    }
    let n = (list.listed as usize).min(MAX_IDS);
    // Allocated: the job's ids, a handful, once per look.
    Some((list.ids[..n].iter().map(|&id| id as u32).collect(), whole))
}

/// Whether `process` is in `job` now: an id read in the job's list may name another process by
/// the time it is opened.
fn inside(process: &Opened, job: Handle) -> bool {
    let mut inside = 0;
    // SAFETY: both handles are live: `process` while `Opened` is, `job` the caller's.
    let ok = unsafe { IsProcessInJob(process.handle(), job, &mut inside) };
    ok != 0 && inside != 0
}

/// Of the processes of a job (id, its parent's id, when it started), those kept: each one that
/// shows a window (`windowed`), and every one it started, theirs too. A parent counts only if it
/// is in the job and started before its child (an id a dead parent left may name a process
/// since).
pub(super) fn kept(job: &[(u32, u32, u64)], windowed: &HashSet<u32>) -> HashSet<u32> {
    // Allocated: the job's processes by id, and those kept, a handful, once per look.
    let by_id: HashMap<u32, (u32, u64)> = job.iter().map(|&(p, up, at)| (p, (up, at))).collect();
    let mut kept = HashSet::new();
    for &(pid, _, _) in job {
        let mut at = pid;
        // At most as many steps as processes: a loop of ids never runs forever.
        for _ in 0..=job.len() {
            if windowed.contains(&at) {
                kept.insert(pid);
                break;
            }
            let Some(&(up, born)) = by_id.get(&at) else {
                break;
            };
            match by_id.get(&up) {
                Some(&(_, up_born)) if up != at && up_born <= born => at = up,
                _ => break,
            }
        }
    }
    kept
}

/// What a1pa started itself in a job, never kept for a window of its own: `root` (the CLI a stop
/// ends), and the children of `app` (the app the watchdog guards, every CLI it started).
#[derive(Clone, Copy, Default)]
pub(super) struct Started {
    pub(super) root: Option<u32>,
    pub(super) app: Option<u32>,
}

/// How long the processes `end_in` ended are waited for, at most, before a job is read whole:
/// one ended is still listed in its job until it has exited, a moment after the call (at once on
/// a fast machine, later on a loaded one).
const EXITED_MS: u32 = 5_000;

/// What `end_in` ended, held open (each id stays its own), and whether its last look ended
/// nothing new.
pub(super) struct Ended {
    held: Vec<(u32, Opened)>,
    settled: bool,
}

impl Ended {
    /// The processes ended.
    pub(super) fn ids(&self) -> Vec<u32> {
        // Allocated: a handful, once per job ended.
        self.held.iter().map(|(pid, _)| *pid).collect()
    }
}

/// Ends every process in `job` (its nested jobs too) but those that show a window and all they
/// started (`kept`), and what the ended ones start meanwhile.
pub(super) fn end_in(job: Handle, started: Started) -> Ended {
    // Each process ended, held open to the end (its id stays its own): a handful.
    let mut held: Vec<(u32, Opened)> = Vec::new();
    for _ in 0..LOOKS {
        if end_look(job, started, &mut held) == 0 {
            break;
        }
    }
    // One more look: only one that ends nothing new may leave the rest kept.
    let settled = end_look(job, started, &mut held) == 0;
    Ended { held, settled }
}

/// Whether all that is left in `job` once `ended` has exited is kept (the list read whole, every
/// process in it opened and kept): only then may the job lose its kill. Read before they have
/// exited, the job still lists them, and a window the app's end should leave would die with it.
pub(super) fn only_kept_left(job: Handle, started: Started, ended: Ended) -> bool {
    if !ended.settled {
        return false;
    }
    let until = Instant::now() + Duration::from_millis(u64::from(EXITED_MS));
    let exited = ended.held.iter().all(|(_, o)| {
        let left = until.saturating_duration_since(Instant::now()).as_millis();
        // At most EXITED_MS: it fits.
        o.ended_within(u32::try_from(left).map_or(EXITED_MS, |ms| ms.min(EXITED_MS)))
    });
    exited && all_kept(job, started)
}

/// One look at `job`: ends what is not kept, adds it to `ended`, and answers how many it ended.
fn end_look(job: Handle, started: Started, ended: &mut Vec<(u32, Opened)>) -> usize {
    let Some((ids, _)) = in_job(job) else {
        return 0;
    };
    let (listed, opened) = look(job, &ids, ended);
    let Some(windowed) = windowed_but(started, &listed) else {
        return 0;
    };
    let kept = kept(&listed, &windowed);
    let before = ended.len();
    for (pid, o) in opened {
        if !kept.contains(&pid) {
            o.end();
            ended.push((pid, o));
        }
    }
    ended.len() - before
}

/// Whether every process in `job` now is opened and kept, and the list was read whole.
fn all_kept(job: Handle, started: Started) -> bool {
    let Some((ids, true)) = in_job(job) else {
        return false;
    };
    let (listed, opened) = look(job, &ids, &[]);
    let Some(windowed) = windowed_but(started, &listed) else {
        return false;
    };
    let kept = kept(&listed, &windowed);
    // A process gone between the list and its opening is no longer there to keep; one there that
    // could not be opened can be neither kept nor ended.
    opened.len() == ids.len() && opened.iter().all(|(pid, _)| kept.contains(pid))
}

/// The job's processes not ended yet, opened and still in it, with their parents and start
/// times (the job read first, then every process's parent: a helper started in between still
/// has its parent).
type Looked = (Vec<(u32, u32, u64)>, Vec<(u32, Opened)>);

fn look(job: Handle, ids: &[u32], ended: &[(u32, Opened)]) -> Looked {
    // Allocated: every process's parent, a few hundred, once per look.
    let parents: HashMap<u32, u32> = tree::processes().into_iter().collect();
    // Allocated: the job's processes still to look at, opened, a handful, once per look.
    let opened: Vec<(u32, Opened)> = ids
        .iter()
        .filter(|pid| !ended.iter().any(|(e, _)| e == *pid))
        .filter_map(|&pid| Opened::open(pid).map(|o| (pid, o)))
        .filter(|(_, o)| inside(o, job))
        .collect();
    // Allocated: the same with their parents and start times, for `kept`. A process missing
    // from the list of parents (gone meanwhile) has parent 0, which is never in a job.
    let listed = opened
        .iter()
        .map(|(pid, o)| (*pid, parents.get(pid).copied().unwrap_or(0), o.created))
        .collect();
    (listed, opened)
}

/// The processes that show a window now, but those a1pa started itself (`Started`).
fn windowed_but(started: Started, listed: &[(u32, u32, u64)]) -> Option<HashSet<u32>> {
    let mut windowed = match windowed() {
        Ok(windowed) => windowed,
        Err(error) => {
            tracing::warn!("Window inventory failed; processes were retained: {error}");
            return None;
        }
    };
    if let Some(root) = started.root {
        windowed.remove(&root);
    }
    if let Some(app) = started.app {
        for &(pid, up, _) in listed {
            if up == app {
                windowed.remove(&pid);
            }
        }
    }
    Some(windowed)
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::kept;

    /// A browser an agent's command opened keeps its helpers; the CLI and its shell go.
    #[test]
    fn what_shows_a_window_is_kept_with_all_it_started() {
        // The CLI (1), its shell (2), the browser it opened (3) and the browser's helpers (4, 5),
        // a server beside it (6).
        let job = [
            (1, 100, 10),
            (2, 1, 11),
            (3, 2, 12),
            (4, 3, 13),
            (5, 4, 14),
            (6, 2, 15),
        ];
        let kept = kept(&job, &HashSet::from([3]));
        assert_eq!(kept, HashSet::from([3, 4, 5]));
    }

    /// The app's own window keeps nothing: only parents in the job count.
    #[test]
    fn a_window_outside_the_job_keeps_nothing() {
        let job = [(1, 100, 10), (2, 1, 11)];
        assert!(kept(&job, &HashSet::from([100])).is_empty());
    }

    /// An id a dead parent left, taken since by a window's process, does not keep its child.
    #[test]
    fn a_parent_id_used_again_keeps_nothing() {
        // 7 started at 20; its parent's id, 3, names a process started later, at 30.
        let job = [(3, 1, 30), (7, 3, 20)];
        assert_eq!(kept(&job, &HashSet::from([3])), HashSet::from([3]));
    }
}
