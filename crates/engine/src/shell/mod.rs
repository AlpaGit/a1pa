//! The shell coding agents run their commands in, on Windows (docs/CONNECTORS.md §6.10): Bash
//! by default, always; PowerShell only if the user picks it (`Config::agent_shell`).
//!
//! With Bash, Claude Code gets Git Bash alone (its PowerShell tool off) and a hook that repairs
//! its long commands (`hook`); without Git Bash on the machine, a1pa installs its own copy
//! (`own_git`), and Claude Code takes PowerShell on its own meanwhile: nothing waits. Codex knows
//! no shell but PowerShell on Windows: the setting does not reach it (its line in the settings
//! says so).

pub mod said;

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use alpaa_connectors::CliShell as Shell;

use crate::config::AgentShell;

/// The user picked PowerShell: set from the settings before the connectors are built.
static POWERSHELL: AtomicBool = AtomicBool::new(false);
/// Git Bash as last looked for (`look`): connectors are built from it, never by looking on
/// the spot (a settings change comes from the UI thread).
static BASH: parking_lot::Mutex<Option<PathBuf>> = parking_lot::Mutex::new(None);

/// Looks for Git Bash again (at the start, when the setting changes, once a1pa's own copy is
/// in place): true if it changed. Where git is on no PATH, the git panel runs the Git for
/// Windows found here (`alpaa_git::set_program`).
pub(crate) fn look(data: &Path) -> bool {
    let (users, git_on_path) = if cfg!(windows) {
        users_git_bash_and_path(&crate::own_git::home(data))
    } else {
        (None, false)
    };
    look_with(data, users, git_on_path)
}

/// Same as `look`, reusing an earlier `users_git_bash_and_path` scan so startup walks `PATH` once.
pub(crate) fn look_with(data: &Path, users: Option<PathBuf>, git_on_path: bool) -> bool {
    let found = if cfg!(windows) {
        users.or_else(|| {
            let own = crate::own_git::home(data).join("bin").join("bash.exe");
            own.is_file().then_some(own)
        })
    } else {
        None
    };
    if cfg!(windows) {
        alpaa_git::set_program(git_beside(found.as_deref(), git_on_path));
    }
    let mut known = BASH.lock();
    let changed = *known != found;
    *known = found;
    changed
}

/// Git Bash as last looked for: what the CLI connectors are built with (`for_cli`), and what the
/// engine tells the settings (`own_git::GitBash`).
pub fn found() -> Option<PathBuf> {
    // Copied: a path, read out of the lock.
    BASH.lock().clone()
}

pub(crate) fn set_choice(choice: AgentShell) {
    POWERSHELL.store(choice == AgentShell::PowerShell, Ordering::Relaxed);
}

/// The shell a CLI account's coding agent gets, from the settings and what the machine has.
/// Outside Windows: the CLI's own.
pub fn for_cli() -> Shell {
    if !cfg!(windows) {
        return Shell::default();
    }
    if POWERSHELL.load(Ordering::Relaxed) {
        return Shell {
            powershell: true,
            ..Shell::default()
        };
    }
    let Some(bash) = found() else {
        return Shell::default();
    };
    Shell {
        bash: Some(bash),
        powershell: false,
        hook: std::env::current_exe().ok(),
    }
}

/// Git Bash on this machine: the user's own first (`users_git_bash`), then a1pa's copy
/// (`<data>/git`, `own_git`).
pub fn git_bash(data: &Path) -> Option<PathBuf> {
    let home = crate::own_git::home(data);
    users_git_bash(&home).or_else(|| {
        let own = home.join("bin").join("bash.exe");
        own.is_file().then_some(own)
    })
}

/// The user's own Git Bash: the one they name (`CLAUDE_CODE_GIT_BASH_PATH`), then the one
/// beside `git` on the PATH, then where Git for Windows installs itself. Never WSL's
/// `bash.exe` (System32), and never a1pa's copy at `own` (an a1pa started by an agent finds it
/// named in its environment).
pub fn users_git_bash(own: &Path) -> Option<PathBuf> {
    users_git_bash_and_path(own).0
}

/// Single `PATH` scan returning both the user's own Git Bash (if any) and whether `git.exe` was
/// found on `PATH`, avoiding repeated filesystem walks over `PATH` at startup.
pub(crate) fn users_git_bash_and_path(own: &Path) -> (Option<PathBuf>, bool) {
    let env = |k: &str| std::env::var_os(k).map(PathBuf::from);
    // Allocated: a handful of paths, looked at once, in order.
    let mut candidates: Vec<PathBuf> = env("CLAUDE_CODE_GIT_BASH_PATH").into_iter().collect();
    let mut git_on_path = false;
    if let Some(path) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&path) {
            if dir.join("git.exe").is_file() {
                git_on_path = true;
                // `…\Git\cmd` or `…\Git\bin`: Bash is in `…\Git\bin`.
                if let Some(root) = dir.parent() {
                    candidates.push(root.join("bin").join("bash.exe"));
                }
            }
        }
    }
    for base in ["ProgramFiles", "ProgramW6432", "ProgramFiles(x86)"] {
        candidates.extend(env(base).map(|b| b.join("Git").join("bin").join("bash.exe")));
    }
    candidates.extend(
        env("LOCALAPPDATA").map(|b| b.join("Programs").join("Git").join("bin").join("bash.exe")),
    );
    let found = candidates
        .into_iter()
        .find(|p| p.is_file() && !in_system32(p) && !p.starts_with(own));
    (found, git_on_path)
}

/// The git that goes with Git Bash at `bash` (`<root>\bin\bash.exe`), for the git panel, where
/// git is on no PATH (`on_path` false): Git for Windows' `cmd\git.exe`, which sets up the rest
/// of its tools for git as its installer would. None: `git` from the PATH.
fn git_beside(bash: Option<&Path>, on_path: bool) -> Option<PathBuf> {
    if on_path {
        return None;
    }
    let root = bash?.parent()?.parent()?;
    [
        root.join("cmd").join("git.exe"),
        root.join("bin").join("git.exe"),
    ]
    .into_iter()
    .find(|p| p.is_file())
}

fn in_system32(p: &Path) -> bool {
    p.components()
        .any(|c| c.as_os_str().eq_ignore_ascii_case("System32"))
}

// Git Bash is looked for on Windows only (`look`), and its paths are Windows paths.
#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn the_user_s_git_bash_comes_before_a1pa_s_copy_and_wsl_s_bash_never() {
        let dir = tempfile::tempdir().unwrap();
        let own = dir.path().join("git").join("bin");
        std::fs::create_dir_all(&own).unwrap();
        std::fs::write(own.join("bash.exe"), b"").unwrap();
        let want = users_git_bash(&dir.path().join("git")).unwrap_or_else(|| own.join("bash.exe"));
        assert_eq!(git_bash(dir.path()), Some(want));
        assert!(in_system32(Path::new(r"C:\Windows\System32\bash.exe")));
        assert!(!in_system32(Path::new(
            r"C:\Program Files\Git\bin\bash.exe"
        )));
    }

    #[test]
    fn the_git_panel_runs_the_git_of_git_bash_only_where_none_is_on_the_path() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("git");
        for sub in ["bin", "cmd"] {
            std::fs::create_dir_all(root.join(sub)).unwrap();
        }
        std::fs::write(root.join("bin").join("bash.exe"), b"").unwrap();
        std::fs::write(root.join("cmd").join("git.exe"), b"").unwrap();
        let bash = root.join("bin").join("bash.exe");
        assert_eq!(
            git_beside(Some(&bash), false),
            Some(root.join("cmd").join("git.exe"))
        );
        assert_eq!(git_beside(Some(&bash), true), None);
        assert_eq!(git_beside(None, false), None);
    }
}
