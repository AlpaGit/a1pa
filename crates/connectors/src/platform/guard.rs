//! What a CLI starts dies with the app: if the app is killed, crashes or is ended from the task
//! manager, nothing it started keeps running (a CLI, the shell commands and servers it launched).
//! A call that ends leaves what its CLI started running (a dev server the user asked for): only
//! the app's end takes it.
//!
//! On Windows every CLI goes into one job object of the app's, which kills every process still
//! in it once its last handle closes: when the system closes the app's handles, however the app
//! ends. A watchdog, a1pa's own binary started beside it (`serve`, `watchdog`), holds the job's
//! other handle: once the app has ended, it ends what has no window, takes the job's kill away,
//! and exits, so that a browser or an editor an agent's command opened outlives the app
//! (`spare`); a watchdog that cannot run, or dies too, leaves the job to kill everything as
//! before. That job lets nothing break away: Git Bash (MSYS2) starts each command with
//! `CREATE_BREAKAWAY_FROM_JOB` whenever its job allows it, so a job that allowed breakaway let
//! every command of Claude Code's shell out (seen live: a `sleep` outlived the app). Each CLI also
//! gets a job of its own, nested in the app's, with no limits: a stop ends what is in it but
//! what shows a window, even what Git Bash left with no live parent (its `exec` starts the program
//! from a forked shell that exits at once, so a walk of the process tree never reaches it).
//! Elsewhere, one watchdog shell, in a group of its own, is told each CLI's process group and
//! reads a pipe only the app writes to: the pipe closes when the app ends, and the watchdog then
//! kills every group it was told.

use std::sync::{Mutex, OnceLock};

use tokio::process::Child;

/// The first argument that makes a1pa's binary the watchdog of its CLIs (Windows).
pub const ARG: &str = "--a1pa-guard";

/// How the watchdog starts: set by a binary that serves it (`serve`); unset (tests, other
/// binaries), no watchdog runs and the job kills everything when the app ends.
#[cfg(windows)]
type Starts = Box<dyn Fn() -> Option<std::process::Command> + Send + Sync>;
#[cfg(windows)]
static WATCHDOG: OnceLock<Starts> = OnceLock::new();

/// Called early by a binary that runs `watchdog` when started with `ARG`, with where that binary
/// is now (an install may have renamed it aside): the CLIs it starts get a watchdog (Windows).
pub fn serve(exe: fn() -> std::io::Result<std::path::PathBuf>) {
    // Boxed: set once per process, how the watchdog starts; the command is built when it does.
    #[cfg(windows)]
    let _ = WATCHDOG.set(Box::new(move || {
        let mut cmd = std::process::Command::new(exe().ok()?);
        cmd.arg(ARG);
        Some(cmd)
    }));
    #[cfg(not(windows))]
    let _ = exe;
}

/// Runs the watchdog (`ARG`): reads the app's job and the app itself from the app, waits for the
/// app to end, then ends what has no window in the job and lets the rest run. Elsewhere than on
/// Windows, nothing to do. Its exit code says how it went (`imp::watch`), for the tests: no one
/// else reads it.
pub fn watchdog() -> i32 {
    #[cfg(windows)]
    return imp::watch();
    #[cfg(not(windows))]
    0
}

/// Puts `child`'s tree under the app's guard: call it right after the spawn, before the CLI
/// starts anything (a child it starts in between is not caught). A guard that cannot be set up
/// (a system refusing jobs, no shell) only logs: the CLI still runs, killed with its call as
/// before.
pub(crate) fn guard(child: &Child) {
    guard_for(child, None);
}

/// The same for a CLI working for a conversation (`Work::conversation`): what it starts is told
/// as that conversation's (`machine`), for the user only.
pub(crate) fn guard_for(child: &Child, conversation: Option<&str>) {
    #[cfg(windows)]
    let process = child.raw_handle();
    #[cfg(unix)]
    let process = child.id();
    add(process, conversation);
}

/// The same for a process the app starts with the standard library (dictation's worker, which
/// leads a process group of its own on Unix): it dies with the app, however the app ends.
pub fn guard_process(child: &std::process::Child) {
    guard_process_for(child, None);
}

/// An owned runtime of a conversation: its processes are also attributed in the process page.
pub fn guard_process_for(child: &std::process::Child, conversation: Option<&str>) {
    #[cfg(windows)]
    let process = Some(std::os::windows::io::AsRawHandle::as_raw_handle(child));
    #[cfg(unix)]
    let process = Some(child.id());
    add(process, conversation);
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

/// Ends at once everything the guarded process `pid` started (Windows): the job of its own,
/// whatever its tree looks like, and though it has exited first (a stop that closes its input,
/// which it exits on). `pid` is the caller's live child: never reused meanwhile.
#[cfg(windows)]
pub(super) fn end(pid: u32) {
    let Some(guard) = GUARD.get().and_then(Option::as_ref) else {
        return;
    };
    // Taken under the lock, ended outside it: another CLI enters the job meanwhile.
    let call = guard.lock().unwrap_or_else(|p| p.into_inner()).take(pid);
    if let Some(call) = call {
        call.end();
        // Windowed survivors still belong to this conversation, including after their CLI
        // exited. Return their job to the inventory, not an empty job's handles.
        with(|guard| guard.keep_survivors(call));
    }
}

/// Puts process groups a CLI's commands started in sessions of their own under the guard
/// (elsewhere than on Windows, where the job holds them already): once their CLI is gone, they
/// are in no group the guard knows.
/// They are the conversation's whose CLI (`cli`, the group it leads) started them.
#[cfg(unix)]
pub(super) fn adopt(cli: u32, groups: &[u32]) {
    let of = GUARD.get().and_then(Option::as_ref).and_then(|g| {
        g.lock()
            .unwrap_or_else(|p| p.into_inner())
            .conversation_of(cli)
    });
    for &group in groups {
        add(Some(group), of.as_deref());
    }
}

/// An external runtime promises to stop its adopted groups on Stop, even if a shell exits
/// before its commands. Its caller serializes adoption and Stop with the owned child handle.
#[cfg(unix)]
pub(super) fn adopt_owned(parent: u32, group: u32) {
    adopt(parent, &[group]);
    with(|guard| guard.own(parent, group));
}

#[cfg(unix)]
pub(super) fn end_owned(parent: u32) {
    if let Some(groups) = with(|guard| guard.take_owned(parent)) {
        for group in groups {
            super::unix_tree::end_now(group);
        }
    }
}

/// Runs `f` on the guard, under its lock; None: no guard was set up (nothing guarded yet).
pub(super) fn with<T>(f: impl FnOnce(&mut imp::Guard) -> T) -> Option<T> {
    let guard = GUARD.get().and_then(Option::as_ref)?;
    Some(f(&mut guard.lock().unwrap_or_else(|p| p.into_inner())))
}

/// Whether `process` is one of those the guarded process `cli` started (Windows): in its job of
/// its own, else, when it has none, in the app's job. No guard: never.
#[cfg(windows)]
pub(super) fn started_by(cli: Option<u32>, process: RawHandle) -> bool {
    let Some(guard) = GUARD.get().and_then(Option::as_ref) else {
        return false;
    };
    let guard = guard.lock().unwrap_or_else(|p| p.into_inner());
    guard.started_by(cli, process)
}

/// The app's guard: set up at the first process guarded.
static GUARD: OnceLock<Option<Mutex<imp::Guard>>> = OnceLock::new();

// Only owners whose OS attribution failed. Keep the failure visible for this run: a later
// successful call cannot establish ownership of an earlier call's orphaned windows.
#[cfg(windows)]
static UNATTRIBUTED: Mutex<Vec<String>> = Mutex::new(Vec::new());

#[cfg(windows)]
fn missed(owner: Option<&str>) {
    if let Some(owner) = owner {
        let mut missed = UNATTRIBUTED.lock().unwrap_or_else(|p| p.into_inner());
        if !missed.iter().any(|id| id == owner) {
            // Owned diagnostic id only, never a process handle or a desktop per conversation.
            missed.push(owner.to_owned());
        }
    }
}

#[cfg(windows)]
pub(crate) use imp::BenchProcesses;
#[cfg(windows)]
pub use imp::Hold;
#[cfg(windows)]
pub(super) use imp::Job;
#[cfg(windows)]
pub(crate) use imp::tie;

/// The background commands (`hold`) whose windows show on the bench: their conversation and
/// their job's name. They are in no job of the app's.
#[cfg(windows)]
static HELD: Mutex<Vec<(String, String)>> = Mutex::new(Vec::new());

/// The windows of the background command held as `name` are conversation `owner`'s on the bench.
pub fn bench_held(owner: &str, name: &str) {
    #[cfg(windows)]
    {
        let mut held = HELD.lock().unwrap_or_else(|p| p.into_inner());
        held.retain(|(_, n)| n != name);
        // Owned: kept as long as the command runs, two short names.
        held.push((owner.to_owned(), name.to_owned()));
    }
    #[cfg(not(windows))]
    let _ = (owner, name);
}

/// Whether the windows of the one held as `name` are conversation `owner`'s there. Elsewhere than
/// on Windows there is no bench: always.
pub fn bench_holds(owner: &str, name: &str) -> bool {
    #[cfg(windows)]
    return HELD
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .iter()
        .any(|(o, n)| o == owner && n == name);
    #[cfg(not(windows))]
    {
        let _ = (owner, name);
        true
    }
}

/// The background command held as `name` ended, and the windows it left closed.
pub fn bench_let_go(name: &str) {
    #[cfg(windows)]
    HELD.lock()
        .unwrap_or_else(|p| p.into_inner())
        .retain(|(_, n)| n != name);
    #[cfg(not(windows))]
    let _ = name;
}

#[cfg(windows)]
pub(crate) fn bench_processes(owner: &str) -> std::io::Result<BenchProcesses> {
    if UNATTRIBUTED
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .iter()
        .any(|id| id == owner)
    {
        return Err(std::io::Error::other(
            "Windows could not attribute this conversation's application processes. Its bench windows cannot be listed.",
        ));
    }
    let mut found = with(|guard| {
        guard.prune_empty();
        guard.processes_for(owner)
    })
    .unwrap_or_else(|| Ok(BenchProcesses::default()))?;
    let held = HELD.lock().unwrap_or_else(|p| p.into_inner());
    for (_, name) in held.iter().filter(|(o, _)| o == owner) {
        if let Some(job) = Job::open(name) {
            found.add(&job)?;
        }
    }
    Ok(found)
}

/// A process to guard: its handle on Windows, the group it leads elsewhere. None: it has
/// already exited.
#[cfg(windows)]
type Process = Option<RawHandle>;
#[cfg(windows)]
type RawHandle = std::os::windows::io::RawHandle;
#[cfg(unix)]
type Process = Option<u32>;

fn add(process: Process, conversation: Option<&str>) {
    let Some(guard) = GUARD.get_or_init(|| {
        imp::Guard::new()
            .inspect_err(|e| tracing::debug!("the CLIs' guard could not be set up: {e}"))
            .ok()
            .map(Mutex::new)
    }) else {
        #[cfg(windows)]
        missed(conversation);
        return;
    };
    let mut guard = guard.lock().unwrap_or_else(|p| p.into_inner());
    if let Err(e) = guard.add(process, conversation) {
        tracing::debug!("a process tree could not be guarded: {e}");
        #[cfg(windows)]
        missed(conversation);
    }
}

#[cfg(windows)]
mod win;
#[cfg(windows)]
use win as imp;

#[cfg(unix)]
mod unix;
#[cfg(unix)]
use unix as imp;

#[cfg(test)]
pub(in crate::platform) mod tests;
#[cfg(all(test, windows))]
mod windows;
