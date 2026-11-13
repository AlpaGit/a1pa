//! What the models read of a project's scripts, in English, written once: three tools (fixed from
//! every conversation's first turn on), and their answers, short and bounded.

use std::sync::Arc;

use alpaa_core::ToolSpec;
use serde_json::{Value, json};

use super::{Run, State, Unoffered};
use crate::Inner;

pub const LIST: &str = "list_scripts";
pub const START: &str = "start_script";
pub const STOP: &str = "stop_script";

/// The lines of a run's output an answer gives at most, from its end.
const LINES: usize = 20;
/// The characters of one such line given at most.
const WIDE: usize = 200;

/// Whether `name` is one of these tools.
pub fn is_ours(name: &str) -> bool {
    matches!(name, LIST | START | STOP)
}

/// The tools, in a fixed order: the same bytes in every prefix (docs/MEMORY.md §6).
pub fn specs() -> Vec<ToolSpec> {
    let named = || {
        json!({
            "type": "object",
            "additionalProperties": false,
            "properties": { "name": { "type": "string", "description": "The script's name." } },
            "required": ["name"]
        })
    };
    // Allocated: the list, once per call that lists the tools.
    vec![
        ToolSpec {
            name: LIST.into(),
            description: "The scripts and services this chat's project declares in .a1pa/worktree.toml (tests, lint, a dev server), each with where it stands, a service's address, and the end of its last output.".into(),
            schema: json!({ "type": "object", "additionalProperties": false, "properties": {} }),
        },
        ToolSpec {
            name: START.into(),
            description: "Start one of the project's scripts by its name, in its folder; it runs on its own and the user sees it. A service keeps running on its own address until stopped; one at work already is left as it is. Read how it went with list_scripts.".into(),
            schema: named(),
        },
        ToolSpec {
            name: STOP.into(),
            description: "Stop one of the project's scripts or services by its name, with all it started.".into(),
            schema: named(),
        },
    ]
}

impl Inner {
    /// One of these tools, called by conversation `id`'s agent: its answer.
    pub(crate) async fn script_tool(
        self: &Arc<Self>,
        id: &str,
        name: &str,
        input: &Value,
    ) -> String {
        let script = input.get("name").and_then(Value::as_str).unwrap_or("");
        // In Plan, the agent reads and proposes: it lists the scripts, never runs or stops one
        // (a reviewer, a model asked beside the conversation's own).
        let plan = matches!(name, START | STOP)
            && self
                .work_of(id)
                .is_some_and(|w| w.mode == alpaa_core::Mode::Plan);
        match name {
            _ if plan => PLAN.into(),
            LIST => self.list_answer(id).await,
            START if script.is_empty() => "start_script takes a script's name.".into(),
            START => match super::start(self, id, script).await {
                // Allocated: the answer, once.
                Ok((run, true)) => format!("{} started: {}", run.name, stands(&run)),
                Ok((run, false)) => format!("{} was already running: {}", run.name, stands(&run)),
                Err(u) => refused(&u),
            },
            STOP if script.is_empty() => "stop_script takes a script's name.".into(),
            STOP => match self.script_root(id).await {
                Ok(root) => match self.declared_in(&root).await {
                    Ok(list) if !list.iter().any(|s| s.name == script) => {
                        refused(&Unoffered::NoScript(script.to_string()))
                    }
                    // Allocated: the answer, once.
                    Ok(_) => match super::stop(self, id, script).await {
                        true => format!("{script} is stopped."),
                        false => format!("{script} was not running."),
                    },
                    Err(u) => refused(&u),
                },
                Err(u) => refused(&u),
            },
            // Allocated: the answer, once.
            other => format!("No tool {other}."),
        }
    }

    /// `list_scripts`' answer: each script, where it stands, the end of its output.
    async fn list_answer(self: &Arc<Self>, id: &str) -> String {
        let root = match self.script_root(id).await {
            Ok(root) => root,
            Err(u) => return refused(&u),
        };
        let scripts = match self.declared_in(&root).await {
            Ok(scripts) if scripts.is_empty() => return NONE.into(),
            Ok(scripts) => scripts,
            Err(u) => return refused(&u),
        };
        use std::fmt::Write;
        // Allocated: the answer, a line or a few per script, written into it.
        let mut out = String::new();
        for s in &scripts {
            let kind = if s.service { "service" } else { "script" };
            let _ = writeln!(out, "- {} ({kind}): {}", s.name, s.run);
            match self.run_for(id, &s.name) {
                Some(l) => {
                    // Copied: read out of the run's lock.
                    let run = l.run.lock().clone();
                    let _ = writeln!(out, "  {}", stands(&run));
                    let text = l.output(u64::MAX).text.unwrap_or_default();
                    let tail = tail(&text);
                    if !tail.is_empty() {
                        out.push_str("  Its output ends:\n");
                        out.push_str(&tail);
                    }
                }
                None => out.push_str("  Not run since a1pa started.\n"),
            }
        }
        out
    }
}

/// The answer to a start or a stop in Plan.
const PLAN: &str = "In Plan mode, scripts are listed, not run or stopped: say in your reply which one you would run, and why.";
/// The answer of a project that declares none.
const NONE: &str = "This project declares no script: they go in .a1pa/worktree.toml, as [scripts.<name>] with run = \"<command>\" (and service = true for a long process, which gets $A1PA_PORT).";

/// Where a run stands, for a model.
fn stands(r: &Run) -> String {
    let at = |p: Option<u16>| p.map_or_else(String::new, |p| format!(" at http://127.0.0.1:{p}"));
    // Allocated: a line, once per run told.
    match &r.state {
        State::Running if r.service => format!("starting{}, not answering yet.", at(r.port)),
        State::Running => "running.".into(),
        State::Healthy => format!("running and answering{}.", at(r.port)),
        State::Unhealthy => format!("running but no longer answering{}.", at(r.port)),
        State::NoAnswer => format!("running, never answered{}.", at(r.port)),
        State::Exited(Some(0)) => "ended well (code 0).".into(),
        State::Exited(Some(code)) => format!("ended with code {code}."),
        State::Exited(None) => "ended by a signal.".into(),
        State::Stopped => "stopped.".into(),
        State::Failed(why) => format!("could not start: {why}"),
    }
}

/// The last `LINES` lines of an output, each `WIDE` characters at most, indented.
fn tail(text: &str) -> String {
    // Allocated: the lines' places, then the lines given, once per run told.
    let lines: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).collect();
    let from = lines.len().saturating_sub(LINES);
    let mut out = String::new();
    for l in &lines[from..] {
        out.push_str("    ");
        out.extend(l.chars().take(WIDE));
        out.push('\n');
    }
    out
}

/// Why no scripts are offered, for a model.
fn refused(u: &Unoffered) -> String {
    // Allocated: a line, once.
    match u {
        Unoffered::NoFolder => "This chat has no folder: its scripts come from its project's.".into(),
        Unoffered::Held => "This chat's copy holds a pull request from a fork whose setup the user has not let run: its scripts may not run yet.".into(),
        Unoffered::Unreadable(why) => format!(".a1pa/worktree.toml could not be read: {why}"),
        Unoffered::NoScript(name) => format!("No script named {name}: list_scripts names them."),
        Unoffered::NotNow => "a1pa could not read the scripts now: try again in a moment.".into(),
    }
}
