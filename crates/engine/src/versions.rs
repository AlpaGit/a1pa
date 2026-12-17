//! Safe updates of an install made by `tools/install.ps1`: the version in use stays at its one
//! path (the firewall's rule, the shortcut and the taskbar's pins keep pointing at it), the one
//! before it is kept beside, whole, in `previous`, and `trial` holds a mark per program of the
//! version just put in place, until that program has shown itself once on this machine.
//!
//! A program launched while its mark is there starts itself again, at the same path, on trial
//! (`A1PA_TRIAL` names the file the run writes once it showed itself), and watches. The run
//! writes that file a few seconds after its first real image (the window's first frame, the
//! terminal's first screen), and the launcher removes the mark: the trial has passed. A run that
//! ends before that with 0, or with `LEFT` (an end on purpose with a code: a terminal with no
//! terminal to draw on), stays on trial. Any other end before it, or a minute without an image
//! (the run is then stopped), is a failure: the version goes to a `failed-*` folder, the one in
//! `previous` takes its place (`rollback`, which holds whatever stops it midway), the marks go,
//! and the program is started again, now the version before, with the same arguments. Nothing
//! can loop: the failed version is no longer in place, and the one put back is not on trial.
//! Without a version before it, nothing moves: the program runs in this process, on its own
//! trial, and the mark stays until it shows itself. Outside such an install (a build run from
//! `target/`), none of this runs.
//!
//! The limit: the new binary is its own launcher. What runs before `watch` (reading the
//! arguments), a binary that cannot even load, and a fault in this very file are never rolled
//! back; `tools/install.ps1` checks each file it copies against the build, so a version is at
//! least whole.

mod rollback;
mod system;

use std::ffi::{OsStr, OsString};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

pub use system::own_exe;

use rollback::Rollback;

/// The file a run on trial writes once it showed itself (set by the launcher, for that run
/// only, and taken out of the environment at once: the CLIs it starts never see it).
const TRIAL: &str = "A1PA_TRIAL";
/// Set by the launcher on the version it put back: the interfaces say it once.
const PUT_BACK: &str = "A1PA_PUT_BACK";
/// The marks of the version in place, one per program not yet shown on this machine.
const TRIAL_DIR: &str = "trial";
/// The version before the one in place, whole.
const PREVIOUS: &str = "previous";
/// The exit code of a run on trial that ends on purpose, with a code other than 0, before
/// showing anything (a terminal with no terminal to draw on): not a failure, still on trial; the
/// launcher leaves with 1.
pub const LEFT: i32 = 161;
/// How long a run on trial may take to show itself (a window shows in half a second).
const PATIENCE: Duration = Duration::from_secs(60);
/// How long a run on trial keeps running after its first image before its trial passes: a
/// version that falls a second after it showed is not kept.
const SETTLE: Duration = Duration::from_secs(3);
/// How often the launcher looks whether the run on trial showed itself.
const POLL: Duration = Duration::from_millis(50);

/// What a program is: the window (left to run once it showed itself), or the terminal (waited
/// for to its end, which holds the console and gives its exit code).
#[derive(PartialEq, Eq, Debug)]
pub enum Front {
    Window,
    Terminal,
}

/// The file this run writes once it shows itself, if a launcher watches it on trial; set once,
/// by `begin`.
static ON_TRIAL: OnceLock<Option<PathBuf>> = OnceLock::new();
/// The mark this process removes once it shows itself when it is its own trial (nothing to come
/// back to, nobody watching).
static OWN_TRIAL: OnceLock<PathBuf> = OnceLock::new();
/// Whether this run is the version put back after a failed one.
static PUT_BACK_RUN: AtomicBool = AtomicBool::new(false);
/// Whether `started` ran already: its trial is passed once.
static STARTED: AtomicBool = AtomicBool::new(false);
/// The path this process started from, read first thing: the program's place in its install,
/// where a newer version is put (the file running may be renamed aside since).
static START: OnceLock<PathBuf> = OnceLock::new();

/// First thing in `main`: whether this run is on trial, or the version put back, the variables
/// taken out of the environment.
///
/// # Safety
///
/// Called before this process starts any thread: no other thread reads or writes the
/// environment meanwhile.
pub unsafe fn begin() {
    if let Ok(exe) = std::env::current_exe() {
        let _ = START.set(exe);
    }
    system::remember_exe();
    let trial = std::env::var_os(TRIAL).map(PathBuf::from);
    let put_back = std::env::var_os(PUT_BACK).is_some();
    // SAFETY: the caller starts no thread before this returns (this function's contract).
    unsafe {
        std::env::remove_var(TRIAL);
        std::env::remove_var(PUT_BACK);
    }
    // Only a file a launcher of this very program names: the run writes nothing anywhere else.
    let trial = trial.filter(|t| names_own_signal(t));
    PUT_BACK_RUN.store(put_back, Ordering::Relaxed);
    let _ = ON_TRIAL.set(trial);
}

/// Whether `file` is where a launcher of this program has its run on trial say it showed
/// itself: `<the program's folder>/trial/<its name>.<a number>`.
fn names_own_signal(file: &Path) -> bool {
    let Ok(exe) = std::env::current_exe() else {
        return false;
    };
    let (Some(dir), Some(stem)) = (exe.parent(), exe.file_stem()) else {
        return false;
    };
    let named = file.file_name().and_then(|n| n.to_str()).and_then(|n| {
        n.strip_prefix(stem.to_str()?)
            .and_then(|rest| rest.strip_prefix('.'))
    });
    file.parent() == Some(&dir.join(TRIAL_DIR))
        && named.is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
}

fn on_trial() -> Option<&'static Path> {
    ON_TRIAL.get().and_then(|t| t.as_deref())
}

/// The code to leave with for an end on purpose before anything shows (a second launch handing
/// over, a terminal that cannot be taken): 0 stays 0; another code is `LEFT` on trial, so that it
/// is not taken for a failure.
pub fn on_purpose(code: i32) -> i32 {
    match on_trial() {
        Some(_) if code != 0 => LEFT,
        _ => code,
    }
}

/// Whether the version before this one is kept beside the program in use (an install by
/// `tools/install.ps1`, which keeps it in `previous`): read on the disk, never on an interface's
/// thread. A build run from `target/` keeps none.
pub fn previous_kept() -> bool {
    // The program itself in `previous`, as the way back needs it (a folder alone is nothing).
    std::env::current_exe().ok().is_some_and(|exe| {
        exe.parent()
            .zip(exe.file_name())
            .is_some_and(|(dir, name)| dir.join(PREVIOUS).join(name).is_file())
    })
}

/// The path this process started from (`begin`): its program's place, holding a newer version
/// once one was put there.
pub fn start_path() -> Option<&'static Path> {
    START.get().map(PathBuf::as_path)
}

/// The file this process runs, opened when it started: it follows the file through a rename
/// (Windows; elsewhere none).
pub(crate) fn own_file() -> Option<&'static std::fs::File> {
    system::own_file()
}

/// Starts the program again from the path this process started from (a newer version, once one
/// is in place), with no arguments: the window. Called last, once this process let its data
/// folder go, so the new one hosts it. `front`: the new run may come to the front (the user
/// asked a moment ago).
pub fn relaunch(front: bool) -> io::Result<()> {
    let program = start_path().ok_or_else(|| io::Error::from(io::ErrorKind::NotFound))?;
    let child = std::process::Command::new(program)
        .stdin(std::process::Stdio::null())
        .spawn()?;
    system::after_spawn(front.then(|| child.id()));
    Ok(())
}

/// Whether this run is the version put back after one that did not start: said once.
pub fn put_back() -> bool {
    PUT_BACK_RUN.swap(false, Ordering::Relaxed)
}

/// What the interfaces say once the version before came back (a calm line, nothing to do).
pub fn put_back_said() -> &'static str {
    match crate::lang::current() {
        crate::lang::Lang::Fr => {
            "La version installée n'a pas démarré\u{a0}: a1pa est revenu à la précédente."
        }
        crate::lang::Lang::En => {
            "The version installed did not start: a1pa went back to the one before."
        }
    }
}

/// Called once this run showed its first real image, from any thread: a few seconds later, its
/// trial, if it is on one, has passed (a thread of its own waits; nothing when not on trial).
pub fn started() {
    let watched = on_trial().is_some() || OWN_TRIAL.get().is_some();
    if !watched || STARTED.swap(true, Ordering::Relaxed) {
        return;
    }
    let _ = std::thread::Builder::new()
        // Owned: the thread's name, once per process.
        .name("a1pa-trial".into())
        .spawn(|| {
            std::thread::sleep(SETTLE);
            system::errors_shown_again();
            if let Some(signal) = on_trial() {
                // The launcher removes the mark once it reads this file.
                if let Err(e) = rollback::again(|| std::fs::write(signal, b"")) {
                    tracing::warn!("versions: the trial could not say it passed: {e}");
                }
            } else if let Some(mark) = OWN_TRIAL.get() {
                pass(mark);
            }
        });
}

/// Removes a program's mark: its trial passed. The folder goes with its last mark.
fn pass(mark: &Path) {
    match rollback::again(|| std::fs::remove_file(mark)) {
        Ok(()) => {}
        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
        // The next launch is on trial again, and passes again: nothing worse.
        Err(e) => tracing::warn!("versions: the trial's mark was not removed: {e}"),
    }
    if let Some(dir) = mark.parent() {
        let _ = std::fs::remove_dir(dir);
    }
}

/// Before anything else that could fail (the logs are installed by `logs`, only when a line is
/// to be written): when this program is on trial in its install, watches its run on trial and
/// gives the hand back to the version before if it does not start; the exit code to leave with.
/// None: this process runs the program itself.
pub fn watch(front: Front, logs: &dyn Fn()) -> Option<i32> {
    if on_trial().is_some() {
        return None;
    }
    let exe = std::env::current_exe().ok()?;
    let dir = exe.parent()?;
    let name = exe.file_name()?;
    let say = Say::new(logs);
    match decide(dir, name, &say) {
        Decision::Run => None,
        Decision::OwnTrial(mark) => {
            // Nothing to come back to: this process is its own trial, and its mark goes once it
            // shows itself.
            let _ = OWN_TRIAL.set(mark);
            None
        }
        Decision::Watch => {
            // Owned: the arguments, passed on as they came, to each run.
            let args: Vec<OsString> = std::env::args_os().skip(1).collect();
            let mut spawn =
                |program: &Path, signal: Option<&Path>| -> io::Result<Box<dyn Running>> {
                    let mut cmd = std::process::Command::new(program);
                    cmd.args(&args);
                    match signal {
                        Some(signal) => cmd.env(TRIAL, signal),
                        None => cmd.env(PUT_BACK, "1"),
                    };
                    system::before_spawn(signal.is_some());
                    let child = cmd.spawn();
                    system::after_spawn(child.as_ref().ok().map(std::process::Child::id));
                    // Boxed: the launcher holds a process and a test's fake the same way.
                    Ok(Box::new(child?))
                };
            Some(run(dir, name, &front, &mut spawn, POLL, PATIENCE, &say))
        }
    }
}

/// The launcher's lines, written to the log once its logs are installed (on the first line).
struct Say<'a> {
    logs: &'a dyn Fn(),
    ready: std::cell::Cell<bool>,
}

impl<'a> Say<'a> {
    fn new(logs: &'a dyn Fn()) -> Self {
        Self {
            logs,
            ready: std::cell::Cell::new(false),
        }
    }

    fn line(&self, text: &str) {
        if !self.ready.replace(true) {
            // What installs the logs is the new version's code too: a fault there never keeps
            // the launcher from going on.
            let logs = self.logs;
            let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(logs));
        }
        crate::logs::warn_at_once(text);
    }
}

/// What a launch of `name` in `dir` does.
#[derive(Debug, PartialEq, Eq)]
enum Decision {
    /// Not on trial (or not an install): runs as itself.
    Run,
    /// On trial, with nothing to come back to: runs as itself, its mark (owned, kept for the
    /// process) removed once it shows itself.
    OwnTrial(PathBuf),
    /// On trial, the version before it kept: watched.
    Watch,
}

fn decide(dir: &Path, name: &OsStr, say: &Say<'_>) -> Decision {
    // A rollback cut short (the machine went down meanwhile) is finished first.
    if rollback::pending(dir) {
        match rollback::finish_pending(dir) {
            Ok(Some(failed)) => say.line(&format!(
                "versions: a rollback cut short was finished: the failed version is in {}",
                failed.display()
            )),
            Ok(None) => {}
            Err(e) => say.line(&format!(
                "versions: a rollback cut short is not finished: {e}"
            )),
        }
    }
    let mark = mark_of(dir, name);
    if !mark.is_file() {
        return Decision::Run;
    }
    // A folder this process cannot write in can neither say the trial passed nor take the
    // version before back: nothing is tried (a run would be stopped after a minute for nothing).
    let signal = signal_of(dir, name);
    let writable = std::fs::write(&signal, b"").is_ok() && std::fs::remove_file(&signal).is_ok();
    if !writable {
        return Decision::Run;
    }
    if !dir.join(PREVIOUS).join(name).is_file() {
        return Decision::OwnTrial(mark);
    }
    Decision::Watch
}

/// The mark of program `name` in the install at `dir`: its name without its extension.
pub(crate) fn mark_of(dir: &Path, name: &OsStr) -> PathBuf {
    let stem = Path::new(name).file_stem().unwrap_or(name);
    dir.join(TRIAL_DIR).join(stem)
}

/// The file this launcher's run on trial writes once it showed itself: the mark's name and this
/// process's number (two launchers at once never share it).
fn signal_of(dir: &Path, name: &OsStr) -> PathBuf {
    let mut signal = mark_of(dir, name).into_os_string();
    // Owned: the number's digits, a few bytes once per launch on trial.
    signal.push(format!(".{}", std::process::id()));
    PathBuf::from(signal)
}

/// A run, as the launcher sees it.
pub(crate) trait Running {
    /// Its exit code once it ended (1 for an end without one), None while it runs or when it
    /// cannot be asked.
    fn try_wait(&mut self) -> Option<i32>;
    /// Waits for its end: its exit code.
    fn wait(&mut self) -> i32;
    fn kill(&mut self);
}

impl Running for std::process::Child {
    fn try_wait(&mut self) -> Option<i32> {
        // A run that cannot be asked is asked again: the patience still ends it.
        std::process::Child::try_wait(self)
            .ok()
            .flatten()
            .map(|status| status.code().unwrap_or(1))
    }

    fn wait(&mut self) -> i32 {
        std::process::Child::wait(self).map_or(1, |s| s.code().unwrap_or(1))
    }

    fn kill(&mut self) {
        let _ = std::process::Child::kill(self);
        let _ = std::process::Child::wait(self);
    }
}

/// Starts the program at the given path, on trial with the file it writes once shown, or not.
type Spawn<'a> = dyn FnMut(&Path, Option<&Path>) -> io::Result<Box<dyn Running>> + 'a;

/// How a run on trial went.
#[derive(Debug, PartialEq, Eq)]
enum Trial {
    Shown,
    /// Its mark went while it ran, by another launch (the same program shown, or the version set
    /// aside): it is left to run, unwatched.
    Gone,
    /// Ended before showing anything, with this code.
    Ended(i32),
    /// Showed nothing in time: stopped.
    Silent,
}

/// Watches program `name` of the install at `dir` on trial, gives the hand back to the version
/// before it if it does not start; the exit code to leave with.
fn run(
    dir: &Path,
    name: &OsStr,
    front: &Front,
    spawn: &mut Spawn<'_>,
    poll: Duration,
    patience: Duration,
    say: &Say<'_>,
) -> i32 {
    let program = dir.join(name);
    let mark = mark_of(dir, name);
    let signal = signal_of(dir, name);
    let mut running = match spawn(&program, Some(&signal)) {
        Ok(r) => r,
        Err(e) => {
            // It cannot even be started (the version before is no better at it): said, and
            // still on trial.
            say.line(&format!(
                "versions: the version on trial did not start: {e}"
            ));
            return 1;
        }
    };
    let ended = |running: &mut dyn Running| match front {
        Front::Window => 0,
        Front::Terminal => running.wait(),
    };
    // Owned: the line's words, once per failed trial.
    let (why, code) = match watch_trial(&mut *running, &mark, &signal, poll, patience) {
        Trial::Shown => {
            let _ = rollback::again(|| std::fs::remove_file(&signal));
            pass(&mark);
            return ended(&mut *running);
        }
        Trial::Gone => return ended(&mut *running),
        Trial::Ended(0) => return 0,
        Trial::Ended(LEFT) => return 1,
        Trial::Ended(code) => (
            format!("ended with code {code} before its first image"),
            code,
        ),
        Trial::Silent => (format!("showed nothing in {} s", patience.as_secs()), 1),
    };
    match rollback::roll_back(dir, name) {
        Ok(Rollback::Done(failed)) => {
            let back = spawn(&program, None);
            say.line(&format!(
                "versions: the version in place {why}: set aside in {}, the one before it runs \
                 again",
                failed.display()
            ));
            match back {
                Ok(mut back) => ended(&mut *back),
                Err(e) => {
                    say.line(&format!(
                        "versions: the version put back did not start: {e}"
                    ));
                    1
                }
            }
        }
        // Another launch put the version before back meanwhile: it runs.
        Ok(Rollback::AlreadyBack) => match spawn(&program, None) {
            Ok(mut back) => ended(&mut *back),
            Err(_) => 1,
        },
        // Another launch of this program showed itself: the version works, this run did not.
        Ok(Rollback::Passed) => code,
        Err(e) => {
            say.line(&format!(
                "versions: the version in place {why}, and the one before it could not be put \
                 back: {e}"
            ));
            code
        }
    }
}

/// Waits until the run on trial shows itself, ends, or takes too long (then it is stopped).
fn watch_trial(
    running: &mut dyn Running,
    mark: &Path,
    signal: &Path,
    poll: Duration,
    patience: Duration,
) -> Trial {
    let began = Instant::now();
    loop {
        if signal.exists() {
            return Trial::Shown;
        }
        if let Some(code) = running.try_wait() {
            // It may have shown itself just before it ended.
            return match signal.exists() {
                true => Trial::Shown,
                false => Trial::Ended(code),
            };
        }
        if !mark.exists() {
            return Trial::Gone;
        }
        if began.elapsed() >= patience {
            running.kill();
            return Trial::Silent;
        }
        std::thread::sleep(poll);
    }
}

#[cfg(test)]
mod tests;
