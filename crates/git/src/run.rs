//! Running the git CLI: no window, no prompt, no editor, bounded in time.

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use tokio::process::Command;

use crate::runner::{self, Runner};

/// What keeps git from waiting on anyone: no terminal question (the credential helper still
/// works), merges take their default message, no editor opens, optional locks are not taken so a
/// look never blocks the user's own git, and output stays plain.
pub(crate) const QUIET_ENV: &[(&str, &str)] = &[
    ("GIT_TERMINAL_PROMPT", "0"),
    ("GIT_MERGE_AUTOEDIT", "no"),
    ("GIT_OPTIONAL_LOCKS", "0"),
    ("GIT_PAGER", "cat"),
    // An editor would wait forever on a window nobody sees (a rebase set to interactive, a
    // commit without message): the shell's no-op takes its place.
    ("GIT_EDITOR", ":"),
    ("GIT_SEQUENCE_EDITOR", ":"),
];

/// What keeps a run nobody asked for (a background fetch) from showing anything at all: no
/// credential window, no password or passphrase prompt. It fails quietly instead, and the user's
/// own pull or push asks them later, as their credential helper does.
pub(crate) const BACKGROUND_ENV: &[(&str, &str)] = &[
    // Git Credential Manager: never a window of its own.
    ("GCM_INTERACTIVE", "never"),
    // An empty askpass is none: git does not fall back to `core.askPass` or SSH's.
    ("GIT_ASKPASS", ""),
    ("SSH_ASKPASS", ""),
    ("SSH_ASKPASS_REQUIRE", "never"),
];

/// SSH that never asks (a passphrase, an unknown host): set only where the user has no SSH
/// command of their own.
pub(crate) const BATCH_SSH: &str = "ssh -o BatchMode=yes";

/// Who a run is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Mode {
    /// The user's own action: their credential helper may show its window.
    Asked,
    /// Nobody asked: nothing may show. `batch_ssh`: the user has no SSH command of their own, so
    /// SSH is told never to ask.
    Background { batch_ssh: bool },
}

/// The git to run where `git` is on no PATH (Windows: a Git for Windows found off the PATH, or
/// the copy a1pa installed): set by whoever found it, None to run the `git` of the PATH.
static SET: std::sync::RwLock<Option<Runner>> = std::sync::RwLock::new(None);
/// The `git` of the PATH, looked for once: the app's PATH does not change while it runs.
static ON_PATH: std::sync::OnceLock<Runner> = std::sync::OnceLock::new();
/// The user's login shell's variables (macOS, Linux), laid over the app's own in each run, the
/// PATH among them: a git, a hook or a credential helper installed by a version manager is
/// found. Set once, by the engine.
static LOGIN: std::sync::OnceLock<Vec<(std::ffi::OsString, std::ffi::OsString)>> =
    std::sync::OnceLock::new();

/// Lays `vars` over the app's environment in every run of git from now on (set once).
pub fn set_env(vars: Vec<(std::ffi::OsString, std::ffi::OsString)>) {
    let _ = LOGIN.set(vars);
}

/// Runs `program` from now on instead of `git` from the PATH (None: `git` again).
pub fn set_program(program: Option<PathBuf>) {
    let runner = program.map(|p| runner::runner(Some(p)));
    // A poisoned lock only means a writer panicked between two plain stores: the value is whole.
    *SET.write().unwrap_or_else(|e| e.into_inner()) = runner;
}

/// The command for `git -C dir args…`, with its environment.
pub(crate) fn command(dir: &Path, args: &[&str], mode: Mode) -> Command {
    let set = SET.read().unwrap_or_else(|e| e.into_inner());
    let runner = match set.as_ref() {
        Some(r) => r,
        None => ON_PATH.get_or_init(|| runner::runner(None)),
    };
    let mut cmd = Command::new(&runner.exe);
    // The login shell's first (a PATH set here also finds `git` itself), the runner's after.
    if let Some(login) = LOGIN.get() {
        cmd.envs(login.iter().map(|(k, v)| (k, v)));
    }
    cmd.envs(runner.env.iter().map(|(k, v)| (*k, v)));
    drop(set);
    cmd.arg("-C")
        .arg(dir)
        .args(["-c", "core.quotepath=false", "-c", "color.ui=false"])
        .args(args);
    cmd.envs(QUIET_ENV.iter().copied())
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    if let Mode::Background { batch_ssh } = mode {
        cmd.envs(BACKGROUND_ENV.iter().copied());
        if batch_ssh {
            cmd.env("GIT_SSH_COMMAND", BATCH_SSH);
        }
    }
    #[cfg(windows)]
    {
        // No console window flashes for each command.
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum GitError {
    #[error("git is not installed")]
    NotInstalled,
    #[error("no remote is configured")]
    NoRemote,
    /// The branch has nothing to follow on the remote yet.
    #[error("the branch has no upstream")]
    NoUpstream,
    #[error("git took too long")]
    Timeout,
    /// Files still in conflict: committing them would keep git's markers in them.
    #[error("files are still in conflict")]
    Conflicts,
    /// The commit went through; the push after it did not, for this reason.
    #[error("committed, but the push failed: {0}")]
    NotPushed(Box<GitError>),
    /// The repository moved since it was kept (a commit made elsewhere): nothing is put back.
    #[error("the repository changed since")]
    Moved,
    /// A branch the operation moved was moved again since (its name): nothing is put back.
    #[error("the branch {0} changed since")]
    BranchMoved(String),
    /// What an operation left could not be read once it went on: nothing is put back, rather
    /// than take back what someone else did.
    #[error("the repository could not be read once the operation went on")]
    Unread,
    /// Another git held the index longer than Undo waits: nothing is put back.
    #[error("another git is at work in this repository")]
    Locked,
    /// Git's own words.
    #[error("{0}")]
    Failed(String),
}

/// Runs `git -C dir args…` for the user and answers its standard output.
pub(crate) async fn git(dir: &Path, args: &[&str], limit: Duration) -> Result<String, GitError> {
    run(dir, args, limit, Mode::Asked).await
}

/// Runs `git -C dir args…` and answers its standard output.
pub(crate) async fn run(
    dir: &Path,
    args: &[&str],
    limit: Duration,
    mode: Mode,
) -> Result<String, GitError> {
    let child = command(dir, args, mode)
        .spawn()
        .map_err(|e| match e.kind() {
            std::io::ErrorKind::NotFound => GitError::NotInstalled,
            _ => GitError::Failed(e.to_string()),
        })?;
    let out = tokio::time::timeout(limit, child.wait_with_output())
        .await
        .map_err(|_| GitError::Timeout)?
        .map_err(|e| GitError::Failed(e.to_string()))?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    } else {
        let err = String::from_utf8_lossy(&out.stderr);
        let text = if err.trim().is_empty() {
            String::from_utf8_lossy(&out.stdout).into_owned()
        } else {
            err.into_owned()
        };
        Err(GitError::Failed(clean(&text)))
    }
}

/// What a command wrote on its standard output, read as it comes and kept within `keep` bytes
/// at each end: its head, its tail, and how many bytes between them were never kept. A diff of
/// a large change never sits whole in memory. On failure, git's words, as `run` gives them.
pub(crate) async fn bounded(
    dir: &Path,
    args: &[&str],
    limit: Duration,
    keep: usize,
) -> Result<(String, String, usize), GitError> {
    use tokio::io::AsyncReadExt;
    let mut child = command(dir, args, Mode::Asked)
        .spawn()
        .map_err(|e| match e.kind() {
            std::io::ErrorKind::NotFound => GitError::NotInstalled,
            _ => GitError::Failed(e.to_string()),
        })?;
    let (Some(mut out), Some(mut err)) = (child.stdout.take(), child.stderr.take()) else {
        return Err(GitError::Failed("git started without its output".into()));
    };
    let read = async {
        // The head fills first; then the tail keeps the latest `keep` bytes, the older ones
        // counted as dropped. One buffer of reading, reused.
        let (mut head, mut tail) = (Vec::with_capacity(keep), std::collections::VecDeque::new());
        let mut dropped = 0usize;
        let mut chunk = vec![0u8; 16 * 1024];
        let stdout = async {
            loop {
                let n = match out.read(&mut chunk).await {
                    Ok(0) | Err(_) => break,
                    Ok(n) => n,
                };
                let mut bytes = &chunk[..n];
                let room = keep - head.len();
                if room > 0 {
                    let (now, rest) = bytes.split_at(room.min(bytes.len()));
                    head.extend_from_slice(now);
                    bytes = rest;
                }
                tail.extend(bytes);
                let over = tail.len().saturating_sub(keep);
                tail.drain(..over);
                dropped += over;
            }
        };
        // Git's words, read beside its output: warnings (line ends, a file per line) would
        // otherwise fill their pipe and hold git. Short.
        let mut words = Vec::new();
        let stderr = async {
            let _ = err.read_to_end(&mut words).await;
        };
        tokio::join!(stdout, stderr);
        let status = child.wait().await;
        (head, tail, dropped, words, status)
    };
    let (head, tail, dropped, words, status) = tokio::time::timeout(limit, read)
        .await
        .map_err(|_| GitError::Timeout)?;
    let status = status.map_err(|e| GitError::Failed(e.to_string()))?;
    if !status.success() {
        return Err(GitError::Failed(clean(&String::from_utf8_lossy(&words))));
    }
    // A character cut at the seam loses only itself.
    let tail: Vec<u8> = tail.into();
    Ok((
        String::from_utf8_lossy(&head).into_owned(),
        String::from_utf8_lossy(&tail).into_owned(),
        dropped,
    ))
}

/// A line this long that does not end within the head is kept cut, rather than dropped whole: a
/// minified file's single line shows its start.
const LONG_LINE: usize = 16 * 1024;

/// Whether a line of a diff that starts with this byte is one of its lines (added, removed,
/// kept), not one of its headers.
fn content(first: u8) -> bool {
    matches!(first, b'+' | b'-' | b' ')
}

/// What a diff wrote on its standard output, read as it comes: its first `keep` bytes at most,
/// cut at the last line end they hold (a line too long to end there is kept cut), and how many of
/// its lines past them were left out (counted as they pass, never held: a diff of a generated
/// file can weigh megabytes). A status of `fine` is no failure as long as git said no error
/// (`diff --no-index` answers 1 for "they differ").
pub(crate) async fn head(
    dir: &Path,
    args: &[&str],
    limit: Duration,
    keep: usize,
    fine: &[i32],
) -> Result<(String, usize), GitError> {
    use tokio::io::AsyncReadExt;
    let mut child = command(dir, args, Mode::Asked)
        .spawn()
        .map_err(|e| match e.kind() {
            std::io::ErrorKind::NotFound => GitError::NotInstalled,
            _ => GitError::Failed(e.to_string()),
        })?;
    let (Some(mut out), Some(mut err)) = (child.stdout.take(), child.stderr.take()) else {
        return Err(GitError::Failed("git started without its output".into()));
    };
    let read = async {
        // The head fills first; past it, the lines that start there are counted. One buffer of
        // reading, reused; the head grows to what the output holds, `keep` at most.
        let mut kept = Vec::new();
        // Something came past the head; whether the next byte starts a line (once past it).
        let (mut past_any, mut fresh) = (false, None::<bool>);
        let mut lines = 0usize;
        let mut chunk = vec![0u8; 16 * 1024];
        let stdout = async {
            loop {
                let n = match out.read(&mut chunk).await {
                    Ok(0) | Err(_) => break,
                    Ok(n) => n,
                };
                let bytes = &chunk[..n];
                let room = keep.saturating_sub(kept.len()).min(n);
                kept.extend_from_slice(&bytes[..room]);
                let past = &bytes[room..];
                if past.is_empty() {
                    continue;
                }
                past_any = true;
                let mut at_start =
                    *fresh.get_or_insert_with(|| kept.last().is_none_or(|b| *b == b'\n'));
                for &b in past {
                    if at_start && content(b) {
                        lines += 1;
                    }
                    at_start = b == b'\n';
                }
                fresh = Some(at_start);
            }
        };
        // Git's words, read beside its output so they never fill their pipe and hold git.
        let mut words = Vec::new();
        let stderr = async {
            let _ = err.read_to_end(&mut words).await;
        };
        tokio::join!(stdout, stderr);
        let status = child.wait().await;
        (kept, past_any, lines, words, status)
    };
    let (mut kept, past_any, lines, words, status) = tokio::time::timeout(limit, read)
        .await
        .map_err(|_| GitError::Timeout)?;
    let status = status.map_err(|e| GitError::Failed(e.to_string()))?;
    let words = String::from_utf8_lossy(&words);
    let said_error = words
        .lines()
        .any(|l| l.starts_with("error:") || l.starts_with("fatal:"));
    let ok = status.success() || (status.code().is_some_and(|c| fine.contains(&c)) && !said_error);
    if !ok {
        return Err(GitError::Failed(clean(&words)));
    }
    // Something was left out: the head ends at its last whole line, and the line cut there is
    // the first of those left out; unless it is too long to end anywhere near, then its start
    // stays as a line of its own (the rest of it is never drawn).
    let more = if past_any {
        let cut = kept
            .iter()
            .rposition(|b| *b == b'\n')
            .map_or(0, |at| at + 1);
        if kept.len() - cut > LONG_LINE {
            kept.push(b'\n');
            lines
        } else {
            let cut_line = kept.get(cut).is_some_and(|b| content(*b));
            kept.truncate(cut);
            lines + usize::from(cut_line)
        }
    } else {
        0
    };
    // A character cut at the head's end is gone with its line.
    Ok((String::from_utf8_lossy(&kept).into_owned(), more))
}

/// Git's message without its prefixes and hints: the line that says what happened. A line
/// written over by a carriage return (progress, then the error) is what a terminal shows: what
/// the last return wrote; a line that says again the one before it (a rebase's "could not
/// apply", then "Could not apply") is said once.
pub(crate) fn clean(text: &str) -> String {
    // Borrowed from git's words: a few lines.
    let mut lines: Vec<&str> = text
        .lines()
        .filter_map(|l| l.split('\r').rfind(|s| !s.trim().is_empty()))
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with("hint:"))
        .map(|l| {
            l.strip_prefix("fatal: ")
                .or_else(|| l.strip_prefix("error: "))
                .unwrap_or(l)
        })
        .collect();
    lines.dedup_by(|a, b| a.eq_ignore_ascii_case(b));
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages_keep_what_happened() {
        let raw = "error: Your local changes would be overwritten by checkout:\n\ta.txt\nhint: commit first\nAborting\n";
        assert_eq!(
            clean(raw),
            "Your local changes would be overwritten by checkout:\na.txt\nAborting"
        );
        let progress = "Rebasing (2/2)\rerror: could not apply f541338... config\r\n\
                        Could not apply f541338... config\n";
        assert_eq!(clean(progress), "could not apply f541338... config");
    }

    fn env(mode: Mode) -> Vec<(String, String)> {
        command(Path::new("."), &["fetch"], mode)
            .as_std()
            .get_envs()
            .map(|(k, v)| {
                (
                    k.to_string_lossy().into_owned(),
                    v.map(|v| v.to_string_lossy().into_owned())
                        .unwrap_or_default(),
                )
            })
            .collect()
    }

    fn has(env: &[(String, String)], key: &str, value: &str) -> bool {
        env.iter().any(|(k, v)| k == key && v == value)
    }

    /// A run nobody asked for can show no window: no credential manager, no askpass, and SSH in
    /// batch mode unless the user has an SSH command of their own. The user's own actions keep
    /// their credential helper.
    #[test]
    fn a_background_run_never_asks_anyone() {
        let bg = env(Mode::Background { batch_ssh: true });
        for (k, v) in QUIET_ENV.iter().chain(BACKGROUND_ENV) {
            assert!(has(&bg, k, v), "{k}={v} in {bg:?}");
        }
        assert!(has(&bg, "GCM_INTERACTIVE", "never"));
        assert!(has(&bg, "GIT_SSH_COMMAND", BATCH_SSH));

        let own_ssh = env(Mode::Background { batch_ssh: false });
        assert!(has(&own_ssh, "GCM_INTERACTIVE", "never"));
        assert!(!own_ssh.iter().any(|(k, _)| k == "GIT_SSH_COMMAND"));

        let asked = env(Mode::Asked);
        assert!(has(&asked, "GIT_TERMINAL_PROMPT", "0"));
        for (k, _) in BACKGROUND_ENV {
            assert!(!asked.iter().any(|(key, _)| key == k), "{k} in {asked:?}");
        }
        assert!(!asked.iter().any(|(k, _)| k == "GIT_SSH_COMMAND"));
    }
}
