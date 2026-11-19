//! The environment of the user's login shell, on macOS and Linux (point 12 of the third list of
//! reprises). Started from the Dock, the Finder or a desktop launcher, an app gets a thin
//! environment, and a `claude` or `codex` installed by nvm, asdf or mise seems missing. Once, at
//! start, off the interface's thread and without holding its first frame, a1pa runs the user's
//! shell as a login shell (`$SHELL -i -l -c`, then `-l -c` when that gives nothing), which starts
//! a1pa again to print the environment it sees between two marks (`ARG`, `print`), 30 s at most
//! in all. Its variables are laid over a1pa's own in every program a1pa looks for and starts
//! (`alpaa_connectors::set_login_env`, `alpaa_git::set_env`), never written into a1pa's own
//! environment, which other threads and C libraries read; what reads the connectors (their
//! checks, their calls) waits for them (`ready`), never past the shell's time. A failure keeps
//! the environment a1pa was started with, and says why in the log. Not on Windows, not when a1pa
//! starts from a terminal (whose environment is the shell's), nor in a capture or a script.

// The shell is read on macOS and Linux alone; its rules are tested on every platform.
#![cfg_attr(not(unix), allow(dead_code))]

#[cfg(unix)]
mod unix;

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use alpaa_core::{Ask, BoxFuture, Caps, End, Event, Mode, Provider};
use tokio::sync::Notify;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender};
use tokio_util::sync::CancellationToken;

/// The argument a1pa is started with, by the login shell, to print the environment it sees.
pub const ARG: &str = "--a1pa-env";

/// The marks around the environment in what the shell prints: its startup files may print
/// anything before or after them (a greeting, a version line).
const START: &[u8] = b"\n__A1PA_LOGIN_ENV_START__\n";
const END: &[u8] = b"\n__A1PA_LOGIN_ENV_END__\n";

/// The whole time the shell gets, both tries.
pub(crate) const LIMIT: Duration = Duration::from_secs(30);
/// What the interactive try gets of it: the plain login shell keeps the rest.
pub(crate) const FIRST: Duration = Duration::from_secs(20);
/// Past the shell's whole time, what waits for it goes on whatever happened to the read.
const PATIENCE: Duration = Duration::from_secs(32);

/// Variables that describe the shell a1pa was printed from, not the user's setup: never taken.
const SHELLS_OWN: [&str; 8] = [
    "_", "PWD", "OLDPWD", "SHLVL", "TERM", "COLUMNS", "LINES", "GPG_TTY",
];
/// The desktop session's: kept as the launcher gave them when a1pa has them.
const SESSION: [&str; 7] = [
    "DISPLAY",
    "WAYLAND_DISPLAY",
    "XDG_RUNTIME_DIR",
    "DBUS_SESSION_BUS_ADDRESS",
    "XAUTHORITY",
    "XDG_ACTIVATION_TOKEN",
    "DESKTOP_STARTUP_ID",
];

/// The login shell is being read since this instant (None: not, or done): what reads the
/// connectors waits for it, `PATIENCE` at most.
static PENDING: AtomicBool = AtomicBool::new(false);
static SINCE: std::sync::Mutex<Option<Instant>> = std::sync::Mutex::new(None);
static DONE: Notify = Notify::const_new();

/// Prints a1pa's environment between the marks, for the login shell that started it (`ARG`): the
/// variables whose name and value are text (others are left as a1pa has them). 0: printed.
pub fn print() -> i32 {
    match write(&mut std::io::stdout().lock()) {
        Ok(()) => 0,
        Err(_) => 1,
    }
}

/// The environment between the marks, into `out`.
fn write(out: &mut impl std::io::Write) -> std::io::Result<()> {
    // Allocated: the environment, once, in a short-lived process (sorted for a stable print).
    let vars: BTreeMap<String, String> = std::env::vars_os()
        .filter_map(|(k, v)| Some((k.into_string().ok()?, v.into_string().ok()?)))
        .collect();
    out.write_all(START)?;
    serde_json::to_writer(&mut *out, &vars)?;
    out.write_all(END)?;
    out.flush()
}

/// Whether a1pa reads the login shell's environment: on macOS and Linux, started outside a
/// terminal (the Dock, the Finder, a launcher), where the environment is a thin one.
pub fn wanted() -> bool {
    use std::io::IsTerminal;
    cfg!(unix) && !std::io::stdout().is_terminal() && !std::io::stdin().is_terminal()
}

/// Starts reading the login shell's environment, on a thread of its own: what reads the
/// connectors waits for it from now on (`ready`).
pub fn load() {
    #[cfg(unix)]
    {
        if let Ok(mut since) = SINCE.lock() {
            *since = Some(Instant::now());
        }
        PENDING.store(true, Ordering::SeqCst);
        unix::load();
    }
}

/// The read is over, however it ended: what waits goes on.
fn done() {
    PENDING.store(false, Ordering::SeqCst);
    DONE.notify_waiters();
}

/// Waits until the login shell's environment is set (`load`), at once when none is read, and
/// never longer than the shell's whole time and a little more, whatever happened to the read.
pub async fn ready() {
    loop {
        // Made before the flag is read: an end told in between still wakes it.
        let done = DONE.notified();
        if !PENDING.load(Ordering::SeqCst) {
            return;
        }
        let since = SINCE
            .lock()
            .ok()
            .and_then(|s| *s)
            .unwrap_or_else(Instant::now);
        let left = PATIENCE.saturating_sub(since.elapsed());
        if left.is_zero() {
            return;
        }
        if tokio::time::timeout(left, done).await.is_err() {
            tracing::warn!(
                "login shell: still read after {} s, not waited on",
                PATIENCE.as_secs()
            );
            return;
        }
    }
}

/// Whether the login shell's environment is still being read.
pub(crate) fn pending() -> bool {
    PENDING.load(Ordering::SeqCst)
}

/// A provider built while the login shell is read: its calls wait for the environment (`ready`),
/// so a turn sent meanwhile finds the user's programs. Stop still ends one at once.
pub(crate) struct Gated(pub(crate) Arc<dyn Provider>);

impl Provider for Gated {
    fn caps(&self, model: &str) -> Caps {
        self.0.caps(model)
    }

    fn modes(&self, model: &str) -> &'static [Mode] {
        self.0.modes(model)
    }

    fn sessions(&self) -> bool {
        self.0.sessions()
    }

    fn call(
        &self,
        ask: Ask,
        events: UnboundedSender<Event>,
        inbox: UnboundedReceiver<alpaa_core::Input>,
        stop: CancellationToken,
    ) -> BoxFuture<'static, End> {
        // Shared: the call outlives this borrow, on the engine's runtime.
        let inner = Arc::clone(&self.0);
        // Boxed: the trait's future, as every provider's.
        Box::pin(async move {
            tokio::select! {
                () = ready() => {}
                () = stop.cancelled() => {}
            }
            inner.call(ask, events, inbox, stop).await
        })
    }

    fn call_waited(
        &self,
        ask: Ask,
        events: UnboundedSender<Event>,
        inbox: UnboundedReceiver<alpaa_core::Input>,
        stop: CancellationToken,
    ) -> BoxFuture<'static, End> {
        // Shared across the async environment wait; borrowing cannot outlive this wrapper.
        let inner = Arc::clone(&self.0);
        // Boxed for the provider trait; do not create the call until the environment is ready.
        Box::pin(async move {
            tokio::select! {
                () = ready() => {}
                () = stop.cancelled() => {}
            }
            inner.call_waited(ask, events, inbox, stop).await
        })
    }

    fn call_promotable(
        &self,
        ask: Ask,
        events: UnboundedSender<Event>,
        inbox: UnboundedReceiver<alpaa_core::Input>,
        stop: CancellationToken,
        admission: alpaa_core::Admission,
    ) -> BoxFuture<'static, End> {
        // Shared connector survives the environment wait without losing the live priority.
        let inner = Arc::clone(&self.0);
        // Boxed for the provider trait; environment readiness still precedes process launch.
        Box::pin(async move {
            tokio::select! {
                () = ready() => {}
                () = stop.cancelled() => {}
            }
            inner
                .call_promotable(ask, events, inbox, stop, admission)
                .await
        })
    }

    fn room(&self) -> bool {
        self.0.room()
    }
}

/// Why a try gave no environment.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Failed {
    /// The shell could not start (its words).
    Start(String),
    /// Still running at its limit: stopped, with what it started.
    Late,
    /// It ended without the marks (its exit code, if any): an error in its startup files (127:
    /// a1pa itself did not run), or a shell that takes these flags otherwise.
    Unread(Option<i32>),
}

impl std::fmt::Display for Failed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Failed::Start(why) => write!(f, "did not start ({why})"),
            Failed::Late => write!(f, "was still running at its limit"),
            Failed::Unread(Some(code)) => write!(f, "printed no environment (exit {code})"),
            Failed::Unread(None) => write!(f, "printed no environment"),
        }
    }
}

/// What a try gave: what it printed, and how it ended (its code; None: stopped once read, or
/// by a signal).
pub(crate) type Printed = Result<(Vec<u8>, Option<i32>), Failed>;

/// The environment the login shell gives: `run` makes a try (interactive or not, the time it
/// gets); the interactive one first, then a plain login shell with the time left of `LIMIT`.
/// `clock` tells the time. Err: both reasons, the first try's then the second's.
pub(crate) fn capture(
    clock: &dyn Fn() -> Instant,
    run: &mut dyn FnMut(bool, Duration) -> Printed,
) -> Result<BTreeMap<String, String>, (Failed, Option<Failed>)> {
    let began = clock();
    let first = match run(true, FIRST).and_then(read_printed) {
        Ok(vars) => return Ok(vars),
        Err(why) => why,
    };
    let left = LIMIT.saturating_sub(clock().saturating_duration_since(began));
    if left.is_zero() {
        return Err((first, None));
    }
    run(false, left)
        .and_then(read_printed)
        .map_err(|second| (first, Some(second)))
}

fn read_printed((out, code): (Vec<u8>, Option<i32>)) -> Result<BTreeMap<String, String>, Failed> {
    read(&out).ok_or(Failed::Unread(code))
}

/// The environment between the last start mark and the end mark after it, in what the shell
/// printed. None: no marks, or not an environment between them.
pub(crate) fn read(out: &[u8]) -> Option<BTreeMap<String, String>> {
    let at = out.windows(START.len()).rposition(|w| w == START)? + START.len();
    let rest = &out[at..];
    let end = rest.windows(END.len()).position(|w| w == END)?;
    // Allocated: the variables, once, handed on as they are.
    serde_json::from_slice(&rest[..end]).ok()
}

/// Whether what the shell printed so far holds a whole environment (a start mark, then an end
/// mark): read at once, without waiting on what its startup files left running.
pub(crate) fn whole(out: &[u8]) -> bool {
    out.windows(START.len())
        .rposition(|w| w == START)
        .is_some_and(|at| out[at..].windows(END.len()).any(|w| w == END))
}

/// The variables of `vars` to lay over a1pa's own (`current`): those it lacks or has otherwise,
/// past those that describe the shell (`SHELLS_OWN`), the desktop session's that a1pa has
/// already (`SESSION`), and any a program could not take (an empty name, `=`, a zero byte). The
/// login PATH comes first, then what a1pa's own adds that it lacks (a launcher's own folders).
pub(crate) fn changes(
    vars: BTreeMap<String, String>,
    current: impl Fn(&str) -> Option<OsString>,
) -> Vec<(OsString, OsString)> {
    // Allocated: the few variables to lay over, kept for the process.
    let mut out: Vec<(OsString, OsString)> = Vec::new();
    for (k, v) in vars {
        let unfit = k.is_empty() || k.contains(['=', '\0']) || v.contains('\0');
        let now = current(&k);
        let kept =
            SHELLS_OWN.contains(&k.as_str()) || (SESSION.contains(&k.as_str()) && now.is_some());
        if unfit || kept {
            continue;
        }
        let v = match (k.as_str(), &now) {
            ("PATH", Some(own)) => merged_path(&v, own),
            _ => OsString::from(v),
        };
        if now.as_ref() != Some(&v) {
            out.push((OsString::from(k), v));
        }
    }
    out
}

/// The login shell's PATH, then the folders of a1pa's own that it lacks.
fn merged_path(login: &str, own: &OsString) -> OsString {
    let mut dirs: Vec<std::path::PathBuf> = std::env::split_paths(login).collect();
    for dir in std::env::split_paths(own) {
        if !dirs.contains(&dir) {
            dirs.push(dir);
        }
    }
    // A folder with the separator in its name cannot be in a PATH: the login one is kept then.
    std::env::join_paths(dirs).unwrap_or_else(|_| OsString::from(login))
}

#[cfg(test)]
mod tests;
