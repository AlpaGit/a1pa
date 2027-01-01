//! What the models read of the commands they leave running, in English, written once: two tools,
//! their answers, and the reports of what became of a command (`alpaa_core::JOB_REPORT`), which
//! open a turn.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use alpaa_core::{JOB_REPORT, ToolSpec};
use serde_json::{Value, json};

use super::keeper::{self, End};
use super::{Asked, Run, Stopped, clipped, tail};
use crate::Inner;
use crate::conversations::now_ms;

pub const RUN: &str = "run_background";
pub const LIST: &str = "background_runs";

/// The end of an output a report gives, in bytes: its last lines say how it went.
pub(super) const TAIL: u64 = 3 << 10;
/// A command's name and the line told, in characters.
const NAME: usize = 80;
const LINE: usize = 400;

/// Whether `name` is one of these tools.
pub fn is_ours(name: &str) -> bool {
    matches!(name, RUN | LIST)
}

/// The tools, in a fixed order: the same bytes in every prefix (docs/MEMORY.md §6).
pub fn specs() -> Vec<ToolSpec> {
    // Allocated: the list, once per kit of tools.
    vec![
        ToolSpec {
            name: RUN.into(),
            description: "Run a shell command that goes on after this call (a server, a build, a training, a sync). It returns at once; when the command ends, a message starting \"[Background]\" brings its exit code and the end of its output, even if a1pa restarted meanwhile: never wait or poll. Use it for whatever must go on: never detach a program yourself (&, nohup, start, Start-Process, WMI, a scheduled task) nor open a console. No window shows, whatever the command starts, and the user can stop it.".into(),
            schema: json!({
                "type": "object",
                "additionalProperties": false,
                "properties": {
                    "command": { "type": "string", "description": "It ends when the command does, with all it started: no & in it." },
                    "what": { "type": "string", "description": "A few words naming it, for the user." },
                    "folder": { "type": "string", "description": "Where it runs; this chat's folder by default." },
                    "tell_when": { "type": "string", "description": "Also tell you, once, of the first line it writes that holds this text (or one of several, separated by |), as \"listening on|error\"." }
                },
                "required": ["command", "what"]
            }),
        },
        ToolSpec {
            name: LIST.into(),
            description: "The commands of this chat started with run_background, and how each stands. With id, the end of its output too; with stop, it ends, with all it started.".into(),
            schema: json!({
                "type": "object",
                "additionalProperties": false,
                "properties": {
                    "id": { "type": "string" },
                    "stop": { "type": "boolean" }
                }
            }),
        },
    ]
}

impl Inner {
    /// One of these tools, called by conversation `chat`'s agent: its answer.
    pub(crate) async fn run_tool(
        self: &Arc<Self>,
        chat: &str,
        name: &str,
        input: &Value,
    ) -> String {
        match name {
            RUN => self.run_answer(chat, input).await,
            _ => self.runs_answer(chat, input).await,
        }
    }

    async fn run_answer(self: &Arc<Self>, chat: &str, input: &Value) -> String {
        let text = |k: &str| input.get(k).and_then(Value::as_str).unwrap_or("").trim();
        if text("command").is_empty() {
            return "run_background takes a command.".into();
        }
        // In Plan, the agent reads and proposes (a model asked beside the conversation's own).
        if self
            .work_of(chat)
            .is_some_and(|w| w.mode == alpaa_core::Mode::Plan)
        {
            return "In Plan mode, no command is left running: say in your reply which one you would run, and why.".into();
        }
        let own = self
            .resolve_working_dir(chat)
            .await
            .unwrap_or_else(|| self.default_work_dir_path());
        // Joined: a folder said from the chat's own, or a whole path, which stands alone.
        let dir = own.join(here(text("folder")));
        if !tokio::fs::metadata(&dir).await.is_ok_and(|m| m.is_dir()) {
            return format!("It does not run: there is no folder {}.", shown(&dir));
        }
        let command = text("command");
        let asked = Asked {
            // Owned: the thread that starts it outlives this borrow.
            command: command.to_string(),
            what: clipped(
                match text("what") {
                    "" => command,
                    what => what,
                },
                NAME,
            ),
            dir,
            tell: text("tell_when")
                .split('|')
                .map(str::trim)
                .filter(|w| !w.is_empty())
                .map(str::to_string)
                .collect(),
        };
        // Shared with the thread that starts it: it writes files and waits a few milliseconds.
        let (inner, id) = (Arc::clone(self), chat.to_string());
        let started = tokio::task::spawn_blocking(move || inner.keep_running(&id, asked))
            .await
            .unwrap_or_else(|e| Err(e.to_string()));
        match started {
            Ok(run) => format!(
                "Running as {}. Its output: {}\nA message tells you when it ends: go on with other work, or end your turn.",
                run.id,
                shown(&self.run_dir(&run.id).join(keeper::LOG)),
            ),
            Err(why) => format!("It does not run: {why}"),
        }
    }

    async fn runs_answer(self: &Arc<Self>, chat: &str, input: &Value) -> String {
        // Cloned: read past the list's lock, a few short strings a command.
        let runs: Vec<Run> = self
            .convs
            .lock()
            .get(chat)
            .map(|m| m.background.clone())
            .unwrap_or_default();
        let Some(id) = input.get("id").and_then(Value::as_str) else {
            if runs.is_empty() {
                return "This chat left no command running.".into();
            }
            // Allocated: the answer, a line a command.
            return runs.iter().fold(String::new(), |mut out, r| {
                let _ = writeln!(out, "- {}", line(r));
                out
            });
        };
        let Some(run) = runs.iter().find(|r| r.id == id) else {
            return format!("No command {id} in this chat: background_runs with no id lists them.");
        };
        if input.get("stop").and_then(Value::as_bool) == Some(true) {
            // Shared with the thread that ends it; the id copied for it.
            let (inner, run) = (Arc::clone(self), id.to_string());
            let stopped = tokio::task::spawn_blocking(move || inner.stop_run(&run)).await;
            return match stopped {
                Ok(Stopped::Over) => format!("{id} had ended already."),
                Ok(Stopped::Ends) => {
                    self.run_over(id).await;
                    format!("{id} is stopped, with all it started.")
                }
                Ok(Stopped::Unreached) | Err(_) => {
                    format!("{id} is not reached: nothing was ended, and it goes on.")
                }
            };
        }
        let dir = self.run_dir(id);
        // Owned: the thread that reads the log outlives this borrow.
        let read = dir.clone();
        let output = tokio::task::spawn_blocking(move || tail(&read, TAIL).unwrap_or_default())
            .await
            .unwrap_or_default();
        let mut out = line(run);
        put_output(&mut out, &output, &dir, None);
        out
    }
}

/// How a command stands, on one line.
fn line(r: &Run) -> String {
    let state = match r.ended {
        None if r.stopped => "being stopped".into(),
        None => format!("running for {}", lasted(now_ms() - r.since)),
        Some(_) if r.stopped => "stopped".into(),
        Some(e) => format!("{} after {}", how(e.code, e.cut), lasted(e.at - r.since)),
    };
    // Allocated: a line, once per command told.
    format!("{} ({}), {state}: {}", r.id, r.what, r.command)
}

fn how(code: Option<i32>, cut: bool) -> String {
    match (code, cut) {
        (_, true) => "cut before its end".into(),
        // Allocated: a few characters, once.
        (Some(code), _) => format!("ended with exit code {code}"),
        (None, _) => "ended by a signal".into(),
    }
}

/// The report of command `r`'s end: `end` as its keeper wrote it (None: the keeper went first),
/// the end of its `output`, its folder `dir`.
pub(super) fn ended(r: &Run, end: Option<&End>, output: &str, dir: &Path) -> String {
    // Allocated: the report, written once.
    let mut out = format!(
        "{JOB_REPORT}The command you left running {}: {} ({}), after {}.",
        how(end.and_then(|e| e.code), end.is_none()),
        r.what,
        r.id,
        lasted(end.map_or_else(now_ms, |e| e.at) - r.since),
    );
    match end {
        // How long it really ran is not known: a1pa learns it at its next start.
        None => out.push_str(" The computer restarted, or something outside a1pa ended it."),
        Some(e) if !e.left.is_empty() => {
            let _ = write!(
                out,
                " What it had left running ended with it: {}.",
                e.left.join(", ")
            );
        }
        Some(_) => {}
    }
    put_output(&mut out, output, dir, end);
    out
}

/// The report of the line command `r` was asked to tell of.
pub(super) fn said(r: &Run, line: &str) -> String {
    // Allocated: the report, written once.
    format!(
        "{JOB_REPORT}The command you left running wrote a line you asked about: {} ({}). It still runs.\n\n{}",
        r.what,
        r.id,
        fenced(&clipped(line, LINE)),
    )
}

fn put_output(out: &mut String, output: &str, dir: &Path, end: Option<&End>) {
    let output = output.trim_end();
    match output {
        "" => out.push_str("\n\nIt wrote nothing."),
        _ => {
            // Writing into a String cannot fail.
            let _ = write!(out, "\n\nThe end of its output:\n\n{}", fenced(output));
        }
    }
    let log = dir.join(keeper::LOG);
    if !log.exists() {
        out.push_str(" Its log is gone.");
        return;
    }
    if !dir.join(keeper::FIRST).exists() {
        let _ = write!(out, "\n\nIts whole output: {}", shown(&log));
        return;
    }
    let _ = write!(
        out,
        "\n\nIts output, long, is in pieces: its start in {}, its end in {}",
        shown(&dir.join(keeper::FIRST)),
        shown(&log),
    );
    if dir.join(keeper::BEFORE).exists() {
        let _ = write!(out, ", just before it {}", shown(&dir.join(keeper::BEFORE)));
    }
    if let Some(lost) = end.map(|e| e.lost).filter(|&n| n > 0) {
        let _ = write!(out, " ({lost} bytes in the middle are left out)");
    }
}

/// `text` between fences longer than any run of backticks in it: nothing closes them early.
fn fenced(text: &str) -> String {
    let fence = "`".repeat(3.max(crate::bang::longest_run(text) + 1));
    // Allocated: a few kilobytes at most, once per report.
    format!("{fence}\n{text}\n{fence}")
}

/// A path any shell takes as it is written: Git Bash reads a backslash as an escape.
fn shown(path: &Path) -> String {
    let path = path.to_string_lossy();
    match cfg!(windows) {
        true => path.trim_start_matches(r"\\?\").replace('\\', "/"),
        // Owned: said in an answer, once.
        false => path.into_owned(),
    }
}

/// A folder as an agent writes it: Git Bash's `/d/work` is `D:/work` for the system.
fn here(folder: &str) -> PathBuf {
    if cfg!(windows)
        && let [b'/', drive, rest @ ..] = folder.as_bytes()
        && drive.is_ascii_alphabetic()
        && rest.first().is_none_or(|&b| b == b'/')
    {
        // Allocated: the path said again, once per command.
        return PathBuf::from(format!(
            "{}:/{}",
            *drive as char,
            folder[2..].trim_start_matches('/')
        ));
    }
    PathBuf::from(folder)
}

/// How long `ms` is, in words: "41 s", "12 min", "2 h 05 min", "3 d 4 h".
fn lasted(ms: i64) -> String {
    let s = ms.max(0) / 1000;
    // Allocated: a few characters, once per command told.
    match (s / 86_400, s / 3600 % 24, s / 60 % 60) {
        (0, 0, 0) => format!("{s} s"),
        (0, 0, m) => format!("{m} min"),
        (0, h, m) => format!("{h} h {m:02} min"),
        (d, h, _) => format!("{d} d {h} h"),
    }
}
