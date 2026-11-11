//! What differs between platforms when running a CLI (AGENTS.md §10).

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use tokio::process::{Child, Command};

mod guard;
#[cfg(windows)]
mod tree;

pub(crate) use guard::guard;
pub use guard::{guard_process, release_process};

/// A child process with no console window of its own (Windows), killed with its call; on Unix
/// it leads a process group of its own, so whatever it starts can be killed with it.
pub(crate) fn command(program: &Path) -> Command {
    let mut cmd = Command::new(program);
    // The login shell's variables over a1pa's own (`set_login_env`), the PATH among them.
    cmd.envs(login_env().iter().map(|(k, v)| (k, v)));
    cmd.kill_on_drop(true);
    #[cfg(windows)]
    {
        // CREATE_NO_WINDOW: a GUI app's console children must not flash a window.
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    #[cfg(unix)]
    cmd.process_group(0);
    cmd
}

/// The variables of the user's login shell (macOS, Linux: `alpaa_engine::login_env`), set once:
/// laid over the environment a1pa was started with in every program it looks for and starts,
/// never written into a1pa's own environment (other threads read it, C libraries among them).
static LOGIN: OnceLock<Vec<(OsString, OsString)>> = OnceLock::new();

/// Sets the login shell's variables, once.
pub fn set_login_env(vars: Vec<(OsString, OsString)>) {
    let _ = LOGIN.set(vars);
}

/// The login shell's variables (none until set, and none on Windows).
pub fn login_env() -> &'static [(OsString, OsString)] {
    LOGIN.get().map_or(&[], Vec::as_slice)
}

/// Variable `name` as a program a1pa starts sees it: the login shell's, else a1pa's own.
pub fn env_var(name: &str) -> Option<OsString> {
    let login = login_env().iter().find(|(k, _)| k == name);
    // Copied: a value read out of the shared list, for the caller to keep.
    login
        .map(|(_, v)| v.clone())
        .or_else(|| std::env::var_os(name))
}

/// The environment a program a1pa starts gets: a1pa's own, the login shell's over it.
pub fn vars_os() -> Vec<(OsString, OsString)> {
    let login = login_env();
    // Allocated: the child's own copy, once per program started.
    let mut vars: Vec<(OsString, OsString)> = std::env::vars_os()
        .filter(|(k, _)| !login.iter().any(|(l, _)| l == k))
        .collect();
    // Copied: the child owns its environment.
    vars.extend(login.iter().cloned());
    vars
}

/// Kills the process group `pid` leads.
#[cfg(unix)]
async fn kill_group(pid: u32) {
    let mut kill = Command::new("kill");
    kill.args(["-s", "KILL", "--", &format!("-{pid}")])
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    if let Ok(mut k) = kill.spawn() {
        let _ = k.wait().await;
    }
}

/// Ends a CLI and whatever it started.
pub(crate) async fn kill(child: &mut Child) {
    #[cfg(windows)]
    if let Some(pid) = child.id() {
        // A look at the process list and a few calls: quick, but not on the runtime's threads.
        let _ = tokio::task::spawn_blocking(move || tree::kill(pid)).await;
    }
    #[cfg(unix)]
    if let Some(pid) = child.id() {
        kill_group(pid).await;
    }
    let _ = child.start_kill();
    let _ = child.wait().await;
}

/// A program the user named, as a shell would find it: a path as it is, else the first match
/// on the PATH. On Windows a name without extension is tried as an executable, then as the
/// script npm installs a Node CLI as (`gemini.cmd`), which the standard library starts through
/// the command interpreter with its arguments escaped.
pub fn program(name: &str) -> Option<PathBuf> {
    let name = name.trim();
    if name.is_empty() {
        return None;
    }
    let as_path = Path::new(name);
    if as_path.components().count() > 1 || as_path.is_absolute() {
        return as_path.is_file().then(|| as_path.to_path_buf());
    }
    let path = env_var("PATH")?;
    let tries: &[&str] = if cfg!(windows) && as_path.extension().is_none() {
        &["exe", "cmd", "bat"]
    } else {
        &[""]
    };
    std::env::split_paths(&path).find_map(|dir| {
        tries.iter().find_map(|ext| {
            let p = if ext.is_empty() {
                dir.join(name)
            } else {
                dir.join(format!("{name}.{ext}"))
            };
            p.is_file().then_some(p)
        })
    })
}

/// The executable `name` on the PATH.
fn on_path(name: &str) -> Option<PathBuf> {
    let path = env_var("PATH")?;
    // On Windows only a real executable: npm also leaves extensionless shell scripts there.
    let file = if cfg!(windows) {
        format!("{name}.exe")
    } else {
        name.to_string()
    };
    std::env::split_paths(&path)
        .map(|dir| dir.join(&file))
        .find(|p| p.is_file())
}

/// Where a CLI installed by npm keeps its native binary: npm's shim directory holds only a
/// script launching it through Node, which we neither need nor want between us and the CLI.
fn npm_native(name: &str) -> Option<PathBuf> {
    let path = env_var("PATH")?;
    let (os, arch) = (std::env::consts::OS, std::env::consts::ARCH);
    let (pkg_os, triple) = match (os, arch) {
        ("windows", "x86_64") => ("win32-x64", "x86_64-pc-windows-msvc"),
        ("windows", "aarch64") => ("win32-arm64", "aarch64-pc-windows-msvc"),
        ("macos", "x86_64") => ("darwin-x64", "x86_64-apple-darwin"),
        ("macos", "aarch64") => ("darwin-arm64", "aarch64-apple-darwin"),
        ("linux", "x86_64") => ("linux-x64", "x86_64-unknown-linux-musl"),
        ("linux", "aarch64") => ("linux-arm64", "aarch64-unknown-linux-musl"),
        _ => return None,
    };
    let exe = if cfg!(windows) {
        format!("{name}.exe")
    } else {
        name.to_string()
    };
    let platform = format!("{name}-{pkg_os}");
    std::env::split_paths(&path).find_map(|dir| {
        let shim = if cfg!(windows) {
            dir.join(format!("{name}.cmd"))
        } else {
            dir.join(name)
        };
        if !shim.exists() {
            return None;
        }
        let roots = [dir.join("node_modules"), dir.join("../lib/node_modules")];
        roots.iter().find_map(|root| {
            let pkg = root.join("@openai").join(name);
            [
                pkg.join("node_modules").join("@openai").join(&platform),
                root.join("@openai").join(&platform),
            ]
            .into_iter()
            .map(|p| p.join("vendor").join(triple).join("bin").join(&exe))
            .find(|p| p.is_file())
        })
    })
}

/// Where a native installer puts a CLI (Claude Code's: `~/.local/bin`): found there even
/// before the app sees the PATH the installer changed (the app's PATH is the one it started
/// with, and the login shell's read once at start).
fn installed_native(name: &str) -> Option<PathBuf> {
    // The file's name and its path, built once per lookup (a CLI is looked up when it starts).
    let file = if cfg!(windows) {
        format!("{name}.exe")
    } else {
        name.to_string()
    };
    let p = std::env::home_dir()?.join(".local").join("bin").join(file);
    p.is_file().then_some(p)
}

/// A CLI's executable: the one configured, else the native one named `name` found on the PATH,
/// where its native installer puts it, or under npm's shim. A configured bare name is looked up
/// the same way (never npm's script); a configured path must be a file. A configured one that
/// is not found is not replaced by another: None.
pub(crate) fn resolve(configured: Option<&Path>, name: &str) -> Option<PathBuf> {
    let name = match configured {
        Some(p) if p.components().count() == 1 && !p.is_absolute() => p.to_str()?,
        Some(p) => return p.is_file().then(|| p.to_path_buf()),
        None => name,
    };
    on_path(name)
        .or_else(|| installed_native(name))
        .or_else(|| npm_native(name))
}
