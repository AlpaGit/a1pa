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

/// Given with `-c` to a `git diff` that reads the working tree: the index stays as it is. Such a
/// diff writes the index back to refresh the stat data of a file touched but not changed,
/// whatever `GIT_OPTIONAL_LOCKS` says (git 2.45), and under Windows a git that opens the index
/// while another replaces it fails ("index file open failed: Permission denied"): a look would
/// break a sync's step running beside it, or the user's own git. Patches and line counts read
/// the same; `--name-only` would list such a file as changed, so a diff that lists names runs
/// alone instead.
pub(crate) const KEEP_INDEX: &str = "diff.autoRefreshIndex=false";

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

/// Where a1pa keeps its working copies, deep in its data folder: git runs there take long paths
/// on Windows. One per engine of the process (the tests run several).
static DEEP: std::sync::RwLock<Vec<PathBuf>> = std::sync::RwLock::new(Vec::new());

/// Adds `root` to the folders where git runs take long paths on Windows.
pub fn add_deep_root(root: PathBuf) {
    // A poisoned lock only means a writer panicked between two plain pushes: the list is whole.
    let mut roots = DEEP.write().unwrap_or_else(|e| e.into_inner());
    if !roots.contains(&root) {
        roots.push(root);
    }
}

/// Whether `dir` lies within one of those folders.
fn deep(dir: &Path) -> bool {
    deep_root(dir).is_some()
}

/// The one of those folders `dir` lies within. Owned: out of the lock.
pub(crate) fn deep_root(dir: &Path) -> Option<PathBuf> {
    DEEP.read()
        .unwrap_or_else(|e| e.into_inner())
        .iter()
        .find(|root| dir.starts_with(root))
        .cloned()
}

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

/// The git a1pa runs, with its environment, as a blocking command: for a caller that runs git
/// itself and waits (a test's setup, before anything of a1pa's runs), at the cost of a1pa's own
/// commands (under Windows, Git's `git.exe` started directly rather than through its launcher,
/// which costs a process more).
pub fn blocking_command() -> std::process::Command {
    let set = SET.read().unwrap_or_else(|e| e.into_inner());
    let runner = match set.as_ref() {
        Some(r) => r,
        None => ON_PATH.get_or_init(|| runner::runner(None)),
    };
    let mut cmd = std::process::Command::new(&runner.exe);
    if let Some(login) = LOGIN.get() {
        cmd.envs(login.iter().map(|(k, v)| (k, v)));
    }
    cmd.envs(runner.env.iter().map(|(k, v)| (*k, v)));
    cmd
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
        .args(["-c", "core.quotepath=false", "-c", "color.ui=false"]);
    // Paths past 260 characters taken on Windows in a working copy, which nests the repository's
    // own tree deep in the data folder (`add_deep_root`); the user's own repositories keep their
    // settings. Git elsewhere has no such limit.
    if cfg!(windows) && deep(dir) {
        cmd.args(["-c", "core.longpaths=true"]);
    }
    cmd.args(args);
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
    /// A copy's branch met conflicts in its repository's branch: the merge was taken back, and
    /// these files conflicted.
    #[error("nothing was integrated: conflicts in {}", .0.join(", "))]
    NotIntegrated(Vec<String>),
    /// A copy's repository has another branch checked out than the one its work goes into (its
    /// name): nothing was merged.
    #[error("nothing was integrated: the repository is on {0}")]
    OtherBranch(String),
    /// Integrate asked of a folder that is no copy with a branch, or of a repository with no
    /// branch checked out: nothing was merged.
    #[error("nothing was integrated: no copy on a branch")]
    NotACopy,
    /// A copy's repository holds changes to tracked files: nothing was merged.
    #[error("nothing was integrated: the repository has changes")]
    MainChanged,
    /// The repository is in the middle of a merge, a rebase or another operation of the user's:
    /// nothing was done (a copy integrated, a commit taken back or put back).
    #[error("an operation is under way in the repository")]
    MidOperation,
    /// An entry put aside went on to the system's trash meanwhile: it is restored from there.
    #[error("already in the system's trash")]
    Trashed,
    /// Something took an entry's place since it was put aside: nothing is put back over it.
    #[error("something took its place since")]
    PlaceTaken,
    /// A path that is no entry of the repository (out of it, or its git folder): nothing is
    /// done.
    #[error("not an entry of the repository: {0}")]
    NotAnEntry(String),
    /// An entry git follows: moving it would show as its deletion, it stays.
    #[error("followed by git: {0}")]
    Tracked(String),
    /// The system refused a move or a write of a1pa's own, in its words.
    #[error("the system refused: {0}")]
    System(String),
    /// The remote could not be reached (the network, a fetch or a push cut short), in git's
    /// words: only a delay.
    #[error("the remote is out of reach: {0}")]
    Offline(String),
    /// A hook of the user's said no: what it guards (a commit, a push) did not happen. Boxed:
    /// a failure travels in every action's event, kept small.
    #[error("the {} hook said no: {}", .0.hook, .0.words)]
    Hook(Box<HookSaid>),
    /// An integration of a sync's stays under way, as it is: giving it up would lose what was
    /// written since (a conflict resolved by hand, a file that could not be read), or git
    /// refused to give it up (its words).
    #[error("the integration stays under way{}", .0.as_deref().map(|w| format!(": {w}")).unwrap_or_default())]
    Stays(Option<String>),
    /// The user stopped it (a sync), between two steps or while git reached the remote.
    #[error("stopped")]
    Stopped,
    /// What a sync's giving up held could not all be written back (this path, or the list of it
    /// that could not be read): it waits in the git folder, written back at the next try.
    #[error("{0} is not written back yet: it waits in the git folder")]
    NotBack(String),
    /// What a sync's Undo committed goes with the next sync.
    #[error("it goes with the next sync")]
    NextSync,
    /// Git's own words.
    #[error("{0}")]
    Failed(String),
}

/// A hook of the user's that said no: its name (`pre-push`), and what git and it wrote. Cloned
/// with the error that carries it (`GitError` is cloned into the panel's outcome).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HookSaid {
    pub hook: String,
    pub words: String,
}

impl GitError {
    /// Hook `hook` said no, in `words`.
    pub fn hook(hook: &str, words: String) -> GitError {
        // Owned: the failure carries the hook's name past the caller's.
        GitError::Hook(Box::new(HookSaid {
            hook: hook.to_string(),
            words,
        }))
    }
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
    run_bytes(dir, args, limit, mode)
        .await
        // Owned: the output in words, once.
        .map(|out| String::from_utf8_lossy(&out).into_owned())
}

/// Runs `git -C dir args…` and answers its standard output as git wrote it: a file's bytes,
/// which need not be UTF-8 (an image, a file in Latin-1).
pub(crate) async fn run_bytes(
    dir: &Path,
    args: &[&str],
    limit: Duration,
    mode: Mode,
) -> Result<Vec<u8>, GitError> {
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
        Ok(out.stdout)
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

/// The entries a command writes on its standard output, each ended by a NUL, read as they come:
/// `most` at most, after which git is ended (nothing past them is read); what came within
/// `limit` when it takes longer (a walk of a huge tree). Err when git failed before giving any.
pub(crate) async fn listed(
    dir: &Path,
    args: &[&str],
    limit: Duration,
    most: usize,
) -> Result<Vec<String>, GitError> {
    use tokio::io::AsyncReadExt;
    let mut child = command(dir, args, Mode::Asked)
        .stderr(std::process::Stdio::null())
        .spawn()
        .map_err(|e| match e.kind() {
            std::io::ErrorKind::NotFound => GitError::NotInstalled,
            _ => GitError::Failed(e.to_string()),
        })?;
    let Some(mut out) = child.stdout.take() else {
        return Err(GitError::Failed("git started without its output".into()));
    };
    // Owned: the entries outlive git's output; the bytes of one not ended yet, and one buffer of
    // reading, reused.
    let mut entries: Vec<String> = Vec::new();
    let mut part: Vec<u8> = Vec::new();
    let mut chunk = vec![0u8; 16 * 1024];
    let read = async {
        while entries.len() < most {
            let n = match out.read(&mut chunk).await {
                Ok(0) | Err(_) => return true,
                Ok(n) => n,
            };
            for piece in chunk[..n].split_inclusive(|b| *b == 0) {
                match piece.split_last() {
                    Some((0, entry)) => {
                        part.extend_from_slice(entry);
                        if !part.is_empty() && entries.len() < most {
                            entries.push(String::from_utf8_lossy(&part).into_owned());
                        }
                        part.clear();
                    }
                    _ => part.extend_from_slice(piece),
                }
            }
        }
        false
    };
    let ended = tokio::time::timeout(limit, read).await.unwrap_or(false);
    if ended && entries.is_empty() {
        // All of it read: git's answer says whether it listed nothing or failed.
        let status = child
            .wait()
            .await
            .map_err(|e| GitError::Failed(e.to_string()))?;
        if !status.success() {
            return Err(GitError::Failed("git listed nothing".into()));
        }
    }
    // Past `most`, or past the time: git is ended as it is dropped (`kill_on_drop`).
    Ok(entries)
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
