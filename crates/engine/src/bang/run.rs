//! A command's run: its process, started in the user's shell with no window, in a process group
//! of its own and guarded to die with the app; its output read as it comes (its head and its end
//! kept, the middle counted); shown near the composer once it has run a moment (a quick
//! `git status` never flashes there); its end, looked at on a thread of its own, logged through
//! the conversation's mail.

use std::collections::HashMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use alpaa_core::{BoxFuture, Job, JobControl, JobKind};
use parking_lot::Mutex;

use super::SOURCE;
use super::kept::Kept;
use super::prompt::{self, Ended};
use crate::Inner;

/// How long a command runs before it shows near the composer.
const SHOW: Duration = Duration::from_millis(400);
/// How often a run's end is looked for.
const TICK: Duration = Duration::from_millis(50);
/// How long an end waits for its output's last bytes, and a stop for the process to end.
const DRAIN_WAIT: Duration = Duration::from_millis(300);
const STOP_WAIT: Duration = Duration::from_secs(2);
/// Past this many bytes, a line for Git Bash goes in a file (a longer command line breaks:
/// measured on 2026-11-09, docs/CONNECTORS.md §6.10).
const LONG_LINE: usize = 3 * 1024;

/// Every conversation's commands at work.
#[derive(Default)]
pub(crate) struct Shells {
    next: AtomicU64,
    /// Shared: the background work keeps each conversation's list as its control (`jobs`).
    by_chat: Mutex<HashMap<String, Arc<Running>>>,
    /// The clients' calls whose commands this run started and has not reported the end of: a
    /// trace of theirs in a meta is this run's own, not one an earlier run left (`Meta::ran`).
    calls: Mutex<std::collections::HashSet<(u64, u64)>>,
}

/// One conversation's commands at work, and how the front ends act on them (`JobControl`).
#[derive(Default)]
struct Running {
    /// Shared: each run's watcher and readers hold it too.
    runs: Mutex<Vec<Arc<Run>>>,
}

/// One command at work.
struct Run {
    /// Its id among the conversation's, as the front ends name its job.
    n: u64,
    /// The file its long line was written to, for Git Bash to read; removed at its end.
    script: Mutex<Option<PathBuf>>,
    command: String,
    dir: Mutex<PathBuf>,
    since: i64,
    out: Mutex<Kept>,
    readers: AtomicUsize,
    child: Mutex<Option<std::process::Child>>,
    stopped: AtomicBool,
    /// Told to the front ends (it ran past `SHOW`).
    shown: AtomicBool,
    /// Its end posted to the conversation's mail: once, by its watcher or by the engine letting
    /// the folder go, whichever comes first.
    reported: AtomicBool,
    /// The client's call that ran it (`chat::again`): in the meta while it runs, then with its end.
    from: Option<(u64, u64)>,
}

impl Running {
    /// The run a front end's job id names (its number among the conversation's).
    fn named(&self, job: &str) -> Option<Arc<Run>> {
        let n: u64 = job.parse().ok()?;
        // Shared: acted on past the list's lock.
        self.runs.lock().iter().find(|r| r.n == n).map(Arc::clone)
    }
}

impl JobControl for Running {
    fn stop(&self, job: &str) {
        let run = self.named(job);
        if let Some(run) = run {
            // Off the caller's thread: ending a tree reads the process list.
            std::thread::spawn(move || run.kill());
        }
    }

    fn output(&self, job: &str) -> BoxFuture<'static, Option<String>> {
        let out = self.named(job).map(|r| r.out.lock().shown());
        Box::pin(async move { out })
    }
}

impl Run {
    /// Stops it, with all it started, and waits a moment for it to end; its end is logged as
    /// stopped by the thread that watches it.
    fn kill(&self) {
        let mut child = self.child.lock();
        let Some(c) = child.as_mut() else {
            // Stop requested while the working directory or process is still starting: the
            // launcher checks `stopped` before and after `spawn` under `self.child`.
            self.stopped.store(true, Ordering::SeqCst);
            return;
        };
        // Ended already, on its own: its end is its own, and its process id may be another's by
        // now.
        if !matches!(c.try_wait(), Ok(None)) {
            return;
        }
        self.stopped.store(true, Ordering::SeqCst);
        alpaa_connectors::end_tree(c.id());
        let _ = c.kill();
        let end = Instant::now() + STOP_WAIT;
        while Instant::now() < end && matches!(c.try_wait(), Ok(None)) {
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    /// The front ends' job for it: the command's first line.
    fn job(&self) -> Job {
        let mut lines = self.command.lines();
        let first = lines.next().unwrap_or_default();
        let what = match lines.next() {
            // Allocated: the first line marked as cut, a short text.
            Some(_) => format!("{first} …"),
            // Owned: the job keeps its line.
            None => first.to_string(),
        };
        Job {
            // Allocated: a short id, once per telling.
            id: self.n.to_string(),
            kind: JobKind::Command,
            what,
            since: self.since,
            agent: None,
        }
    }
}

impl Shells {
    /// Whether this run started the command of client call `call` and has not reported its end.
    pub(crate) fn has_call(&self, call: &(u64, u64)) -> bool {
        self.calls.lock().contains(call)
    }

    /// Every command of conversation `id` stopped.
    pub(crate) fn stop_all(&self, id: &str) {
        let Some(running) = self.by_chat.lock().get(id).map(Arc::clone) else {
            return;
        };
        // Shared: stopped off the caller's thread, past the lock.
        let runs: Vec<Arc<Run>> = running.runs.lock().iter().map(Arc::clone).collect();
        if runs.is_empty() {
            return;
        }
        // Off the caller's thread: ending a tree reads the process list.
        std::thread::spawn(move || {
            for run in runs {
                run.kill();
            }
        });
    }
}

/// Command `command` of conversation `id`, started in its working folder (resolved and spawned
/// off the caller's thread so the UI thread never blocks on filesystem or process I/O).
pub(super) fn start(inner: &Arc<Inner>, id: &str, command: &str, from: Option<(u64, u64)>) {
    let n = inner.shells.next.fetch_add(1, Ordering::Relaxed);
    if let Some(call) = from {
        inner.shells.calls.lock().insert(call);
        // The call in the meta, and the meta written, before the command starts: a host that
        // crashes past this point leaves the next one a trace, and a call sent again there runs
        // nothing twice (`chat::again`).
        inner.convs.lock().update(id, |m| m.ran.push(call));
        let meta = inner.convs.lock().dir(id).join("meta.json");
        let _ = inner.saver.flush_path(&meta);
    }
    // Initial display directory (pure, no I/O) in case the run is stopped before resolution ends.
    let initial_dir = inner
        .convs
        .lock()
        .get(id)
        .and_then(|m| m.folders.first().cloned())
        .unwrap_or_else(|| inner.default_work_dir_path());
    let run = Arc::new(Run {
        n,
        script: Mutex::new(None),
        // Owned: the run outlives the caller's borrow.
        command: command.to_string(),
        dir: Mutex::new(initial_dir),
        since: crate::conversations::now_ms(),
        // The whole output written aside past what a message keeps, in the store's own folder
        // (a crash leaves a scratch file its sweep takes away).
        out: Mutex::new(Kept::spilling_to(inner.files.scratch())),
        readers: AtomicUsize::new(0),
        child: Mutex::new(None),
        stopped: AtomicBool::new(false),
        shown: AtomicBool::new(false),
        reported: AtomicBool::new(false),
        from,
    });
    {
        // Registered synchronously so `stop_all` and `Shells::leave` observe the run even while
        // its folder is being resolved or its child is spawning.
        let mut all = inner.shells.by_chat.lock();
        let running = all.entry(id.to_string()).or_default();
        running.runs.lock().push(Arc::clone(&run));
    }
    // Shared with the async launcher; id owned past the caller's borrow.
    let (inner_task, id_owned) = (Arc::clone(inner), id.to_string());
    inner.rt.spawn(async move {
        let dir = inner_task
            .resolve_working_dir(&id_owned)
            .await
            .unwrap_or_else(|| inner_task.default_work_dir_path());
        // Cloned once: `run.dir` keeps the resolved path for reporting while `dir` moves to spawn.
        *run.dir.lock() = dir.clone();
        if run.stopped.load(Ordering::SeqCst) || inner_task.leaving() {
            ended(&inner_task, &id_owned, &run, Ended::Stopped);
            return;
        }
        let shell = shell(&inner_task);
        // A long line for Git Bash goes in a file it reads, gone with the run.
        let script = match &shell {
            Interpreter::Posix(_) if cfg!(windows) && run.command.len() > LONG_LINE => {
                // Allocated: the file's path, once per long command.
                let file = inner_task
                    .paths
                    .data
                    .join("commands")
                    .join(format!("{n}.sh"));
                let made = match file.parent() {
                    Some(parent) => tokio::fs::create_dir_all(parent).await,
                    None => Ok(()),
                };
                let written = match made {
                    Ok(()) => tokio::fs::write(&file, &run.command).await,
                    Err(e) => Err(e),
                };
                match written {
                    Ok(()) => Some(file),
                    Err(e) => {
                        tracing::warn!("{}: {e}", file.display());
                        None
                    }
                }
            }
            _ => None,
        };
        if let Some(ref file) = script {
            // Cloned once: `report` removes the temporary script file on exit.
            *run.script.lock() = Some(file.clone());
        }
        if run.stopped.load(Ordering::SeqCst) || inner_task.leaving() {
            ended(&inner_task, &id_owned, &run, Ended::Stopped);
            return;
        }
        // Shared with the blocking spawn so the tokio worker thread never stalls on `cmd.spawn()`.
        let run_spawn = Arc::clone(&run);
        let spawned = tokio::task::spawn_blocking(move || {
            spawn(&shell, &run_spawn.command, script.as_deref(), &dir)
        })
        .await;
        match spawned {
            Ok(Ok(mut child)) => {
                // Held across the stopped check so `Run::kill()` cannot race with installation.
                let mut slot = run.child.lock();
                if run.stopped.load(Ordering::SeqCst) || inner_task.leaving() {
                    drop(slot);
                    let _ = tokio::task::spawn_blocking(move || {
                        alpaa_connectors::end_tree(child.id());
                        let _ = child.kill();
                        let _ = child.wait();
                    })
                    .await;
                    ended(&inner_task, &id_owned, &run, Ended::Stopped);
                    return;
                }
                // Shared: each reader adds to the run's output.
                if let Some(out) = child.stdout.take() {
                    read_into(out, Arc::clone(&run));
                }
                if let Some(err) = child.stderr.take() {
                    read_into(err, Arc::clone(&run));
                }
                *slot = Some(child);
                drop(slot);
                // Shared with the thread that watches it.
                watch(inner_task, id_owned, run);
            }
            Ok(Err(e)) => {
                tracing::info!("conversation {id_owned}: a command did not start: {e}");
                // Allocated: the system's words, on a failure only.
                let why = e.to_string();
                ended(&inner_task, &id_owned, &run, Ended::Unstarted(&why));
            }
            Err(e) => {
                tracing::info!("conversation {id_owned}: a command launcher ended: {e}");
                // Allocated: the join error's words, on a failure only.
                let why = e.to_string();
                ended(&inner_task, &id_owned, &run, Ended::Unstarted(&why));
            }
        }
    });
}

/// The shell a command runs in: on Windows the agents' (Git Bash unless the user picked
/// PowerShell; `cmd` while Git Bash is not there yet), elsewhere the user's own (`$SHELL`, else
/// `/bin/sh`). Written for the keeper of a background command (`longrun`), which runs it so too.
#[derive(Debug, serde::Serialize, serde::Deserialize)]
pub(crate) enum Interpreter {
    Posix(PathBuf),
    Cmd,
    PowerShell,
}

pub(crate) fn shell(inner: &Inner) -> Interpreter {
    if cfg!(windows) {
        if inner.config.read().agent_shell == crate::config::AgentShell::PowerShell {
            return Interpreter::PowerShell;
        }
        return match crate::shell::git_bash(&inner.paths.data) {
            Some(bash) => Interpreter::Posix(bash),
            None => Interpreter::Cmd,
        };
    }
    let own = std::env::var_os("SHELL")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute() && p.is_file());
    // Owned: a path, once per command.
    Interpreter::Posix(own.unwrap_or_else(|| "/bin/sh".into()))
}

/// A line in its shell, in its folder, reading nothing and showing no window.
/// script: a long line written to a file, which the shell reads (Git Bash breaks a command
/// line past a few kilobytes).
pub(crate) fn command(
    shell: &Interpreter,
    line: &str,
    script: Option<&Path>,
    dir: &Path,
) -> std::process::Command {
    let mut cmd = match shell {
        Interpreter::Posix(sh) => {
            let mut cmd = std::process::Command::new(sh);
            match script {
                Some(file) => cmd.arg(file),
                None => cmd.arg("-c").arg(line),
            };
            cmd
        }
        // Its words in UTF-8, read as such, not in the console's code page.
        // Allocated: the line, once per command.
        Interpreter::Cmd => crate::copies::setup::windows_cmd(&format!("chcp 65001>nul & {line}")),
        Interpreter::PowerShell => {
            use base64::Engine as _;
            // Its output in UTF-8, read as such, no progress bars, and a program's own exit code
            // as its end (PowerShell ends 1 on any failure); the line handed whole, never
            // requoted. Allocated: the script and its encoding, once per command.
            let script = format!(
                "[Console]::OutputEncoding = [Text.Encoding]::UTF8\n$ProgressPreference = 'SilentlyContinue'\n{line}\nif ($LASTEXITCODE) {{ exit $LASTEXITCODE }}"
            );
            let wide: Vec<u8> = script.encode_utf16().flat_map(u16::to_le_bytes).collect();
            let mut cmd = std::process::Command::new("powershell");
            cmd.args([
                "-NoLogo",
                "-NoProfile",
                "-NonInteractive",
                "-EncodedCommand",
            ])
            .arg(base64::engine::general_purpose::STANDARD.encode(wide));
            cmd
        }
    };
    cmd.current_dir(dir).stdin(std::process::Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // CREATE_NO_WINDOW: a hidden console of its own, which all it starts shares.
        cmd.creation_flags(0x0800_0000);
    }
    cmd
}

/// The user's command started, with the login shell's variables.
fn spawn(
    shell: &Interpreter,
    line: &str,
    script: Option<&Path>,
    dir: &Path,
) -> std::io::Result<std::process::Child> {
    use std::process::Stdio;
    let mut cmd = command(shell, line, script, dir);
    cmd.envs(alpaa_connectors::login_env().iter().map(|(k, v)| (k, v)))
        // Git fails in its own words rather than wait on a prompt nobody sees.
        .env("GIT_TERMINAL_PROMPT", "0")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        unsafe extern "C" {
            /// The C library's, which the standard library links on every Unix.
            fn setsid() -> i32;
        }
        // A session of its own, so a group of its own (what it starts ends with it) and no
        // terminal: a command that reaches for one (`sudo`, `ssh` asking a password) fails at
        // once in its own words, rather than wait stopped until a Stop, or write over the
        // terminal a1pa-tui draws in.
        // SAFETY: `setsid` only, between fork and exec, which is async-signal-safe.
        unsafe {
            cmd.pre_exec(|| match setsid() {
                -1 => Err(std::io::Error::last_os_error()),
                _ => Ok(()),
            });
        }
    }
    let child = cmd.spawn()?;
    alpaa_connectors::guard_process(&child);
    Ok(child)
}

/// `from` read into the run's output as it comes, on a thread of its own (the pipe never fills
/// and holds the process).
fn read_into(mut from: impl Read + Send + 'static, run: Arc<Run>) {
    run.readers.fetch_add(1, Ordering::SeqCst);
    std::thread::spawn(move || {
        let mut buf = [0u8; 4096];
        while let Ok(n) = from.read(&mut buf) {
            if n == 0 {
                break;
            }
            run.out.lock().add(&buf[..n]);
        }
        run.readers.fetch_sub(1, Ordering::SeqCst);
    });
}

/// The run's end looked for on a thread of its own; past `SHOW`, it shows near the composer.
fn watch(inner: Arc<Inner>, id: String, run: Arc<Run>) {
    std::thread::spawn(move || {
        let since = Instant::now();
        loop {
            let status = run.child.lock().as_mut().map_or(Ok(None), |c| c.try_wait());
            match status {
                Ok(Some(status)) => {
                    if let Some(child) = run.child.lock().as_ref() {
                        alpaa_connectors::release_process(child);
                    }
                    // Its last words read before its end is logged (a test's summary line).
                    let drain = Instant::now() + DRAIN_WAIT;
                    while run.readers.load(Ordering::SeqCst) > 0 && Instant::now() < drain {
                        std::thread::sleep(Duration::from_millis(10));
                    }
                    let end = match (run.stopped.load(Ordering::SeqCst), status.code()) {
                        (true, _) => Ended::Stopped,
                        (false, Some(code)) => Ended::Code(code),
                        (false, None) => Ended::NoCode,
                    };
                    ended(&inner, &id, &run, end);
                    return;
                }
                Ok(None) => {}
                Err(e) => {
                    tracing::warn!("conversation {id}: a command's end not read: {e}");
                    ended(&inner, &id, &run, Ended::NoCode);
                    return;
                }
            }
            if since.elapsed() >= SHOW && !run.shown.swap(true, Ordering::SeqCst) {
                tell(&inner, &id);
            }
            std::thread::sleep(TICK);
        }
    });
}

/// Conversation `id`'s commands shown to every front end (those past `SHOW`), in the order
/// started; told under the list's lock, so two tellings never cross.
fn tell(inner: &Arc<Inner>, id: &str) {
    let Some(running) = inner.shells.by_chat.lock().get(id).map(Arc::clone) else {
        return;
    };
    let runs = running.runs.lock();
    let jobs: Vec<Job> = runs
        .iter()
        .filter(|r| r.shown.load(Ordering::SeqCst))
        .map(|r| r.job())
        .collect();
    // Shared: the background work keeps the control while the conversation shows its commands.
    let control: Arc<dyn JobControl> = Arc::clone(&running) as Arc<dyn JobControl>;
    inner.jobs_told(id, SOURCE, jobs, control);
}

/// Run `run` of conversation `id` ended as `end`: out of the list (and of the front ends', if it
/// showed there), its message posted to the conversation's mail and delivered at once.
fn ended(inner: &Arc<Inner>, id: &str, run: &Arc<Run>, end: Ended<'_>) {
    let running = inner.shells.by_chat.lock().get(id).map(Arc::clone);
    if let Some(running) = running {
        let empty = {
            let mut runs = running.runs.lock();
            runs.retain(|r| r.n != run.n);
            runs.is_empty()
        };
        if run.shown.load(Ordering::SeqCst) {
            tell(inner, id);
        }
        if empty {
            let mut all = inner.shells.by_chat.lock();
            if all
                .get(id)
                .is_some_and(|r| Arc::ptr_eq(r, &running) && r.runs.lock().is_empty())
            {
                all.remove(id);
            }
        }
    }
    report(inner, id, run, end);
}

/// Run `run`'s end posted to conversation `id`'s mail, once: delivered at once, or, while the
/// engine lets the folder go, kept in the meta for the next engine (`mail::recover`).
fn report(inner: &Arc<Inner>, id: &str, run: &Run, end: Ended<'_>) {
    if run.reported.swap(true, Ordering::SeqCst) {
        return;
    }
    if let Some(file) = run.script.lock().take() {
        let _ = std::fs::remove_file(file);
    }
    let (output, aside) = {
        let mut out = run.out.lock();
        let (output, cut) = out.text();
        (output, out.take_aside().map(|a| (a, cut)))
    };
    // Written once, at the command's end, on its watcher's thread or as the engine leaves, out
    // of the output's lock: a front end reading its end never waits on the copy.
    let kept = aside.and_then(|(a, cut)| a.keep(&inner.files, cut));
    let kept = kept.as_ref().map(|k| (k.link.as_str(), k.left_out));
    // Cloned out of the lock so formatting does not hold `run.dir`.
    let dir = run.dir.lock().clone();
    let text = prompt::report(&dir, &run.command, end, &output, kept);
    let posted = inner.post_mail_from(id, text, run.from);
    if let Some(call) = &run.from {
        inner.shells.calls.lock().remove(call);
    }
    if posted && !inner.leaving() {
        crate::subchats::mail::arm(inner, id, Duration::ZERO);
    }
}

impl Shells {
    /// The engine lets the folder go (a quit, a handover): every command stops, and its end goes
    /// to its conversation's meta now, for the next engine to log; none is left running where
    /// this engine can no longer stop it, nor writes a meta that is another's from now on.
    pub(crate) fn leave(&self, inner: &Arc<Inner>) {
        // Copied: the runs, stopped past the lists' locks (ending a tree reads the process
        // list); the ids, a few short ones.
        let all: Vec<(String, Vec<Arc<Run>>)> = self
            .by_chat
            .lock()
            .iter()
            .map(|(id, r)| (id.clone(), r.runs.lock().iter().map(Arc::clone).collect()))
            .collect();
        for (id, runs) in all {
            for run in runs {
                run.kill();
                let end = match run.stopped.load(Ordering::SeqCst) {
                    true => Ended::Stopped,
                    false => run
                        .child
                        .lock()
                        .as_mut()
                        .and_then(|c| c.try_wait().ok().flatten())
                        .and_then(|s| s.code())
                        .map_or(Ended::NoCode, Ended::Code),
                };
                report(inner, &id, &run, end);
            }
        }
    }
}
