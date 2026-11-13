//! What an action is doing while it runs: its phase (staging, committing, pushing, pulling),
//! and each line git and the user's hooks write meanwhile (a pre-commit hook's linter, the
//! remote's messages), as they come.

use std::path::Path;
use std::process::Stdio;
use std::time::Duration;

use tokio::io::{AsyncBufReadExt, BufReader};

use crate::run::{GitError, Mode, clean, command};
use crate::stop::Halt;

/// The step an action is at.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    /// Adding the changes to the index.
    Staging,
    /// Committing: the user's commit hooks run now.
    Committing,
    Pushing,
    Pulling,
    /// Integrating what was fetched (a sync's merge or rebase): it runs to its end, nothing
    /// stops it halfway.
    Integrating,
}

/// What an action tells while it runs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Progress {
    Phase(Phase),
    /// A line git or a hook wrote, as it came (trimmed, never empty).
    Line(String),
}

/// Where an action tells its progress.
pub type Live<'a> = &'a (dyn Fn(Progress) + Send + Sync);

/// Longest line told: a hook may print a whole file on one line.
const LINE_MAX: usize = 300;

/// How long the pipes may stay open once git exited: only something a hook left running can
/// hold them then.
const DRAIN: Duration = Duration::from_millis(200);

/// Runs `git -C dir args…` for the user, telling each line it or a hook writes as it comes, and
/// answers its standard output; on failure, its words, as `run` gives them.
pub(crate) async fn git_live(
    dir: &Path,
    args: &[&str],
    limit: Duration,
    live: Live<'_>,
) -> Result<String, GitError> {
    run_live(dir, args, limit, Mode::Asked, live).await
}

/// The same, for whoever `mode` says: a run nobody asked for shows no window.
pub(crate) async fn run_live(
    dir: &Path,
    args: &[&str],
    limit: Duration,
    mode: Mode,
    live: Live<'_>,
) -> Result<String, GitError> {
    run_command(command(dir, args, mode), limit, live).await
}

/// Runs `cmd` (a git command, `command`) the same way: each line told as it comes, its standard
/// output answered, its words on failure.
pub(crate) async fn run_command(
    cmd: tokio::process::Command,
    limit: Duration,
    live: Live<'_>,
) -> Result<String, GitError> {
    run_halting(cmd, limit, live, None).await
}

/// The same, unless `halt` says stop first: git is then ended and waited for
/// (`stop::end`), and the run is `GitError::Stopped`.
pub(crate) async fn run_halting(
    mut cmd: tokio::process::Command,
    limit: Duration,
    live: Live<'_>,
    halt: Option<Halt<'_>>,
) -> Result<String, GitError> {
    cmd.stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = cmd.spawn().map_err(|e| match e.kind() {
        std::io::ErrorKind::NotFound => GitError::NotInstalled,
        _ => GitError::Failed(e.to_string()),
    })?;
    let (Some(out), Some(err)) = (child.stdout.take(), child.stderr.take()) else {
        return Err(GitError::Failed("git started without its output".into()));
    };
    let read = async {
        let (mut out, mut err) = (BufReader::new(out), BufReader::new(err));
        // What each stream said, whole: the answer, and git's words on failure. One buffer per
        // stream, reused for each line.
        let (mut stdout, mut stderr) = (String::new(), String::new());
        let (mut out_line, mut err_line) = (Vec::new(), Vec::new());
        let (mut out_open, mut err_open) = (true, true);
        let mut status = None;
        // Once git exited, what a hook left running (holding a pipe) gets `DRAIN` to let go.
        let mut until = None;
        // Stopped by the user while it ran: git is ended once the streams are let go.
        let mut stopped = false;
        while out_open || err_open {
            let drained = async {
                match until {
                    Some(at) => tokio::time::sleep_until(at).await,
                    None => std::future::pending().await,
                }
            };
            let halted = async {
                while !halt.is_some_and(|h| h()) {
                    tokio::time::sleep(crate::stop::HALT_EVERY).await;
                }
            };
            let (n, from_out) = tokio::select! {
                n = out.read_until(b'\n', &mut out_line), if out_open => (n, true),
                n = err.read_until(b'\n', &mut err_line), if err_open => (n, false),
                s = child.wait(), if status.is_none() => {
                    status = Some(s);
                    until = Some(tokio::time::Instant::now() + DRAIN);
                    continue;
                }
                () = drained => break,
                () = halted, if halt.is_some() && status.is_none() => {
                    stopped = true;
                    break;
                }
            };
            let (buf, into, open) = if from_out {
                (&mut out_line, &mut stdout, &mut out_open)
            } else {
                (&mut err_line, &mut stderr, &mut err_open)
            };
            match n {
                Ok(n) if n > 0 => {
                    // A hook may write in the system's code page: what is not UTF-8 is kept as
                    // best it can be, and the stream read on.
                    let line = String::from_utf8_lossy(buf);
                    tell(&line, live);
                    into.push_str(line.trim_end_matches(['\r', '\n']));
                    into.push('\n');
                    buf.clear();
                }
                // Ended, or unreadable: that stream says no more.
                _ => *open = false,
            }
        }
        if stopped {
            crate::stop::end(&mut child).await;
            return None;
        }
        let status = match status {
            Some(s) => s,
            None => child.wait().await,
        };
        Some((status, stdout, stderr))
    };
    let Some((status, stdout, stderr)) = tokio::time::timeout(limit, read)
        .await
        .map_err(|_| GitError::Timeout)?
    else {
        return Err(GitError::Stopped);
    };
    let status = status.map_err(|e| GitError::Failed(e.to_string()))?;
    if status.success() {
        Ok(stdout)
    } else if stderr.trim().is_empty() {
        Err(GitError::Failed(clean(&stdout)))
    } else {
        Err(GitError::Failed(clean(&stderr)))
    }
}

/// A line worth telling: not blank, cut to `LINE_MAX` characters.
pub(crate) fn tell(line: &str, live: Live<'_>) {
    // A progress line rewritten in place (`\r`) tells its last state.
    let line = line
        .trim_end()
        .rsplit('\r')
        .next()
        .unwrap_or_default()
        .trim();
    if line.is_empty() {
        return;
    }
    // Owned: the line travels to the interfaces after this read.
    let told: String = line.chars().take(LINE_MAX).collect();
    live(Progress::Line(told));
}
