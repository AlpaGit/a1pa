//! Claude Code's work in the background (docs/CONNECTORS.md §6.15), as its `stream-json` tells it
//! (checked against Claude Code 2.1.322): `system`/`background_tasks_changed` gives the whole live
//! set at each change (its `task_type`: `local_bash` for a command, `shell_kind` `monitor` for a
//! watch, `monitor_ws` and `monitor_mcp` for other watches, `local_agent` and `local_workflow`
//! for its own subagents; an `ambient` one is its own housekeeping, left out); `task_started`
//! may come before it, for one started in the background; `task_notification` says how one
//! ended (`completed`, `failed`, `stopped`), with a summary and the file its output went to.
//! Three control requests act on them: `stop_task`, `get_task_output` (the last 8 KiB the command
//! wrote) and `interrupt` (a turn of Claude Code's own).
//!
//! A turn that ends while work runs keeps its process (`hold`): in print mode Claude Code waits
//! for its background work once its input is done, and takes turns of its own on what comes of
//! it, unseen by the conversation. Held, the process stays while its work lives; a turn of its
//! own is interrupted at once; its subagents' messages are left to them, and what they ask goes
//! to the conversation as during a turn. Each piece of work that ends by itself (or that Claude
//! Code stopped, not the user) goes to the conversation as a report as soon as the end of its
//! output is read (`ToolHost::job_ended`), which opens a turn of a1pa's; work the process takes
//! with it when it exits is reported cut. Once nothing runs and every report is out, the process
//! goes (itself alone: what a finished command left running survives the call, as with any
//! call, and dies with the app).

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use alpaa_core::{BoxFuture, Job, JobControl, JobKind, Mode, ToolHost};

use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncSeekExt, BufReader, Lines};
use tokio::process::{Child, ChildStdout};
use tokio::sync::mpsc::UnboundedSender;
use tokio::sync::oneshot;
use tokio::task::JoinHandle;
use tokio::time::Instant;

use super::asking::Asking;
use super::claude_ask::{self, on_control};

/// The prefix of our requests' ids: their answers are ours to route.
const ASKED: &str = "a1pa-job-";
/// How long an output read waits for its answer.
const OUTPUT_WAIT: Duration = Duration::from_secs(5);
/// How long a job gone from the set waits for the notification that says how it ended (the two
/// messages may come in either order).
const GRACE: Duration = Duration::from_secs(1);
/// How often a held process with nothing running looks again at its reports and its grace.
const LOOK: Duration = Duration::from_millis(100);
/// How much of a command's output a report carries (its end), and how much of its file is read
/// for it (more: escape sequences and progress lines go).
const REPORT_TAIL: usize = 2_000;
const FILE_TAIL: u64 = 16 * 1024;

/// Numbers the processes that tell work: the engine keeps each one's set apart.
static SOURCES: AtomicU64 = AtomicU64::new(1);

/// How a piece of work ended, for its report.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Ending {
    Finished,
    Failed,
    /// Stopped by Claude Code itself (its time limit), never by the user.
    Stopped,
    /// Gone with Claude Code's process.
    Cut,
}

/// A piece of work that ended, for its report.
#[derive(Debug, PartialEq)]
pub(crate) struct Ended {
    pub id: String,
    pub kind: JobKind,
    pub what: String,
    pub ending: Ending,
    pub summary: String,
    pub output_file: Option<String>,
}

/// What the stream told of the background work so far.
#[derive(Default)]
pub(crate) struct Jobs {
    live: Vec<Job>,
    /// Every job told in the background, as last told: a later set keeps its start, a
    /// notification that comes once it left the set still knows its kind and words, and one of
    /// work the turn waited on (never in the background) is the turn's own, never a report.
    known: HashMap<String, Job>,
    /// Gone from the set before their notification said how they ended.
    unsaid: HashSet<String>,
    /// Stopped by the user, through `Control`: never reported.
    stopped: Arc<Mutex<HashSet<String>>>,
    /// Ended while the process is held, oldest first.
    ended: Vec<Ended>,
    holding: bool,
    changed: bool,
}

/// What kind of work a set's entry or a start names.
fn kind_of(task: &Value) -> JobKind {
    match task["task_type"].as_str().unwrap_or_default() {
        "local_bash" if task["shell_kind"] == "monitor" => JobKind::Monitor,
        "local_bash" => JobKind::Command,
        "monitor_ws" | "monitor_mcp" => JobKind::Monitor,
        "local_agent" | "local_workflow" | "remote_agent" => JobKind::Agent,
        _ => JobKind::Other,
    }
}

impl Jobs {
    /// Reads one `system` message of the stream, at `now` (ms since the epoch).
    pub(crate) fn read(&mut self, msg: &Value, now: i64) {
        match msg["subtype"].as_str().unwrap_or_default() {
            "background_tasks_changed" => {
                let tasks = msg["tasks"]
                    .as_array()
                    .map(Vec::as_slice)
                    .unwrap_or_default();
                // Allocated: the set told, which replaces the one kept.
                let live: Vec<Job> = tasks
                    .iter()
                    .filter(|t| t["ambient"] != true)
                    .filter_map(|t| self.job(t, now))
                    .collect();
                for gone in self
                    .live
                    .iter()
                    .filter(|j| !live.iter().any(|l| l.id == j.id))
                {
                    // Owned: kept until its notification comes, a few bytes.
                    self.unsaid.insert(gone.id.clone());
                }
                if live != self.live {
                    self.live = live;
                    self.changed = true;
                }
            }
            "task_started" if msg["is_backgrounded"] == true => {
                if let Some(job) = self.job(msg, now)
                    && !self.live.iter().any(|j| j.id == job.id)
                {
                    self.live.push(job);
                    self.changed = true;
                }
            }
            "task_notification" => self.notified(msg),
            _ => {}
        }
    }

    /// A notification: how one piece of work ended.
    fn notified(&mut self, msg: &Value) {
        let Some(id) = msg["task_id"].as_str() else {
            return;
        };
        self.unsaid.remove(id);
        if let Some(k) = self.live.iter().position(|j| j.id == id) {
            self.live.remove(k);
            self.changed = true;
        }
        let Some(job) = self.known.get(id) else {
            return;
        };
        let by_user = lock(&self.stopped).contains(id);
        if !self.holding || by_user {
            return;
        }
        let ending = match msg["status"].as_str().unwrap_or_default() {
            "failed" => Ending::Failed,
            "stopped" => Ending::Stopped,
            _ => Ending::Finished,
        };
        self.ended.push(Ended {
            // Owned: the report outlives the message and the set.
            id: id.to_string(),
            kind: job.kind,
            what: job.what.clone(),
            ending,
            summary: text(msg, "summary"),
            output_file: msg["output_file"].as_str().map(str::to_string),
        });
    }

    /// The process exited: what still ran went with it.
    fn cut(&mut self) {
        let live = std::mem::take(&mut self.live);
        let unsaid = std::mem::take(&mut self.unsaid);
        self.changed |= !live.is_empty();
        let by_user = lock(&self.stopped).clone();
        for job in live.into_iter().chain(
            unsaid
                .iter()
                .filter_map(|id| self.known.get(id))
                // Cloned: a few short strings, once per job cut.
                .cloned()
                .collect::<Vec<_>>(),
        ) {
            if !by_user.contains(&job.id) {
                self.ended.push(Ended {
                    id: job.id,
                    kind: job.kind,
                    what: job.what,
                    ending: Ending::Cut,
                    summary: String::new(),
                    output_file: None,
                });
            }
        }
    }

    /// A job as `task` names it, its start the first time it was told.
    fn job(&mut self, task: &Value, now: i64) -> Option<Job> {
        let id = task["task_id"].as_str()?;
        let job = Job {
            // Owned: the job told, which the engine keeps.
            id: id.to_string(),
            kind: kind_of(task),
            what: text(task, "description"),
            since: self.known.get(id).map_or(now, |j| j.since),
        };
        // Cloned: kept by id past the set (a few short strings, once a message).
        self.known.insert(job.id.clone(), job.clone());
        Some(job)
    }

    /// The live set, when it changed since the last call.
    pub(crate) fn take_changed(&mut self) -> Option<Vec<Job>> {
        // Cloned: the engine keeps the set it is told; this keeps its own to compare.
        std::mem::take(&mut self.changed).then(|| self.live.clone())
    }

    pub(crate) fn live(&self) -> &[Job] {
        &self.live
    }

    /// What the user stopped, shared with the control that stops it (on another task).
    fn stopped(&self) -> Arc<Mutex<HashSet<String>>> {
        Arc::clone(&self.stopped)
    }
}

/// A field of `v` as text (empty when absent). Owned: it outlives the message it comes from.
fn text(v: &Value, key: &str) -> String {
    v[key].as_str().unwrap_or_default().to_string()
}

/// What acts on the work of one Claude Code process: its control requests, written to its input,
/// and the answers routed back from its output (`answered`).
pub(crate) struct Control {
    input: UnboundedSender<String>,
    /// The answers awaited, by request id. Shared with the reads' futures, which take theirs back
    /// when it never comes.
    waiting: Arc<Mutex<HashMap<String, oneshot::Sender<Value>>>>,
    next: AtomicU64,
    stopped: Arc<Mutex<HashSet<String>>>,
    /// Its number, the set's source.
    pub source: u64,
}

impl Control {
    pub(crate) fn new(input: UnboundedSender<String>, jobs: &Jobs) -> Arc<Control> {
        Arc::new(Control {
            input,
            waiting: Arc::new(Mutex::new(HashMap::new())),
            next: AtomicU64::new(1),
            stopped: jobs.stopped(),
            source: SOURCES.fetch_add(1, Ordering::Relaxed),
        })
    }

    /// Writes request `request`, its answer awaited on the receiver when `wait` (registered
    /// before the request leaves: its answer can never come first); the id it went under.
    fn ask(&self, request: Value, wait: bool) -> (String, Option<oneshot::Receiver<Value>>) {
        // Allocated: the request's id and its line, once per request.
        let id = format!("{ASKED}{}", self.next.fetch_add(1, Ordering::Relaxed));
        let rx = wait.then(|| {
            let (tx, rx) = oneshot::channel();
            // Copied: the id keys the waiter and goes with the request.
            lock(&self.waiting).insert(id.clone(), tx);
            rx
        });
        let line = json!({"type": "control_request", "request_id": id, "request": request});
        let _ = self.input.send(format!("{line}\n"));
        (id, rx)
    }

    /// Interrupts a turn of Claude Code's own.
    pub(crate) fn interrupt(&self) {
        self.ask(json!({"subtype": "interrupt"}), false);
    }

    /// Whether `line` answers one of our requests: then it goes to whoever waits on it.
    pub(crate) fn answered(&self, line: &str) -> bool {
        if !line.contains(ASKED) || !line.contains("\"control_response\"") {
            return false;
        }
        let Ok(mut msg) = serde_json::from_str::<Value>(line) else {
            return false;
        };
        let response = msg["response"].take();
        let Some(id) = response["request_id"]
            .as_str()
            .filter(|i| i.starts_with(ASKED))
        else {
            return false;
        };
        let waiter = lock(&self.waiting).remove(id);
        if let Some(tx) = waiter {
            let _ = tx.send(response);
        }
        true
    }
}

impl JobControl for Control {
    fn stop(&self, id: &str) {
        // Owned: kept until its end is told, a few bytes.
        lock(&self.stopped).insert(id.to_string());
        self.ask(json!({"subtype": "stop_task", "task_id": id}), false);
    }

    fn output(&self, id: &str) -> BoxFuture<'static, Option<String>> {
        let (asked, rx) = self.ask(json!({"subtype": "get_task_output", "task_id": id}), true);
        let Some(rx) = rx else {
            return Box::pin(async { None });
        };
        // A read that times out takes its waiter back: nothing is kept for an answer that never
        // comes. Shared with the read's future, which outlives this borrow.
        let waiting = Arc::clone(&self.waiting);
        Box::pin(async move {
            let Ok(Ok(response)) = tokio::time::timeout(OUTPUT_WAIT, rx).await else {
                lock(&waiting).remove(&asked);
                return None;
            };
            if response["subtype"] != "success" {
                return None;
            }
            let read = &response["response"];
            let out = read["output"].as_str()?;
            // Cut at its start: from its first whole line (a piece of an escape sequence or of a
            // line never reads as text).
            let out = match (read["truncated"] == true, out.find('\n')) {
                (true, Some(k)) => &out[k + 1..],
                _ => out,
            };
            Some(plain(out))
        })
    }
}

/// A command's output as text to read: its escape sequences gone, its control characters but new
/// lines and tabs gone, and of each line only what a carriage return left last (a progress bar
/// shows its last state).
pub(crate) fn plain(out: &str) -> String {
    // Allocated: the text read, at most as long as the output.
    let mut text = String::with_capacity(out.len());
    let mut chars = out.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\u{1b}' => match chars.next() {
                // A control sequence: parameters, then one final byte.
                Some('[') => {
                    for c in chars.by_ref() {
                        if ('@'..='~').contains(&c) {
                            break;
                        }
                    }
                }
                // An operating system command, a device control or a string: up to its bell or
                // string terminator.
                Some(']' | 'P' | 'X' | '^' | '_') => {
                    while let Some(c) = chars.next() {
                        if c == '\u{7}' || (c == '\u{1b}' && chars.next_if_eq(&'\\').is_some()) {
                            break;
                        }
                    }
                }
                // A character set's designation (`ESC ( B`, which `tput sgr0` writes): one more
                // byte.
                Some('(' | ')' | '*' | '+' | '-' | '.' | '/' | '#' | '%') => {
                    chars.next();
                }
                _ => {}
            },
            '\r' if chars.peek() != Some(&'\n') => {
                let start = text.rfind('\n').map_or(0, |k| k + 1);
                text.truncate(start);
            }
            '\n' | '\t' => text.push(c),
            c if c.is_control() => {}
            c => text.push(c),
        }
    }
    text
}

/// The end of the file `path`, as text (its last `FILE_TAIL` bytes, from a whole line on).
async fn file_tail(path: &str) -> Option<String> {
    let mut f = tokio::fs::File::open(path).await.ok()?;
    let len = f.metadata().await.ok()?.len();
    let from = len.saturating_sub(FILE_TAIL);
    f.seek(std::io::SeekFrom::Start(from)).await.ok()?;
    // Allocated: the end of the file, read once per report.
    let mut bytes = Vec::with_capacity((len - from) as usize);
    f.read_to_end(&mut bytes).await.ok()?;
    let read = String::from_utf8_lossy(&bytes);
    let read = match from {
        0 => &read[..],
        // Cut inside a line: from the next one.
        _ => read.find('\n').map_or(&read[..], |k| &read[k + 1..]),
    };
    Some(plain(read))
}

/// The end of a piece of work's output, for its report: its file, else what the process keeps.
async fn tail_of(e: &Ended, control: &Control) -> Option<String> {
    if let Some(path) = &e.output_file
        && let Some(tail) = file_tail(path).await
    {
        return Some(tail);
    }
    if e.ending == Ending::Cut {
        return None;
    }
    control.output(&e.id).await
}

/// The report of a piece of work that ended (English: the agent reads it).
pub(crate) fn report(e: &Ended, tail: Option<&str>) -> String {
    use std::fmt::Write;
    let what = match e.kind {
        JobKind::Command => "A command you left running",
        JobKind::Monitor => "A watch you left running",
        JobKind::Agent => "A subagent you left running",
        JobKind::Other => "Work you left running",
    };
    let ended = match e.ending {
        Ending::Finished => "finished",
        Ending::Failed => "failed",
        Ending::Stopped => "was stopped by Claude Code",
        Ending::Cut => "stopped with Claude Code's process",
    };
    // Allocated: the report, written once.
    let mut out = format!("[Background] {what} in the background when your turn ended {ended}");
    match e.what.trim() {
        "" => out.push('.'),
        w => {
            let _ = write!(out, ": {w}.");
        }
    }
    if !e.summary.trim().is_empty() {
        let _ = write!(out, " Claude Code's summary: {}", e.summary.trim());
    }
    if let Some(tail) = tail.map(str::trim_end).filter(|t| !t.is_empty()) {
        let cut = tail.len().saturating_sub(REPORT_TAIL);
        let start = (cut..=tail.len())
            .find(|&k| tail.is_char_boundary(k))
            .unwrap_or(tail.len());
        let tail = &tail[start..];
        // A fence longer than any run of backticks in the output: it never closes early.
        let mut run = 0;
        let mut longest = 0;
        for c in tail.chars() {
            run = if c == '`' { run + 1 } else { 0 };
            longest = longest.max(run);
        }
        let fence = "`".repeat((longest + 1).max(3));
        let _ = write!(
            out,
            "\n\nThe end of its output:\n\n{fence}\n{tail}\n{fence}"
        );
    }
    if let Some(file) = &e.output_file {
        let _ = write!(out, "\n\nIts whole output: {file}");
    }
    out
}

/// What keeps a held process going: its output, its input's writer, and where its work is told.
pub(crate) struct Held {
    pub child: Child,
    pub lines: Lines<BufReader<ChildStdout>>,
    pub writing: JoinHandle<()>,
    pub jobs: Jobs,
    pub control: Arc<Control>,
    pub tools: Arc<dyn ToolHost>,
    /// The mode the session runs in: what its subagents' requests are answered by.
    pub mode: Option<Mode>,
    /// The call's own folder (its prompt, its hook's): it goes with the process.
    pub scratch: super::Scratch,
}

/// Keeps a turn's process while its background work runs (see the module's head), off the call.
pub(crate) fn hold(held: Held) {
    tokio::spawn(async move {
        let Held {
            mut child,
            mut lines,
            writing,
            mut jobs,
            control,
            tools,
            mode,
            scratch,
        } = held;
        jobs.holding = true;
        let mut asking: Asking<claude_ask::Tag> = Asking::new();
        // The reports on their way, each posted once the end of its output is read: the process
        // stays until they are out (a read may need it).
        let mut reports: Vec<JoinHandle<()>> = Vec::new();
        // A turn of Claude Code's own is under way, and was interrupted.
        let mut interrupted = false;
        // Since when nothing runs while a job gone from the set has not said how it ended.
        let mut grace: Option<Instant> = None;
        let mut exited = false;
        loop {
            for e in std::mem::take(&mut jobs.ended) {
                // Shared with the report's task: the control reads the output when no file
                // has it, the host takes the report.
                let (control, tools) = (Arc::clone(&control), Arc::clone(&tools));
                reports.push(tokio::spawn(async move {
                    let tail = tail_of(&e, &control).await;
                    tools.job_ended(report(&e, tail.as_deref()));
                }));
            }
            reports.retain(|r| !r.is_finished());
            if let Some(live) = jobs.take_changed() {
                let shared: Arc<dyn JobControl> = Arc::<Control>::clone(&control);
                tools.jobs(control.source, live, shared);
            }
            if exited {
                break;
            }
            let idle = jobs.live().is_empty();
            if idle {
                let unsaid = !jobs.unsaid.is_empty();
                let waited = match (unsaid, grace) {
                    (false, _) => true,
                    (true, Some(at)) => at.elapsed() >= GRACE,
                    (true, None) => {
                        grace = Some(Instant::now());
                        false
                    }
                };
                if waited && reports.is_empty() && !asking.waiting() {
                    break;
                }
            } else {
                grace = None;
            }
            let line = tokio::select! {
                l = lines.next_line() => l,
                _ = child.wait() => {
                    exited = true;
                    jobs.cut();
                    continue;
                }
                Some((id, tag, decision)) = asking.next(), if asking.busy() => {
                    let _ = control.input.send(claude_ask::answer(&id, &tag, decision));
                    continue;
                }
                _ = tokio::time::sleep(LOOK), if idle => continue,
            };
            let Ok(Some(line)) = line else {
                exited = true;
                jobs.cut();
                continue;
            };
            if control.answered(&line) {
                continue;
            }
            // What its subagents ask goes to the conversation, as during a turn.
            if let Some(asked) = claude_ask::control(&line) {
                on_control(asked, Some(&tools), mode, &mut asking, &control.input);
                continue;
            }
            let Ok(msg) = serde_json::from_str::<Value>(&line) else {
                continue;
            };
            // A subagent's own messages: its work, not a turn.
            if msg["parent_tool_use_id"].is_string() {
                continue;
            }
            match msg["type"].as_str().unwrap_or_default() {
                "system" => jobs.read(&msg, now_ms()),
                // A turn of its own began: nobody would see it, so it stops at once.
                "stream_event" | "assistant" if !interrupted => {
                    control.interrupt();
                    interrupted = true;
                }
                "result" => interrupted = false,
                _ => {}
            }
        }
        // Itself alone: what a command of its work left running lives on, and dies with the app.
        if !exited {
            let _ = child.start_kill();
            let _ = child.wait().await;
        }
        writing.abort();
        drop(scratch);
        // Gone: its work with it (a report still on its way reads its output's file, or comes
        // without its end).
        let source = control.source;
        tools.jobs(source, Vec::new(), control);
    });
}

/// Now, in milliseconds since the epoch: when a job was first told.
pub(crate) fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
}

/// A lock that a panic elsewhere never makes unusable (the sets stay whole between two steps).
fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

#[cfg(test)]
mod tests;
