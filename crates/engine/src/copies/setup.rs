//! A copy prepared and cleaned up as its repository says: the untracked files `.worktreeinclude`
//! names (gitignore syntax: `.env`, local settings) copied from the repository first, never over a
//! file the copy has, never through a link, `INCLUDED_FILES` files and `INCLUDED_BYTES` at most
//! (a pattern that names `node_modules` copies no gigabytes); then the commands of
//! `.a1pa/worktree.toml`, read as committed at the copy's base commit (a file in the working tree
//! could be anyone's work in progress), each in the copy's folder with `A1PA_SOURCE` set to the
//! repository's:
//!
//! ```toml
//! setup = ["npm install", "cp \"$A1PA_SOURCE/.env.local\" ."]
//! teardown = ["docker compose down"]
//! ```
//!
//! A command that fails is said under the composer (`Made::failed`: why, and the last line it
//! wrote on its error stream) and in the logs, and the next one runs: the copy is the user's to
//! fix, and nothing waits on it. A file that cannot be read is said the same way. Each command
//! runs at most `limit()`, in a shell with no window (Git Bash or `cmd` on Windows, `sh` elsewhere,
//! in a process group of its own), and dies with the app. While a setup runs, the copy is never
//! removed (`Kept::preparing`).

use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde::Deserialize;

use super::{StepFailed, StepWhy, WorkCopy};
use crate::Inner;

/// How long a setup or cleanup command runs at most; in a test (`saver::tested`), as long as a
/// test's wait: the runtime that ends a test waits for the step, so one stalled ten minutes
/// would hold it.
fn limit() -> Duration {
    Duration::from_secs(if crate::saver::tested() { 20 } else { 600 })
}
/// What `.worktreeinclude` brings at most: a few settings files, never a build's output.
const INCLUDED_FILES: usize = 2_000;
const INCLUDED_BYTES: u64 = 256 << 20;
/// The end of a step's error stream kept, for its last line.
const TAIL: usize = 4096;
/// Characters of that line said at most.
const SAID: usize = 160;

/// The file of a repository that says how its copies are prepared and cleaned up.
pub(crate) const FILE: &str = ".a1pa/worktree.toml";
/// The file whose patterns name the untracked files a copy gets.
pub(crate) const INCLUDE: &str = ".worktreeinclude";

/// `.a1pa/worktree.toml`, as read.
#[derive(Debug, Default, Deserialize, PartialEq, Eq)]
pub(crate) struct Steps {
    #[serde(default)]
    pub setup: Vec<String>,
    #[serde(default)]
    pub teardown: Vec<String>,
}

/// The steps a file's text says, or why it cannot be read (the reader's first line).
pub(crate) fn steps_of(text: &str) -> Result<Steps, String> {
    toml::from_str(text).map_err(|e| {
        tracing::warn!("{FILE} could not be read: {e}");
        // Allocated: the reader's words, a line, once.
        let words = e.to_string();
        cut(words.lines().next().unwrap_or_default())
    })
}

/// Copy `copy`: its included files, then its setup. The steps that failed.
/// None when a setup runs in that copy already (asked twice): never two at once. Its record says
/// the setup runs until it ends (`WorkCopy::unprepared`): one cut by a1pa closing runs again at
/// the start.
pub(super) async fn prepare(inner: &Arc<Inner>, copy: &WorkCopy) -> Option<Vec<StepFailed>> {
    let _running = Running::claim(inner, &copy.path)?;
    inner.on_copy(&copy.path, |c| c.unprepared = true);
    let include = copy.repo.join(INCLUDE);
    let rels = match tokio::fs::try_exists(&include).await {
        Ok(true) => alpaa_git::worktree::included(&copy.repo, &include).await,
        _ => Vec::new(),
    };
    if !rels.is_empty() {
        // Owned for the blocking task: the two folders (a few bytes each).
        let (from, to) = (copy.repo.clone(), copy.path.clone());
        let _ = tokio::task::spawn_blocking(move || bring(&from, &to, &rels)).await;
    }
    let failed = match read(copy).await {
        Ok(steps) => run_all(inner, copy, &steps.setup).await,
        Err(failed) => vec![failed],
    };
    inner.on_copy(&copy.path, |c| c.unprepared = false);
    Some(failed)
}

/// What a copy's work no interface asked for came to (a copy given back, made again at the start,
/// or prepared again past a setup cut short): told to each interface, which says it under the
/// composer of each conversation alive in the copy (`EngineEvent::CopyAside`). A setup that went
/// through says nothing; its failures went to the log as they came (`run_all`).
pub(super) fn said_aside(inner: &Inner, copy: &WorkCopy, aside: super::Aside) {
    if aside == super::Aside::Setup(Vec::new()) {
        return;
    }
    // Owned: the event carries the ids (a few).
    let ids: Vec<String> = inner
        .convs
        .lock()
        .iter()
        .filter(|m| m.trashed.is_none() && m.works_in(&copy.path))
        .map(|m| m.id.clone())
        .collect();
    if !ids.is_empty() {
        inner.emit(crate::EngineEvent::CopyAside { ids, aside });
    }
}

/// The copy in `path` counts as being prepared while this lives: it is never removed meanwhile.
struct Running {
    inner: Arc<Inner>,
    path: PathBuf,
}

impl Running {
    /// The copy in `path` claimed for a setup; None when one runs there already.
    fn claim(inner: &Arc<Inner>, path: &Path) -> Option<Running> {
        // Owned: the set and this guard each keep the path (a few bytes) for the setup's time.
        if !inner.copies.preparing.lock().insert(path.to_path_buf()) {
            return None;
        }
        Some(Running {
            // Shared: the guard takes the path out of the set when it goes.
            inner: Arc::clone(inner),
            path: path.to_path_buf(),
        })
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        self.inner.copies.preparing.lock().remove(&self.path);
    }
}

/// Files `rels` of `from` copied into `to`, where `to` has none: regular files only (a link is
/// left out, it could point anywhere), within the caps.
fn bring(from: &Path, to: &Path, rels: &[PathBuf]) {
    let (mut files, mut bytes) = (0usize, 0u64);
    for rel in rels {
        let (src, dst) = (from.join(rel), to.join(rel));
        let Ok(meta) = std::fs::symlink_metadata(&src) else {
            continue;
        };
        if !meta.is_file() || dst.exists() {
            continue;
        }
        if files >= INCLUDED_FILES || bytes + meta.len() > INCLUDED_BYTES {
            tracing::info!("a copy got the first {files} files its .worktreeinclude names");
            return;
        }
        let made = dst
            .parent()
            .map_or(Ok(()), std::fs::create_dir_all)
            .and_then(|()| std::fs::copy(&src, &dst));
        match made {
            Ok(n) => {
                files += 1;
                bytes += n;
            }
            Err(e) => tracing::warn!("a copy did not get {}: {e}", rel.display()),
        }
    }
}

/// Copy `copy`, about to go: its cleanup.
pub(super) async fn clean_up(inner: &Arc<Inner>, copy: &WorkCopy) {
    // A held setup's cleanup is a stranger's code too: it never runs without the user's word.
    if copy.held {
        return;
    }
    // Failures said in the logs only: the copy is going, nobody waits on it.
    if let Ok(steps) = read(copy).await {
        drop(run_all(inner, copy, &steps.teardown).await);
    }
}

/// The steps of `copy`'s repository as committed at its base (a copy made before the base's
/// commit was kept: at its name); none when the file is not there; a failed step naming the file
/// when it cannot be read.
async fn read(copy: &WorkCopy) -> Result<Steps, StepFailed> {
    let at = if copy.at.is_empty() {
        copy.base.as_str()
    } else {
        copy.at.as_str()
    };
    match alpaa_git::worktree::committed(&copy.repo, at, FILE).await {
        Some(text) => steps_of(&text).map_err(|why| StepFailed {
            // Owned: the failure names the file.
            line: FILE.to_string(),
            why: StepWhy::Unreadable(why),
            said: None,
        }),
        None => Ok(Steps::default()),
    }
}

/// `commands`, one after the other, off the runtime's threads (each waits for its program). The
/// ones that failed.
async fn run_all(inner: &Arc<Inner>, copy: &WorkCopy, commands: &[String]) -> Vec<StepFailed> {
    if commands.is_empty() {
        return Vec::new();
    }
    // Owned for the blocking task, which outlives this call: a few short strings and paths.
    let (shell, repo, dir, commands) = (
        shell(&inner.paths.data),
        copy.repo.clone(),
        copy.path.clone(),
        commands.to_vec(),
    );
    tokio::task::spawn_blocking(move || {
        // Allocated: a failure per step that failed, said under the composer (most often none).
        let mut failed = Vec::new();
        for line in commands {
            if let Err((why, said)) = run_one(&shell, &line, &repo, &dir) {
                tracing::warn!("a copy's step did not go through: {why:?}");
                failed.push(StepFailed { line, why, said });
            }
        }
        failed
    })
    .await
    // A task that panicked ran nothing more: said as a setup cut short.
    .unwrap_or_else(|_| {
        vec![StepFailed {
            line: String::new(),
            why: StepWhy::Lost,
            said: None,
        }]
    })
}

/// The shell a step runs in: Git Bash on Windows, else `cmd` (None); `/bin/sh` elsewhere.
pub(crate) fn shell(data: &Path) -> Option<PathBuf> {
    if cfg!(windows) {
        crate::shell::git_bash(data)
    } else {
        // Owned: a path, once per setup.
        Some("/bin/sh".into())
    }
}

/// One step: `line` in `dir`, `A1PA_SOURCE` set to `repo`, with no window, in a process group of
/// its own, guarded to die with the app, ended past `limit()`. Why it failed, and the last line it
/// wrote on its error stream.
fn run_one(
    shell: &Option<PathBuf>,
    line: &str,
    repo: &Path,
    dir: &Path,
) -> Result<(), (StepWhy, Option<String>)> {
    use std::process::{Command, Stdio};
    let mut cmd = match shell {
        Some(sh) => {
            let mut cmd = Command::new(sh);
            cmd.arg("-c").arg(line);
            cmd
        }
        None => windows_cmd(line),
    };
    cmd.current_dir(dir)
        .env("A1PA_SOURCE", repo)
        .envs(alpaa_connectors::login_env().iter().map(|(k, v)| (k, v)))
        // Git takes long paths in the copy, deep in the data folder.
        .envs(alpaa_connectors::deep_env(dir))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // CREATE_NO_WINDOW: no console flashes for it.
        cmd.creation_flags(0x0800_0000);
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        // Its own group: what it starts (an install's children) ends with it.
        cmd.process_group(0);
    }
    // Allocated: the system's words, on a failure only.
    let mut child = cmd
        .spawn()
        .map_err(|e| (StepWhy::Start(e.to_string()), None))?;
    alpaa_connectors::guard_process(&child);
    let tail = child.stderr.take().map(Tail::read);
    let end = Instant::now() + limit();
    let done = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Ok(status),
            Ok(None) if Instant::now() < end => std::thread::sleep(Duration::from_millis(100)),
            Ok(None) => {
                end_group(&mut child);
                break Err(StepWhy::TooLong);
            }
            // Allocated: as above.
            Err(e) => break Err(StepWhy::Start(e.to_string())),
        }
    };
    alpaa_connectors::release_process(&child);
    let said = || tail.and_then(Tail::last_line);
    match done {
        Ok(s) if s.success() => Ok(()),
        Ok(s) => Err((StepWhy::Exit(s.code()), said())),
        Err(why) => Err((why, said())),
    }
}

/// What a step writes on its error stream, read on a thread of its own as it comes (the pipe never
/// fills and holds the step), its last `TAIL` bytes kept.
struct Tail {
    kept: Arc<parking_lot::Mutex<Vec<u8>>>,
    ended: std::sync::mpsc::Receiver<()>,
}

impl Tail {
    fn read(mut from: std::process::ChildStderr) -> Tail {
        // Shared: the reading thread writes it, the step's end reads it.
        let kept = Arc::new(parking_lot::Mutex::new(Vec::with_capacity(TAIL)));
        let (tx, ended) = std::sync::mpsc::channel();
        let into = Arc::clone(&kept);
        std::thread::spawn(move || {
            let mut buf = [0u8; 1024];
            while let Ok(n) = from.read(&mut buf) {
                if n == 0 {
                    break;
                }
                let mut k = into.lock();
                k.extend_from_slice(&buf[..n]);
                let over = k.len().saturating_sub(TAIL);
                k.drain(..over);
            }
            let _ = tx.send(());
        });
        Tail { kept, ended }
    }

    /// Its last line with words, once the step ended: what the stream still had comes within a
    /// moment; what the step left running (which may hold the pipe for hours) is not waited for.
    fn last_line(self) -> Option<String> {
        let _ = self.ended.recv_timeout(Duration::from_millis(200));
        let kept = self.kept.lock();
        let text = String::from_utf8_lossy(&kept);
        text.lines()
            .rev()
            .map(str::trim)
            .find(|l| !l.is_empty())
            .map(cut)
    }
}

/// A line of a program's words, `SAID` characters at most.
fn cut(line: &str) -> String {
    match line.char_indices().nth(SAID) {
        // Allocated: the line said, once.
        Some((at, _)) => format!("{}…", &line[..at]),
        // Owned: as above.
        None => line.to_string(),
    }
}

/// `cmd /C line` on Windows, the line handed as it is (Rust's quoting would mangle a quoted
/// command); never used elsewhere.
pub(crate) fn windows_cmd(line: &str) -> std::process::Command {
    let mut cmd = std::process::Command::new("cmd");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.raw_arg("/C").raw_arg(line);
    }
    #[cfg(not(windows))]
    cmd.arg("/C").arg(line);
    cmd
}

/// A step past its time ends, with what it started (its group, on Unix; on Windows the job the
/// app holds ends them with it).
fn end_group(child: &mut std::process::Child) {
    #[cfg(unix)]
    {
        // `kill` on the group: no libc call to keep here. Allocated: its argument, once.
        let _ = std::process::Command::new("kill")
            .args(["-KILL", "--", &format!("-{}", child.id())])
            .status();
    }
    let _ = child.kill();
    let _ = child.wait();
}
