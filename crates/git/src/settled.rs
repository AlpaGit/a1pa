//! Git run to its end whatever becomes of a1pa: what an integration, its going on or its giving
//! up does is never left halfway (an index locked, a tree half written). Never ended when its run
//! is dropped (a1pa closing, a stop), and no pipe between them: its input, its output and its
//! words go through files of the git folder (a pipe whose reader is gone ends a git that writes
//! to it). Its lines are told as they come all the same, read from those files. Those files stay
//! while git runs on alone: they say so to whoever comes next (`left_running`), who waits for it
//! rather than take its half-done work for someone's.

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use tokio::process::Command;

use crate::live::{Live, tell};
use crate::run::{GitError, clean};

/// What names a run's files in the git folder (never in its working tree); ones a1pa's closing
/// left are swept an hour later (`hooks::sweep`).
pub(crate) const RUN: &str = "a1pa-run-";

/// How often what git wrote is read while it runs, to tell its lines.
const READ_EVERY: Duration = Duration::from_millis(50);

/// Each run's files, numbered within the process.
static NEXT: AtomicU64 = AtomicU64::new(0);

/// A run's files: its input, its output, its words, and whether git is over (or never ran).
/// Gone with the run once git is over; left while it runs on alone (the run dropped halfway),
/// for `left_running`.
struct Files([PathBuf; 3], bool);

impl Drop for Files {
    fn drop(&mut self) {
        if self.1 {
            for f in &self.0 {
                let _ = std::fs::remove_file(f);
            }
        }
    }
}

/// Runs `cmd` (a git command, `command`) to its end, `input` its standard input (None: none),
/// its files in the git folder `git_dir`; each line told as it comes (`live`), its standard
/// output answered, its words on failure. Past `limit`, a1pa stops waiting (`Timeout`) and git
/// goes on alone.
pub(crate) async fn run_settled(
    mut cmd: Command,
    git_dir: &Path,
    input: Option<&[u8]>,
    limit: Duration,
    live: Live<'_>,
) -> Result<String, GitError> {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    // Allocated: the files' names, once a run (git wants them whole). The moment in them: a file
    // a run cut short left under the same process number (reused) is never this run's.
    let stem = format!(
        "{RUN}{}-{}-{now}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    );
    let mut files = Files(
        ["in", "out", "err"].map(|end| git_dir.join(format!("{stem}.{end}"))),
        true,
    );
    // Owned: the system's words, in the error.
    let sys = |e: std::io::Error| GitError::System(e.to_string());
    let stdin = match input {
        Some(bytes) => {
            std::fs::write(&files.0[0], bytes).map_err(sys)?;
            Stdio::from(std::fs::File::open(&files.0[0]).map_err(sys)?)
        }
        None => Stdio::null(),
    };
    let out = std::fs::File::create(&files.0[1]).map_err(sys)?;
    // Locked as long as git (or a hook it runs) holds its output open, past a1pa's own end: a
    // lock the system ties to the open file, which git shares (on Windows, the open file alone
    // says it). Unlocked, it could only be taken for over.
    // A disk with no such locks: a run left alone there is only not seen as running.
    #[cfg(unix)]
    let _ = out.lock();
    let err = std::fs::File::create(&files.0[2]).map_err(sys)?;
    cmd.stdin(stdin)
        .stdout(Stdio::from(out))
        .stderr(Stdio::from(err))
        .kill_on_drop(false);
    let mut child = cmd.spawn().map_err(|e| match e.kind() {
        std::io::ErrorKind::NotFound => GitError::NotInstalled,
        _ => GitError::Failed(e.to_string()),
    })?;
    // The command's own copies of the files go: git holds its own. Until it is over, they stay.
    drop(cmd);
    files.1 = false;
    // Where each of its streams was read up to, and its line begun past it.
    let mut read = [Seen::default(), Seen::default()];
    let wait = async {
        loop {
            tokio::select! {
                s = child.wait() => {
                    for (seen, path) in read.iter_mut().zip(&files.0[1..]) {
                        seen.tell_new(path, live, true);
                    }
                    break s;
                }
                () = tokio::time::sleep(READ_EVERY) => {
                    for (seen, path) in read.iter_mut().zip(&files.0[1..]) {
                        seen.tell_new(path, live, false);
                    }
                }
            }
        }
    };
    let status = tokio::time::timeout(limit, wait)
        .await
        .map_err(|_| GitError::Timeout)?
        .map_err(|e| GitError::Failed(e.to_string()))?;
    files.1 = true;
    // Owned: what git wrote, read once it ended, in words.
    let text = |path: &Path| {
        std::fs::read(path)
            .map(|b| String::from_utf8_lossy(&b).into_owned())
            .map_err(sys)
    };
    let (stdout, stderr) = (text(&files.0[1])?, text(&files.0[2])?);
    if status.success() {
        Ok(stdout)
    } else if stderr.trim().is_empty() {
        Err(GitError::Failed(clean(&stdout)))
    } else {
        Err(GitError::Failed(clean(&stderr)))
    }
}

/// How far one of git's files was read, and the line begun past it.
#[derive(Default)]
struct Seen {
    at: u64,
    part: Vec<u8>,
}

impl Seen {
    /// Tells each line written to `path` since it was last read (`last`: git ended, the line it
    /// left unended too).
    fn tell_new(&mut self, path: &Path, live: Live<'_>, last: bool) {
        use std::io::{Read, Seek};
        let Ok(mut file) = std::fs::File::open(path) else {
            return;
        };
        if file.seek(std::io::SeekFrom::Start(self.at)).is_err() {
            return;
        }
        let before = self.part.len();
        let Ok(n) = file.read_to_end(&mut self.part) else {
            return;
        };
        self.at += n as u64;
        if self.part.len() == before && !last {
            return;
        }
        let mut lines = self.part.split_inclusive(|b| *b == b'\n').peekable();
        let mut kept = 0;
        while let Some(line) = lines.next() {
            let ended = line.ends_with(b"\n");
            if !ended && !last && lines.peek().is_none() {
                break;
            }
            tell(&String::from_utf8_lossy(line), live);
            kept += line.len();
        }
        self.part.drain(..kept);
    }
}

/// Whether a git a1pa left to run on alone in the git folder `git_dir` (an a1pa closed, or one
/// that ended, while it ran) still runs: its files are still held. Those of one that is over go.
pub(crate) fn left_running(git_dir: &Path) -> bool {
    let Ok(entries) = std::fs::read_dir(git_dir) else {
        return false;
    };
    let mut running = false;
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(stem) = name
            .to_str()
            .filter(|n| n.starts_with(RUN))
            .and_then(|n| n.strip_suffix(".out"))
        else {
            continue;
        };
        if held(&entry.path()) {
            running = true;
            continue;
        }
        for end in ["in", "out", "err"] {
            // Allocated: each file's name, once a run over.
            let _ = std::fs::remove_file(git_dir.join(format!("{stem}.{end}")));
        }
    }
    running
}

/// Whether a git a1pa left to run on alone in `folder`'s repository has been at work longer than
/// `longer` (the moment in its files' name says when it began): one that never ends (a hook
/// that waits for ever) is said, rather than waited for in silence.
pub async fn running_long(folder: &Path, longer: Duration) -> bool {
    let Ok(repo) = crate::find(folder).await else {
        return false;
    };
    let Ok(entries) = std::fs::read_dir(&repo.git_dir) else {
        return false;
    };
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    entries.flatten().any(|entry| {
        let name = entry.file_name();
        let began = name
            .to_str()
            .and_then(|n| n.strip_prefix(RUN)?.strip_suffix(".out"))
            .and_then(|stem| stem.rsplit('-').next()?.parse::<u128>().ok());
        began.is_some_and(|b| now.saturating_sub(b) > longer.as_nanos() && held(&entry.path()))
    })
}

/// Waits, `limit` at most, until no git a1pa left to run on alone in `folder`'s repository still
/// runs (`left_running`): what it writes is never taken for someone's work. Answers whether
/// none does.
pub async fn settle(folder: &Path, limit: Duration) -> bool {
    let Ok(repo) = crate::find(folder).await else {
        return true;
    };
    let until = tokio::time::Instant::now() + limit;
    while left_running(&repo.git_dir) {
        if tokio::time::Instant::now() >= until {
            return false;
        }
        tokio::time::sleep(READ_EVERY).await;
    }
    true
}

/// Whether a run's output at `path` is still open in git: on Windows, it cannot be opened for
/// itself alone; elsewhere, its lock cannot be taken.
#[cfg(windows)]
fn held(path: &Path) -> bool {
    use std::os::windows::fs::OpenOptionsExt;
    /// The system's word for a file another holds open (`ERROR_SHARING_VIOLATION`).
    const SHARED: i32 = 32;
    let alone = std::fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(path);
    matches!(alone, Err(e) if e.raw_os_error() == Some(SHARED))
}

#[cfg(not(windows))]
fn held(path: &Path) -> bool {
    std::fs::File::open(path)
        .is_ok_and(|f| matches!(f.try_lock(), Err(std::fs::TryLockError::WouldBlock)))
}

/// `git -C root args…` run to its end (`run_settled`), for the user, its files in the git folder
/// `git_dir`, `input` its standard input.
pub(crate) async fn git_settled(
    root: &Path,
    git_dir: &Path,
    args: &[&str],
    input: Option<&[u8]>,
) -> Result<String, GitError> {
    let cmd = crate::run::command(root, args, crate::run::Mode::Asked);
    // A test that makes git outlast its time waits less.
    #[cfg(test)]
    let limit = crate::tests_cut::settled_limit().unwrap_or(crate::LOCAL);
    #[cfg(not(test))]
    let limit = crate::LOCAL;
    run_settled(cmd, git_dir, input, limit, &|_| {}).await
}
