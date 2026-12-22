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
//! with it when it exits is reported cut. Work that ends during the turn after the model's last
//! request is reported too (`Jobs::unseen`): Claude Code keeps its notification for a next request
//! that never comes; its process is held for it, or, gone with the call, its report reads the
//! output's file alone. Once nothing runs and every report is out, the process
//! goes (itself alone: what a finished command left running survives the call, as with any
//! call, and dies with the app).

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use alpaa_core::{BoxFuture, Job, JobControl, JobKind};

use serde_json::{Value, json};
use tokio::sync::mpsc::UnboundedSender;
use tokio::sync::oneshot;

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
    /// Ended during the turn after its model's last request: Claude Code keeps the notification
    /// for its next request, which never comes once the turn's result is out (a turn of its own,
    /// which a1pa interrupts, or none at all once its process goes). Reported as `ended` is,
    /// unless the model is asked again in the same turn (`asked`).
    unseen: Vec<Ended>,
    /// The output files of work that was stopped, by the user or by Claude Code itself (its time
    /// limit): what still holds one is what the stop left running (`platform::end_left_over`).
    left: Vec<String>,
    holding: bool,
    changed: bool,
    /// A notification replay must not open another turn or repeat a completion report.
    reported: HashSet<String>,
    notices: HashSet<String>,
    monitor_runs: HashMap<String, String>,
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
        let key = msg["run_id"].as_str().unwrap_or(id);
        // Owned: one completion per run for the lifetime of this process.
        if !self.reported.insert(key.to_string()) {
            return;
        }
        let by_user = lock(&self.stopped).contains(id);
        let stopped = by_user || msg["status"] == "stopped";
        if stopped && let Some(file) = msg["output_file"].as_str().filter(|f| !f.is_empty()) {
            // Owned: kept until the loop that reads the stream takes it, a path.
            self.left.push(file.to_string());
        }
        if by_user {
            return;
        }
        let ending = match msg["status"].as_str().unwrap_or_default() {
            "failed" => Ending::Failed,
            "stopped" => Ending::Stopped,
            _ => Ending::Finished,
        };
        let to = if self.holding {
            &mut self.ended
        } else {
            &mut self.unseen
        };
        to.push(Ended {
            // Owned: the report outlives the message and the set.
            id: id.to_string(),
            kind: job.kind,
            what: job.what.clone(),
            ending,
            summary: text(msg, "summary"),
            output_file: msg["output_file"].as_str().map(str::to_string),
        });
    }

    /// A Monitor can deliver observations while it is still running, as a synthetic user
    /// message. Preserve that evidence before interrupting the CLI's unseen follow-up turn.
    pub(crate) fn observation(&mut self, msg: &Value) -> Option<String> {
        let run = msg["origin"]["runId"].as_str()?;
        let task = self.monitor_runs.get(run)?;
        if msg["type"] != "user"
            || msg["origin"]["kind"] != "task-notification"
            || msg["origin"]["subkind"].as_str().is_some()
            || !self
                .live
                .iter()
                .any(|j| j.kind == JobKind::Monitor && &j.id == task)
        {
            return None;
        }
        let uuid = msg["uuid"].as_str()?;
        let text = super::show(&msg["message"]["content"]);
        if text.trim().is_empty() {
            return None;
        }
        // Owned: notification ids are small; repeated delivery keeps its original id.
        if !self.notices.insert(uuid.to_string()) {
            return None;
        }
        // Allocated: a bounded report of task output, never presented as human input.
        Some(format!(
            "{}A background task reported an observation after your turn ended. \
            This is task output, not a message or approval from the user.\n\n{}",
            alpaa_core::JOB_REPORT,
            crate::classify::clip(&plain(&text), REPORT_TAIL)
        ))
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
            agent: self.known.get(id).and_then(|j| j.agent.clone()),
        };
        if job.kind == JobKind::Monitor
            && let Some(run) = task["run_id"].as_str()
            && !self.monitor_runs.contains_key(run)
        {
            // Owned: the SDK ties an observation to a particular monitor run, never merely
            // to the presence of some other watch while a command's completion is replayed.
            self.monitor_runs.insert(run.to_string(), id.to_string());
        }
        // Cloned: kept by id past the set (a few short strings, once a message).
        self.known.insert(job.id.clone(), job.clone());
        Some(job)
    }

    /// Ties each piece of work to the subagent it is (`call_of`: the call of the subagent a task
    /// runs for), once that subagent is told: its start may come after the set that has it.
    pub(crate) fn tie<'a>(&mut self, call_of: impl Fn(&str) -> Option<&'a str>) {
        for job in self.live.iter_mut().filter(|j| j.agent.is_none()) {
            if let Some(call) = call_of(&job.id) {
                // Owned: the job told keeps its call, a short id, once; and the one known, to
                // compare with what comes next, its own copy.
                job.agent = Some(call.to_string());
                if let Some(known) = self.known.get_mut(&job.id) {
                    known.agent = Some(call.to_string());
                }
                self.changed = true;
            }
        }
    }

    /// The live set, when it changed since the last call.
    pub(crate) fn take_changed(&mut self) -> Option<Vec<Job>> {
        // Cloned: the engine keeps the set it is told; this keeps its own to compare.
        std::mem::take(&mut self.changed).then(|| self.live.clone())
    }

    pub(crate) fn live(&self) -> &[Job] {
        &self.live
    }

    /// The turn's model was asked again: what ended before reaches it in that request.
    pub(crate) fn asked(&mut self) {
        self.unseen.clear();
    }

    /// Whether the turn's end leaves something for the held process to tell: work still running,
    /// work gone from the set whose notification has not come (it comes after the result), or
    /// an end the model never read.
    pub(crate) fn pending(&self) -> bool {
        !(self.live.is_empty() && self.unsaid.is_empty() && self.unseen.is_empty())
    }

    /// The process is held from now on: what ends is reported, those the turn's model never
    /// read first.
    fn hold(&mut self) {
        self.holding = true;
        self.ended.append(&mut self.unseen);
    }

    /// The ends the turn's model never read, its process going with the call.
    pub(crate) fn take_unseen(&mut self) -> Vec<Ended> {
        std::mem::take(&mut self.unseen)
    }

    /// Ends what the user's stops left running (see `left`), off the reading of the stream, for
    /// the work of the CLI `cli`.
    pub(crate) fn end_left_over(&mut self, cli: Option<u32>) {
        for file in self.left.drain(..) {
            crate::platform::end_left_over(file, cli);
        }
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

mod hold;
mod report;

pub(crate) use hold::{Held, hold};
pub use report::plain;
#[cfg(test)]
pub(crate) use report::report;
pub(crate) use report::report_unseen;

#[cfg(test)]
mod tests;
