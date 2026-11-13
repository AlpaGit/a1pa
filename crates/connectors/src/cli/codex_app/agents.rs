//! Codex's own sub-agents (its `multi_agent` tools), followed live as Claude Code's are
//! (docs/CONNECTORS.md §6.21). Seen at real trials of Codex 0.166's app server (2026-11-13):
//!
//! - a model whose multi-agent is `v2` tells a sub-agent on the turn's thread by a
//!   `subAgentActivity` item, `started` (its own thread's id, its path, `/root/read_readme`,
//!   whose last part names it), then `completed`; its task is not said;
//! - a model whose multi-agent is `v1` starts one by a `collabAgentToolCall` `spawnAgent`, whose
//!   end names its thread (`receiverThreadIds`) and says its task (`prompt`, whose first sentence
//!   titles it); its end is its own turn's.
//!
//! Either way, its own thread streams on the same connection, under that thread's id: its turn,
//! its messages, its commands and their output, as the turn's do; its turn's end is its end.
//! Waiting on it is a `collabAgentToolCall` (`wait`), nothing to show. Read in the schema, not
//! seen: `interrupted` as it ends, `interacted` (or a turn of its own after its end) when it is
//! given more to do, and a sub-agent started by a sub-agent, told on that one's thread (its
//! parent). Its thoughts are never kept, as a turn's are not.

use std::collections::HashSet;

use alpaa_core::{Kind, Subagent};
use serde_json::Value;

/// What the stream told of the sub-agents so far.
#[derive(Default)]
pub(crate) struct Agents {
    /// The sub-agents' threads, each one's call (its thread's id, the name it goes by).
    threads: HashSet<String>,
    /// Those that ended (each ends once; one given more to do runs again).
    ended: HashSet<String>,
    /// A command or tool call of a sub-agent under way, by the item's id: its output is told
    /// once it ended, only after its start was.
    steps: HashSet<String>,
    /// The sub-agents given more to do since they ended: the message that does it, the first
    /// of their next turn, heads what follows (their first task was told as they started).
    resuming: HashSet<String>,
    /// Told, for the call to hand on (`take`).
    told: Vec<Subagent>,
}

/// The name a sub-agent's path gives it: its last part, words apart (`read_readme`: "read
/// readme").
fn name(path: &str) -> String {
    let last = path.rsplit('/').find(|p| !p.is_empty()).unwrap_or_default();
    // Owned: the told event keeps it.
    last.replace(['_', '-'], " ").trim().to_string()
}

/// The title a task gives a sub-agent that has no name: its first sentence ("Read README.md and
/// report its first line. Change nothing.": "Read README.md and report its first line").
fn title(task: &str) -> String {
    let line = task.lines().map(str::trim).find(|l| !l.is_empty());
    let line = line.unwrap_or_default();
    let first = line.split_once(". ").map_or(line, |(first, _)| first);
    // A first "sentence" of a word or two is no sentence ("1. Read...", "Use e.g. rg"): the
    // whole line then.
    let first = match first.split_whitespace().nth(2) {
        Some(_) => first,
        None => line,
    };
    // Owned: the told event keeps it.
    first.trim_end_matches('.').trim_end().to_string()
}

impl Agents {
    /// What was told since the last time.
    pub(crate) fn take(&mut self) -> Vec<Subagent> {
        std::mem::take(&mut self.told)
    }

    /// The sub-agents' threads the call saw, for them to be taken off once it is over (`tidy`).
    pub(crate) fn threads(&mut self) -> Vec<String> {
        // Owned: the ids leave with the call.
        std::mem::take(&mut self.threads).into_iter().collect()
    }

    /// A notification of Codex's (`method`, `p`): a sub-agent told on a thread, or a step of a
    /// sub-agent's own thread.
    pub(crate) fn note(&mut self, method: &str, p: &Value) {
        let thread = p["threadId"].as_str().unwrap_or_default();
        let item = &p["item"];
        match item["type"].as_str().unwrap_or_default() {
            // Told once, as it starts (its end comes as an item of its own).
            "subAgentActivity" => {
                if method == "item/started" {
                    self.activity(thread, item);
                }
                return;
            }
            // Its thread is known once the call is done.
            "collabAgentToolCall" => {
                if method == "item/completed" && item["tool"] == "spawnAgent" {
                    self.spawned(thread, item);
                }
                return;
            }
            _ => {}
        }
        if !self.threads.contains(thread) {
            return;
        }
        match method {
            "item/started" => self.step(thread, item, true),
            "item/completed" => self.step(thread, item, false),
            // Its own turn: its end ends it, one after its end runs it again.
            "turn/completed" => self.end(thread, p["turn"]["status"] == "completed"),
            "turn/started" => self.resumed(thread),
            _ => {}
        }
    }

    /// The sub-agents a `spawnAgent` call started, said on thread `on`: each thread it names,
    /// with the task the call gave it.
    fn spawned(&mut self, on: &str, item: &Value) {
        let task = item["prompt"].as_str().unwrap_or_default().trim();
        let threads = item["receiverThreadIds"].as_array().into_iter().flatten();
        for call in threads.filter_map(Value::as_str) {
            if call.is_empty() || self.threads.contains(call) {
                continue;
            }
            // Owned: kept while the call lives, the sub-agent's thread.
            self.threads.insert(call.to_string());
            self.told.push(Subagent::Started {
                // Owned: the told event outlives the item.
                call: call.to_string(),
                what: title(task),
                kind: String::new(),
                // Owned: as above.
                task: task.to_string(),
                // Owned: as above; told on a sub-agent's thread, that one started it.
                parent: self.threads.contains(on).then(|| on.to_string()),
                background: false,
                cli: "Codex",
            });
        }
    }

    /// Sub-agent `call` given more to do after its end: it runs again, once.
    fn resumed(&mut self, call: &str) {
        if self.ended.remove(call) {
            // Owned: kept until the message that resumes it comes.
            self.resuming.insert(call.to_string());
            self.told.push(Subagent::Resumed {
                // Owned: the told event outlives the item.
                call: call.to_string(),
                task: String::new(),
                // As it started: the call's end ends it.
                background: false,
            });
        }
    }

    /// A sub-agent started, given more to do, or ended, said on thread `on`.
    fn activity(&mut self, on: &str, item: &Value) {
        let Some(call) = item["agentThreadId"].as_str().filter(|c| !c.is_empty()) else {
            return;
        };
        match item["kind"].as_str().unwrap_or_default() {
            "started" if !self.threads.contains(call) => {
                // Owned: kept while the call lives, the sub-agent's thread.
                self.threads.insert(call.to_string());
                self.told.push(Subagent::Started {
                    // Owned: the told event outlives the item.
                    call: call.to_string(),
                    what: name(item["agentPath"].as_str().unwrap_or_default()),
                    kind: String::new(),
                    task: String::new(),
                    // Owned: as above; told on a sub-agent's thread, that one started it.
                    parent: self.threads.contains(on).then(|| on.to_string()),
                    background: false,
                    cli: "Codex",
                });
            }
            "interacted" => self.resumed(call),
            kind @ ("completed" | "interrupted") => self.end(call, kind == "completed"),
            _ => {}
        }
    }

    /// Sub-agent `call` ended, once.
    fn end(&mut self, call: &str, ok: bool) {
        // Owned: kept while the call lives.
        if self.threads.contains(call) && self.ended.insert(call.to_string()) {
            self.told.push(Subagent::Ended {
                // Owned: the told event outlives the item.
                call: call.to_string(),
                ok,
            });
        }
    }

    /// The call ended: a sub-agent still at work goes with its process, unfinished.
    pub(crate) fn finish(&mut self) {
        // Copied: the ids, a few, past the borrow of the set `end` changes.
        let open: Vec<String> = self
            .threads
            .iter()
            .filter(|t| !self.ended.contains(*t))
            .cloned()
            .collect();
        for call in open {
            self.end(&call, false);
        }
    }

    /// An item of sub-agent `call`'s own thread: a reply (once whole), a command or a tool call
    /// as it starts, its output once it ended. Thoughts are never kept.
    fn step(&mut self, call: &str, item: &Value, started: bool) {
        if item["type"] == "userMessage" {
            if !started && self.resuming.remove(call) {
                let text = item["content"][0]["text"].as_str().unwrap_or_default();
                self.tell(call, Kind::User, text);
            }
            return;
        }
        let id = item["id"].as_str().unwrap_or_default();
        let (kind, text) = match (item["type"].as_str().unwrap_or_default(), started) {
            ("agentMessage", false) => (Kind::Agent, item["text"].as_str().unwrap_or_default()),
            ("commandExecution", true) => {
                (Kind::Tool, item["command"].as_str().unwrap_or_default())
            }
            ("commandExecution", false) => (
                Kind::Echo,
                item["aggregatedOutput"].as_str().unwrap_or_default(),
            ),
            ("mcpToolCall", true) => (Kind::Tool, item["tool"].as_str().unwrap_or_default()),
            ("mcpToolCall", false) => {
                let out = item["result"]["content"][0]["text"].as_str();
                (
                    Kind::Echo,
                    out.or(item["error"]["message"].as_str())
                        .unwrap_or_default(),
                )
            }
            // A file changed is said as it starts; it has no output of its own.
            ("fileChange", true) => {
                let first = item["changes"][0]["path"].as_str().unwrap_or_default();
                return self.tell(call, Kind::Tool, first);
            }
            _ => return,
        };
        // An output comes only after its step was told (a step begun before its sub-agent was
        // known has none).
        if kind == Kind::Echo && !self.steps.remove(id) {
            return;
        }
        if kind == Kind::Tool && !id.is_empty() {
            // Owned: kept until its output comes.
            self.steps.insert(id.to_string());
        }
        self.tell(call, kind, text);
    }

    /// An entry of sub-agent `call`'s thread, when it says something.
    fn tell(&mut self, call: &str, kind: Kind, text: &str) {
        if text.trim().is_empty() {
            return;
        }
        self.told.push(Subagent::Entry {
            // Owned: the told event outlives the item.
            call: call.to_string(),
            kind,
            text: text.trim_end().to_string(),
        });
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    const PARENT: &str = "th-parent";
    const CHILD: &str = "th-child";

    fn item(thread: &str, item: Value) -> Value {
        json!({"threadId": thread, "turnId": "t", "item": item})
    }

    /// As Codex 0.166 said it at the trial: the sub-agent started on the turn's thread, its own
    /// thread's command, output and reply, then its end; a wait between, nothing to show.
    #[test]
    fn a_sub_agent_is_told_with_its_thread_and_its_end() {
        let mut a = Agents::default();
        let activity = |kind: &str| {
            json!({"type": "subAgentActivity", "id": "call_1", "kind": kind,
                "agentThreadId": CHILD, "agentPath": "/root/read_readme"})
        };
        a.note("item/started", &item(PARENT, activity("started")));
        a.note("item/completed", &item(PARENT, activity("started")));
        let wait = json!({"type": "collabAgentToolCall", "id": "w", "tool": "wait",
            "receiverThreadIds": []});
        a.note("item/started", &item(PARENT, wait));
        let cmd = |output: Value| {
            json!({"type": "commandExecution", "id": "exec-1",
                "command": "Get-Content README.md -TotalCount 1", "aggregatedOutput": output})
        };
        a.note("item/started", &item(CHILD, cmd(Value::Null)));
        a.note("item/completed", &item(CHILD, cmd(json!("Hello.\r\n"))));
        let reasoning = json!({"type": "reasoning", "id": "rs", "summary": ["thinking"]});
        a.note("item/completed", &item(CHILD, reasoning));
        let reply = json!({"type": "agentMessage", "id": "m", "text": "Hello."});
        a.note("item/completed", &item(CHILD, reply));
        a.note("item/started", &item(PARENT, activity("completed")));
        a.finish();
        assert_eq!(
            a.take(),
            vec![
                Subagent::Started {
                    call: CHILD.into(),
                    what: "read readme".into(),
                    kind: String::new(),
                    task: String::new(),
                    parent: None,
                    background: false,
                    cli: "Codex",
                },
                Subagent::Entry {
                    call: CHILD.into(),
                    kind: Kind::Tool,
                    text: "Get-Content README.md -TotalCount 1".into(),
                },
                Subagent::Entry {
                    call: CHILD.into(),
                    kind: Kind::Echo,
                    text: "Hello.".into(),
                },
                Subagent::Entry {
                    call: CHILD.into(),
                    kind: Kind::Agent,
                    text: "Hello.".into(),
                },
                Subagent::Ended {
                    call: CHILD.into(),
                    ok: true,
                },
            ]
        );
    }

    /// One a sub-agent starts has it as parent; one still at work when the call ends goes
    /// with it, unfinished; one given more to do after its end runs again.
    #[test]
    fn a_sub_agent_of_a_sub_agent_has_its_parent_and_the_end_of_the_call_ends_them() {
        let mut a = Agents::default();
        let started = |thread: &str, path: &str| {
            json!({"type": "subAgentActivity", "id": "c", "kind": "started",
                "agentThreadId": thread, "agentPath": path})
        };
        a.note("item/started", &item(PARENT, started(CHILD, "/root/scout")));
        a.note(
            "item/started",
            &item(CHILD, started("th-grand", "/root/scout/deep-dive")),
        );
        let ended = json!({"type": "subAgentActivity", "id": "e", "kind": "completed",
            "agentThreadId": CHILD, "agentPath": "/root/scout"});
        a.note("item/started", &item(PARENT, ended));
        let again = json!({"type": "subAgentActivity", "id": "i", "kind": "interacted",
            "agentThreadId": CHILD, "agentPath": "/root/scout"});
        a.note("item/started", &item(PARENT, again));
        a.finish();
        let told = a.take();
        assert!(
            matches!(&told[1], Subagent::Started { parent: Some(p), what, .. }
            if p == CHILD && what == "deep dive")
        );
        assert!(
            matches!(&told[3], Subagent::Resumed { call, background: false, .. } if call == CHILD)
        );
        let ends: Vec<_> = told
            .iter()
            .filter_map(|t| match t {
                Subagent::Ended { call, ok } => Some((call.as_str(), *ok)),
                _ => None,
            })
            .collect();
        assert_eq!(ends.len(), 3, "{told:?}");
        assert!(ends.contains(&(CHILD, true)) && ends.contains(&("th-grand", false)));
    }

    /// As Codex 0.166 said it at the trial, a model whose multi-agent is `v1`: the call that
    /// starts it names its thread only once done, its own thread says its task (already told)
    /// and its steps, its turn's end is its end; a turn of its own after that runs it again.
    #[test]
    fn a_v1_sub_agent_is_told_by_the_call_that_starts_it_and_ends_with_its_turn() {
        let mut a = Agents::default();
        let task = "Read README.md in the current folder and report its first line. Do not \
            change anything.";
        let spawn = |threads: Value| {
            json!({"type": "collabAgentToolCall", "id": "exec-28", "tool": "spawnAgent",
                "senderThreadId": PARENT, "receiverThreadIds": threads, "prompt": task})
        };
        a.note("item/started", &item(PARENT, spawn(json!([]))));
        a.note("item/completed", &item(PARENT, spawn(json!([CHILD]))));
        let turn =
            |status: &str| json!({"threadId": CHILD, "turn": {"id": "t2", "status": status}});
        a.note("turn/started", &turn("inProgress"));
        let said = json!({"type": "userMessage", "id": "u",
            "content": [{"type": "text", "text": task}]});
        a.note("item/completed", &item(CHILD, said));
        let reply = json!({"type": "agentMessage", "id": "m", "text": "The first line: `# p21`"});
        a.note("item/completed", &item(CHILD, reply));
        a.note("turn/completed", &turn("completed"));
        let wait = json!({"type": "collabAgentToolCall", "id": "w", "tool": "wait",
            "receiverThreadIds": [CHILD]});
        a.note("item/completed", &item(PARENT, wait));
        a.note("turn/started", &turn("inProgress"));
        let again = json!({"type": "userMessage", "id": "u2",
            "content": [{"type": "text", "text": "Now count its lines."}]});
        a.note("item/completed", &item(CHILD, again));
        a.note("turn/completed", &turn("interrupted"));
        let told = a.take();
        assert_eq!(
            title("1. Read README.md. Then stop."),
            "1. Read README.md. Then stop"
        );
        assert_eq!(
            told[..3],
            [
                Subagent::Started {
                    call: CHILD.into(),
                    what: "Read README.md in the current folder and report its first line".into(),
                    kind: String::new(),
                    task: task.into(),
                    parent: None,
                    background: false,
                    cli: "Codex",
                },
                Subagent::Entry {
                    call: CHILD.into(),
                    kind: Kind::Agent,
                    text: "The first line: `# p21`".into(),
                },
                Subagent::Ended {
                    call: CHILD.into(),
                    ok: true,
                },
            ]
        );
        assert!(
            matches!(&told[3..], [
                Subagent::Resumed { call, .. },
                Subagent::Entry { kind: Kind::User, text, .. },
                Subagent::Ended { ok: false, .. },
            ] if call == CHILD && text == "Now count its lines."),
            "{told:?}"
        );
    }
}
