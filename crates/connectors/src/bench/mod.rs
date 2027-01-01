//! A private application desktop. Only windows on a conversation's own desktop are reachable;
//! no foreground switch or global input is involved. Other platforms report no implementation.

use std::io;
use std::path::Path;
use std::path::PathBuf;
use std::sync::OnceLock;

use serde::{Deserialize, Serialize};

#[cfg(windows)]
mod windows;
#[cfg(all(windows, test))]
pub(crate) use windows::tied;

/// The process entry point used to set STARTUPINFO.lpDesktop with stable Rust.
pub const ARG: &str = "--a1pa-bench-launch";

// A launcher is registered by the window/terminal binary, which implement ARG. Library hosts
// and unit-test binaries have no such entry point and keep their normal process launch.
static LAUNCHER: OnceLock<fn() -> io::Result<PathBuf>> = OnceLock::new();

pub fn serve(exe: fn() -> io::Result<PathBuf>) {
    let _ = LAUNCHER.set(exe);
}

pub fn configured() -> bool {
    available() && LAUNCHER.get().is_some()
}

/// The private desktop's name, made if need be: where a program that outlives the app shows its
/// windows. None where agents' programs have no such desktop.
pub fn desktop() -> Option<String> {
    #[cfg(windows)]
    if configured() {
        return windows::named()
            .inspect_err(|e| tracing::warn!("the bench's desktop could not be made: {e}"))
            .ok();
    }
    None
}

/// The desktop an earlier run of the app made, where a program it left still shows its windows,
/// is this one's too, unless it has made its own already.
pub fn adopt(desktop: &str) {
    #[cfg(windows)]
    windows::adopt(desktop);
    #[cfg(not(windows))]
    let _ = desktop;
}

/// Owned at the interface boundary: text survives its callback and reaches the engine runtime.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum Command {
    List,
    Capture { window: u64 },
    Click { window: u64, x: u32, y: u32 },
    Text { window: u64, text: String },
    Key { window: u64, key: String },
    Close { window: u64 },
}

/// Copied for an interface snapshot, independently of the operating system's enumeration.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Window {
    pub id: u64,
    pub title: String,
    pub width: u32,
    pub height: u32,
    /// A modal dialog, or an owner disabled while one of its dialogs is open.
    pub waiting: bool,
}

/// A captured image owned by its caller; never written to disk by the bench.
pub struct Frame {
    pub window: u64,
    pub width: u32,
    pub height: u32,
    pub png: Vec<u8>,
}

pub const fn available() -> bool {
    cfg!(windows)
}

/// Reads the already-existing private desktop, without launching or capturing anything.
/// Call off the UI thread; an inventory error is distinct from a confirmed empty desktop.
pub fn has_windows() -> io::Result<bool> {
    #[cfg(windows)]
    return windows::has_windows();
    #[cfg(not(windows))]
    Ok(false)
}

#[cfg(windows)]
pub(crate) use windows::Started;

/// Starts `program` apart from the app (`platform::hold`), on the private desktop `desktop`, if any.
#[cfg(windows)]
pub(crate) fn start_apart(
    program: &Path,
    args: &[&str],
    dir: &Path,
    desktop: Option<&str>,
) -> io::Result<Started> {
    windows::start_apart(program, args, dir, desktop)
}

#[cfg(windows)]
pub(crate) fn windowed(found: &mut std::collections::HashSet<u32>) -> io::Result<()> {
    windows::windowed(found)
}

/// Prepares only agent calls. Login and discovery keep using their normal command builder.
pub(crate) fn command(
    program: &Path,
    ask: &alpaa_core::Ask,
) -> io::Result<tokio::process::Command> {
    #[cfg(windows)]
    if let Some(host) = &ask.tools
        && configured()
        && !host.apps_on_desktop()
        && let Some(work) = host.work()
        && let Some((_, id)) = work.conversation_env()
    {
        return prepare(program, id);
    }
    #[cfg(not(windows))]
    let _ = ask;
    Ok(crate::platform::command(program))
}

/// A program explicitly launched for an existing conversation's bench. The caller sets its
/// arguments and pipes and guards the returned child as it does any other owned process.
pub fn prepare(program: &Path, owner: &str) -> io::Result<tokio::process::Command> {
    #[cfg(windows)]
    return windows::command(program, owner);
    #[cfg(not(windows))]
    {
        let _ = (program, owner);
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "No application bench on this platform.",
        ))
    }
}

/// The helper's entire lifetime: start the requested CLI with its inherited pipes and wait.
pub fn launch() -> i32 {
    #[cfg(windows)]
    return windows::launch();
    #[cfg(not(windows))]
    1
}

/// Windows currently verified: classic Win32, GPUI and Electron through PrintWindow. A GPU-only
/// surface may capture blank; that does not prove its rendering correct.
pub fn windows(owner: &str) -> io::Result<Vec<Window>> {
    #[cfg(windows)]
    return windows::list(owner);
    #[cfg(not(windows))]
    {
        let _ = owner;
        Ok(Vec::new())
    }
}

pub fn capture(owner: &str, window: u64) -> io::Result<Frame> {
    #[cfg(windows)]
    return windows::capture(owner, window);
    #[cfg(not(windows))]
    {
        let _ = (owner, window);
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "No application bench on this platform.",
        ))
    }
}

pub fn act(owner: &str, command: &Command) -> io::Result<()> {
    #[cfg(windows)]
    return windows::act(owner, command);
    #[cfg(not(windows))]
    {
        let _ = (owner, command);
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "No application bench on this platform.",
        ))
    }
}
