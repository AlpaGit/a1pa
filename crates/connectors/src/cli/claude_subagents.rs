//! Claude Code's own subagents (its `Agent` tool, `Task` before), followed live (docs/CONNECTORS.md
//! §6.21, checked against Claude Code 2.1.322). Asked with `forwardSubagentText` in the session's
//! `initialize` request (a field of its schema; a version without it leaves it unread), Claude
//! Code sends each subagent's replies, tool calls and tool results as messages of their own, with
//! `parent_tool_use_id` set to the call that started it; a subagent a subagent starts comes the
//! same way, its call among the first one's. Without the field, only their tool calls would come,
//! and never their words. A subagent's thoughts are never kept, as a turn's are not.
//!
//! A subagent starts with its call (`Agent` or `Task`, its `description`, `subagent_type` and
//! `prompt`; no kind when the call names none) and is told once it runs: `system`/`task_started`
//! ties its task to the call, or a message of its own comes first. A call refused before its
//! subagent ran (the user declined it, the tool failed) is never told: it has no thread. Where it
//! runs comes with its start (`is_backgrounded`), or later (a `task_updated` patch, its call
//! answered `async_launched`), whichever comes first. One in the foreground ends with its call's
//! result, a subagent's own subagent too; one in the background with its task's notification. A
//! message of a call never told (a subagent of a session resumed, or of a version that says
//! nothing of it) has no thread. In auto mode, a subagent hands its report through its
//! `SubagentHandback` tool (its `message`): shown as its reply.
//!
//! Task ids hold for the session, not the turn. A subagent the agent gives more to do (its
//! `SendMessage`) is told again by `task_started` under its task's id with another call's id: that
//! call is another name of the first, and its thread goes on, in the background.

use std::collections::{HashMap, HashSet};

use alpaa_core::{Kind, Subagent};
use serde_json::Value;

use super::claude_stream::name;
use super::show;

/// The tools that start one of Claude Code's subagents, as its versions name them.
const STARTS: [&str; 2] = ["Agent", "Task"];
/// The tool a subagent in auto mode hands its report with, and the field that carries it.
const HANDBACK: &str = "SubagentHandback";
const REPORT: &str = "message";

/// A call that started a subagent.
struct Call {
    background: bool,
    /// Its start, held until it runs (`start`): None once told.
    start: Option<Subagent>,
}

/// What the stream told of the subagents so far.
#[derive(Default)]
pub(crate) struct Subagents {
    pub usage: super::claude_usage::Counts,
    /// The calls that started one.
    calls: HashMap<String, Call>,
    /// Their tasks, by task id: the call each one runs for.
    tasks: HashMap<String, String>,
    /// Another call's id a resumed subagent goes on under, and the call that started it.
    names: HashMap<String, String>,
    /// Those that ended (each ends once, whichever message says it first; a resumed one again).
    ended: HashSet<String>,
    /// A subagent's own subagents: each one's call and the call of the subagent that started it.
    parents: HashMap<String, String>,
    /// Those whose task said `completed` while their own subagents still ran: they end with the
    /// last of them (Claude Code tells such a task again later, which ends it as well).
    waiting: HashSet<String>,
    /// Told, for the loop that reads the stream to hand on (`take`).
    told: Vec<Subagent>,
}

impl Subagents {
    /// What was told since the last time.
    pub(crate) fn take(&mut self) -> Vec<Subagent> {
        std::mem::take(&mut self.told)
    }

    /// The call of the subagent task `task` runs for, once told: the track shows it, the
    /// background work does not (`Job::agent`).
    pub(crate) fn call_of(&self, task: &str) -> Option<&str> {
        let call = self.tasks.get(task)?;
        let told = self.calls.get(call).is_some_and(|c| c.start.is_none());
        told.then_some(call.as_str())
    }

    /// A tool call (of the turn, or of subagent `parent`): one that starts a subagent.
    pub(crate) fn call(&mut self, id: &str, tool: &str, input: &Value, parent: Option<&str>) {
        if id.is_empty() || !STARTS.contains(&tool) || self.calls.contains_key(id) {
            return;
        }
        // Owned: the told event outlives the message; a field the call leaves out stays empty
        // (no kind is made up for a call that names none).
        let field = |k: &str| input[k].as_str().unwrap_or_default().to_string();
        let start = Subagent::Started {
            // Owned: as above.
            call: id.to_string(),
            what: field("description"),
            kind: field("subagent_type"),
            task: field("prompt"),
            // Owned: as above.
            parent: parent.map(str::to_string),
            background: false,
            cli: "Claude Code",
        };
        // Owned: kept while the session lives, the call's id.
        self.calls.insert(
            id.to_string(),
            Call {
                background: false,
                start: Some(start),
            },
        );
    }

    /// A tool result (`msg`, of the turn or of a subagent): a subagent in the foreground ended
    /// with its call; one launched in the background goes on (its call answered at once).
    pub(crate) fn result(&mut self, id: &str, failed: bool, msg: &Value) {
        let Some(call) = self.calls.get(id) else {
            return;
        };
        if msg["tool_use_result"]["status"] == "async_launched" {
            self.background(id);
        } else if !call.background {
            self.end(id, !failed);
        }
    }

    /// A `system` message: a subagent's task, where it runs, how it ended.
    pub(crate) fn system(&mut self, msg: &Value) {
        let task = msg["task_id"].as_str().unwrap_or_default();
        match msg["subtype"].as_str().unwrap_or_default() {
            "task_started" => {
                let Some(id) = msg["tool_use_id"].as_str() else {
                    return;
                };
                // Copied: the map's value, a short id, past the borrow of the map.
                if let Some(call) = self.tasks.get(task).filter(|c| *c != id).cloned() {
                    self.resumed(id, call, msg);
                    return;
                }
                if !self.calls.contains_key(id) {
                    return;
                }
                // Owned: kept while the session lives.
                self.tasks.insert(task.to_string(), id.to_string());
                // Said once: carried by its start, or told if a message of its own came first.
                if msg["is_backgrounded"] == true {
                    self.background(id);
                }
                self.start(id);
            }
            "task_updated" if msg["patch"]["is_backgrounded"] == true => {
                // Copied: as above.
                if let Some(call) = self.tasks.get(task).cloned() {
                    self.background(&call);
                }
            }
            "task_notification" => {
                // Copied: as above.
                if let Some(call) = self.tasks.get(task).cloned() {
                    // A task stopped, killed or failed did not finish its work.
                    let ok = msg["status"] == "completed";
                    if ok && !self.waiting.contains(&call) && self.runs_below(&call) {
                        // Owned: kept until its last subagent ends.
                        self.waiting.insert(call);
                    } else {
                        self.end(&call, ok);
                    }
                }
            }
            _ => {}
        }
    }

    /// A message of a subagent's own (`parent`: the call that started it, or another name of it).
    pub(crate) fn own(&mut self, parent: &str, msg: &Value) {
        // Owned: the call's own id, past the borrow of the names while the message adds calls.
        let parent = self
            .names
            .get(parent)
            .map_or(parent, String::as_str)
            .to_string();
        self.start(&parent);
        if let Some(usage) = self.usage.own(&parent, msg) {
            self.told.push(usage);
        }
        if !self.calls.contains_key(&parent) {
            return;
        }
        let blocks = msg["message"]["content"].as_array().map(Vec::as_slice);
        for b in blocks.unwrap_or_default() {
            let entry = match (msg["type"].as_str(), b["type"].as_str()) {
                (Some("assistant"), Some("text")) => {
                    let text = b["text"].as_str().unwrap_or_default().trim();
                    // Owned: the told entry outlives the message.
                    (!text.is_empty()).then(|| (Kind::Agent, text.to_string()))
                }
                (Some("assistant"), Some("tool_use")) => {
                    let tool = b["name"].as_str().unwrap_or_default();
                    let id = b["id"].as_str().unwrap_or_default();
                    self.call(id, tool, &b["input"], Some(&parent));
                    if self.calls.contains_key(id) && !self.parents.contains_key(id) {
                        // Owned: kept while the session lives, two short ids.
                        self.parents.insert(id.to_string(), parent.clone());
                    }
                    match tool {
                        HANDBACK => b["input"][REPORT]
                            .as_str()
                            .map(|r| (Kind::Agent, r.trim().to_string())),
                        // Allocated: the call as a turn logs one, its name and its input.
                        _ => Some((Kind::Tool, format!("{} {}", name(tool), b["input"]))),
                    }
                }
                (Some("user"), Some("tool_result")) => {
                    let text = show(&b["content"]);
                    let text = match (b["is_error"] == true, text.is_empty()) {
                        (true, _) => format!("error: {text}"),
                        (false, true) => "(no output)".to_string(),
                        (false, false) => text,
                    };
                    Some((Kind::Echo, text))
                }
                // Its thoughts, and anything else: never kept.
                _ => None,
            };
            if let Some((kind, text)) = entry {
                self.told.push(Subagent::Entry {
                    // Copied: each entry names its call, a short id.
                    call: parent.clone(),
                    kind,
                    text,
                });
            }
            // A subagent's own subagent ends with its call's result, as the turn's do: after
            // the result is told, which may end this one too (waiting on its last subagent).
            if b["type"] == "tool_result" {
                let id = b["tool_use_id"].as_str().unwrap_or_default();
                self.result(id, b["is_error"] == true, msg);
            }
        }
    }

    /// The process exited: the subagents still running went with it.
    pub(crate) fn cut(&mut self) {
        self.told.extend(self.usage.cut());
        self.told.extend(self.usage.finish());
        // Allocated: the calls still running, a few, once.
        let running: Vec<String> = self
            .calls
            .keys()
            .filter(|c| !self.ended.contains(*c))
            .cloned()
            .collect();
        for call in running {
            self.end(&call, false);
        }
    }

    /// Subagent `call` runs: its start is told, once.
    fn start(&mut self, call: &str) {
        let Some(c) = self.calls.get_mut(call) else {
            return;
        };
        if let Some(mut start) = c.start.take() {
            if let Subagent::Started { background, .. } = &mut start {
                *background = c.background;
            }
            self.told.push(start);
        }
    }

    /// Subagent `call` goes on in the background: told once it is (else its start says it).
    fn background(&mut self, call: &str) {
        let Some(c) = self.calls.get_mut(call).filter(|c| !c.background) else {
            return;
        };
        c.background = true;
        if c.start.is_none() && !self.ended.contains(call) {
            self.told.push(Subagent::Background {
                // Owned: the told event outlives the call.
                call: call.to_string(),
            });
        }
    }

    /// Task `msg` of subagent `call`, told again under call `id`: it was given more to do.
    fn resumed(&mut self, id: &str, call: String, msg: &Value) {
        // Owned: kept while the session lives, two short ids.
        self.names.insert(id.to_string(), call.clone());
        let Some(c) = self.calls.get_mut(&call) else {
            return;
        };
        // Never started, or still at work: it goes on in the background, said once.
        if c.start.is_some() || !self.ended.remove(&call) {
            self.background(&call);
            return;
        }
        c.background = true;
        self.waiting.remove(&call);
        self.told.push(Subagent::Resumed {
            // Owned: the told event outlives the message.
            task: msg["prompt"].as_str().unwrap_or_default().to_string(),
            call,
            background: true,
        });
    }

    /// Whether one of the subagents `call` started still runs.
    fn runs_below(&self, call: &str) -> bool {
        self.parents
            .iter()
            .any(|(child, parent)| parent == call && !self.ended.contains(child))
    }

    fn end(&mut self, call: &str, ok: bool) {
        // Owned: kept while the session lives, the call's id.
        if !self.ended.insert(call.to_string()) {
            return;
        }
        // A subagent never told (its call refused before it ran) ends unseen.
        if self.calls.get(call).is_some_and(|c| c.start.is_none()) {
            self.told.push(Subagent::Ended {
                // Owned: the told event outlives the call.
                call: call.to_string(),
                ok,
            });
        }
        // The subagent that started it, done and waiting for its last subagent, ends now.
        // Copied: the map's value, a short id, past the borrow of the map.
        if let Some(parent) = self.parents.get(call).cloned()
            && self.waiting.contains(&parent)
            && !self.runs_below(&parent)
        {
            self.waiting.remove(&parent);
            self.end(&parent, true);
        }
    }
}

#[cfg(test)]
mod tests;
