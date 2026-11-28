//! What an agent tells of a turn (`session/update`), read into our events: its reply
//! (`agent_message_chunk`), its thoughts (`agent_thought_chunk`, shown, never logged), and its
//! tool calls (`tool_call`, then `tool_call_update` until `completed` or `failed`). The rest
//! (its plan, its commands, its mode) changes nothing of what is logged.
//!
//! A tool call is logged as it starts, its result as it ends; a reply is logged once it ends (a
//! tool call starts or finishes, an Antigravity model step reports its usage, or the turn ends),
//! so the journal keeps every step in its order.

use std::collections::{HashMap, HashSet};

use alpaa_core::{Event, Kind, Usage};
use serde_json::{Map, Value};

use crate::agent::wire::Live;
use crate::cli::show;

/// A tool call of the turn: what its updates told so far, and whether its call and its result
/// were logged.
#[derive(Default)]
struct Step {
    fields: Map<String, Value>,
    logged: bool,
    done: bool,
}

pub(crate) struct Updates {
    live: Live,
    /// The reply being written: logged once it ends.
    reply: String,
    /// How much of `reply` streamed out.
    shown: usize,
    /// The agent words some failures and its plan's limit as a whole reply (Antigravity:
    /// `antigravity::may_fail`): a reply that may still be one is held, unshown, until it cannot
    /// or it ends.
    pub screen: bool,
    /// The last reply logged: the turn's answer.
    pub last: String,
    steps: HashMap<String, Step>,
    /// The calls the user declined, and what their result says (`refusal`): only those say so
    /// in the journal.
    pub denied: HashMap<String, &'static str>,
    /// The calls refused by the mode without asking (a chat): never put on the user.
    pub refused: HashSet<String>,
}

impl Updates {
    pub(crate) fn new(live: Live) -> Updates {
        Updates {
            live,
            reply: String::new(),
            shown: 0,
            screen: false,
            last: String::new(),
            steps: HashMap::new(),
            denied: HashMap::new(),
            refused: HashSet::new(),
        }
    }

    /// What streamed since the last finished message, to log, cut, when the call ends early.
    pub(crate) fn seen(&self) -> &[(Kind, String)] {
        &self.live.seen
    }

    pub(crate) fn send(&self, event: Event) {
        self.live.send(event);
    }

    /// Reads one update.
    pub(crate) fn note(&mut self, u: &Value) {
        match u["sessionUpdate"].as_str().unwrap_or_default() {
            "agent_message_chunk" => {
                if let Some(text) = text_of(&u["content"]) {
                    // Resumed steps in the same prompt (Antigravity after a tool result) often
                    // open with blank lines to separate their own terminal stream.
                    let text = if self.reply.is_empty() {
                        text.trim_start_matches(['\r', '\n'])
                    } else {
                        text
                    };
                    if !text.is_empty() {
                        self.reply.push_str(text);
                        if !(self.screen && super::antigravity::may_fail(&self.reply)) {
                            self.show();
                        }
                    }
                }
            }
            "agent_thought_chunk" => {
                if let Some(text) = text_of(&u["content"]).filter(|t| !t.is_empty()) {
                    self.live.thought(text);
                }
            }
            // A call is logged once its input is there: when it runs, is asked about, or ends
            // (`pending` may still stream its input).
            "tool_call" | "tool_call_update" => {
                let step = self.merge(u);
                if matches!(step["status"].as_str(), Some("in_progress")) || ended(u) {
                    self.call(&step);
                }
                if ended(u) {
                    self.result(&step);
                }
            }
            // Antigravity ends each model step with `usage_update` (used > 0). While a background
            // command runs, the next tool call or result may come minutes later, so finishing the
            // reply here shows its final word at once instead of leaving it held in streaming.
            // A reply that may still be Antigravity's own failure or plan limit stays held until
            // the prompt's answer checks it.
            // agy counts a step once its generation ended, after its last words (measured on agy
            // 1.5.19, 2026-11-28): the count never cuts a reply in two.
            "usage_update"
                if self.screen && u["used"].as_u64().is_some_and(|n| n > 0) && !self.held() =>
            {
                self.end_reply();
            }
            // Its plan, as it now stands, for the card.
            "plan" => {
                if let Some(todos) = alpaa_core::todos::from_acp_plan(u) {
                    self.live.send(Event::Todos(todos));
                }
            }
            _ => {}
        }
    }

    /// What `u` tells of its tool call, merged into what the call's updates told before: the
    /// call as it stands now.
    fn merge(&mut self, u: &Value) -> Value {
        let Some(id) = u["toolCallId"].as_str() else {
            return u.clone();
        };
        // Owned: the step is kept by id until its result.
        let step = self.steps.entry(id.to_string()).or_default();
        if let Value::Object(fields) = u {
            for (k, v) in fields {
                if !v.is_null() {
                    step.fields.insert(k.clone(), v.clone());
                }
            }
        }
        Value::Object(step.fields.clone())
    }

    /// A call the agent asks permission for: logged now, as it stands, before the user answers.
    pub(crate) fn started(&mut self, call: &Value) {
        let step = self.merge(call);
        self.call(&step);
    }

    /// The reply written so far, logged as one message.
    /// The agent asks again on its own: what streamed of the failed attempt goes, unlogged.
    pub(crate) fn retry(&mut self, why: &str, wait_ms: u64) {
        self.reply.clear();
        self.shown = 0;
        self.live.seen.clear();
        self.live.send(Event::Retry {
            // Owned: the event outlives the line it was read from.
            why: why.to_string(),
            wait_ms,
        });
    }

    /// What of the reply was held streams out now.
    fn show(&mut self) {
        if let Some(rest) = self.reply.get(self.shown..).filter(|r| !r.is_empty()) {
            self.live.text(rest);
            self.shown = self.reply.len();
        }
    }

    /// The reply written so far, not ended yet.
    pub(crate) fn writing(&self) -> &str {
        &self.reply
    }

    /// The reply written so far may still be Antigravity's own failure or plan limit: it stays
    /// held, neither ended nor logged, until the prompt's answer checks it (`said_failure`).
    fn held(&self) -> bool {
        self.screen && !self.reply.trim().is_empty() && super::antigravity::may_fail(&self.reply)
    }

    /// Whether a tool call of the turn is under way: told (forming its input, waiting for a
    /// permission or running), not ended.
    pub(crate) fn tool_running(&self) -> bool {
        self.steps.values().any(|s| !s.done)
    }

    /// The reply written so far is no reply of the model's (`antigravity::limit`): it goes, never
    /// shown (it was held) nor logged.
    pub(crate) fn drop_reply(&mut self) {
        self.reply.clear();
        self.shown = 0;
    }

    pub(crate) fn end_reply(&mut self) {
        if self.reply.trim().is_empty() {
            self.reply.clear();
            self.shown = 0;
            return;
        }
        self.show();
        self.shown = 0;
        let text = std::mem::take(&mut self.reply);
        self.live.send(Event::Entry {
            kind: Kind::Agent,
            // Owned: the turn's answer, once it ends, is its last reply.
            text: text.clone(),
        });
        self.live.seen.clear();
        self.last = text;
    }

    /// A tool call, logged once, as it starts (the reply before it ends there).
    fn call(&mut self, u: &Value) {
        let Some(id) = u["toolCallId"].as_str() else {
            return;
        };
        if self.steps.get(id).is_some_and(|s| s.logged) {
            return;
        }
        if !self.held() {
            self.end_reply();
        }
        // Owned: the step is kept by id until its result.
        self.steps.entry(id.to_string()).or_default().logged = true;
        self.live.send(Event::Entry {
            kind: Kind::Tool,
            text: call_text(u),
        });
        self.live.seen.clear();
    }

    /// A tool call's result, logged once, as it ends (a reply written while it ran ends first).
    fn result(&mut self, u: &Value) {
        let Some(id) = u["toolCallId"].as_str() else {
            return;
        };
        if self.steps.get(id).is_some_and(|s| s.done) {
            return;
        }
        if !self.held() {
            self.end_reply();
        }
        // Owned: the step is kept by id until the turn ends.
        self.steps.entry(id.to_string()).or_default().done = true;
        let text = if let Some(words) = self.denied.get(id) {
            format!("error: {words}")
        } else if self.refused.contains(id) {
            "error: declined".to_string()
        } else {
            let said = result_text(u);
            if u["status"] == "failed" {
                format!("error: {said}")
            } else {
                said
            }
        };
        self.live.send(Event::Entry {
            kind: Kind::Echo,
            text,
        });
    }
}

/// Whether an update ends its tool call.
fn ended(u: &Value) -> bool {
    matches!(u["status"].as_str(), Some("completed" | "failed"))
}

/// A content block's text.
fn text_of(content: &Value) -> Option<&str> {
    (content["type"] == "text")
        .then(|| content["text"].as_str())
        .flatten()
}

/// A tool call as the journal keeps it: what it does, by the protocol's word for it (its
/// `kind`, which every interface's summary of a turn reads), and its input with the agent's
/// title and its tool's name first.
fn call_text(u: &Value) -> String {
    let kind = u["kind"].as_str().unwrap_or("other");
    let mut input = Map::new();
    if let Some(title) = u["title"].as_str() {
        input.insert("title".into(), Value::from(title));
    }
    if let Some(name) = u["name"].as_str().filter(|n| !n.trim().is_empty()) {
        input.insert("tool".into(), Value::from(name));
    }
    match &u["rawInput"] {
        Value::Object(fields) => {
            for (k, v) in fields {
                input.insert(k.clone(), v.clone());
            }
        }
        Value::Null => {}
        other => {
            input.insert("input".into(), other.clone());
        }
    }
    let paths: Vec<Value> = u["locations"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|l| l["path"].as_str().map(Value::from))
        .collect();
    if !paths.is_empty() && !input.contains_key("path") {
        input.insert("paths".into(), Value::Array(paths));
    }
    format!("{kind} {}", Value::Object(input))
}

/// A tool call's result: its content (text, a change, a terminal), else its raw output.
fn result_text(u: &Value) -> String {
    let parts: Vec<String> = u["content"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|c| match c["type"].as_str()? {
            "content" => Some(show(&Value::Array(vec![c["content"].clone()]))),
            "diff" => Some(format!(
                "changed {}",
                c["path"].as_str().unwrap_or_default()
            )),
            _ => None,
        })
        .filter(|t| !t.is_empty())
        .collect();
    if !parts.is_empty() {
        return parts.join("\n");
    }
    show(&u["rawOutput"])
}

/// The draft does not settle whether input includes cache or output includes thoughts. Keep a
/// breakdown only when the total uniquely identifies those categories. It cannot establish
/// whether the agent counted one turn or its whole session.
pub(crate) fn usage_of(v: &Value) -> Option<Usage> {
    let n = |k: &str| v[k].as_u64();
    let input = n("inputTokens")?;
    let output = n("outputTokens")?;
    let total = n("totalTokens")?;
    let optional = |key: &str| match v.get(key) {
        None | Some(Value::Null) => Some(0),
        Some(value) => value.as_u64(),
    };
    let read = optional("cachedReadTokens")?;
    let write = optional("cachedWriteTokens")?;
    let thought = optional("thoughtTokens")?;
    let cache = read.checked_add(write)?;
    let mut matched = None;
    // Read and write may each be included independently. Equal amounts merely repeat the
    // same candidate, which is compared by value below without allocating a set.
    for included_cache in [0, read, write, cache] {
        let Some(fresh) = input.checked_sub(included_cache) else {
            continue;
        };
        for included_thought in [true, false] {
            let produced = match included_thought {
                true if thought <= output => Some(output),
                true => None,
                false => output.checked_add(thought),
            };
            let Some(produced) = produced else { continue };
            if fresh
                .checked_add(cache)
                .and_then(|n| n.checked_add(produced))
                != Some(total)
            {
                continue;
            }
            let usage = Usage {
                input: fresh,
                cache_read: read,
                cache_write: write,
                output: produced,
                web_searches: 0,
                cache_write_long: 0,
            };
            if matched.as_ref().is_some_and(|previous| previous != &usage) {
                return None;
            }
            matched = Some(usage);
        }
    }
    matched
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cli::DECLINED;
    use serde_json::json;
    use tokio::sync::mpsc::unbounded_channel;

    fn entries(rx: &mut tokio::sync::mpsc::UnboundedReceiver<Event>) -> Vec<(Kind, String)> {
        std::iter::from_fn(|| rx.try_recv().ok())
            .filter_map(|e| match e {
                Event::Entry { kind, text } => Some((kind, text)),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn its_plan_is_told_as_it_stands() {
        let (tx, mut rx) = unbounded_channel();
        let mut u = Updates::new(Live::new(tx));
        u.note(&json!({"sessionUpdate": "plan", "entries": [
            {"content": "Look", "priority": "high", "status": "completed"},
            {"content": "Fix", "priority": "medium", "status": "pending"},
        ]}));
        let told: Vec<Event> = std::iter::from_fn(|| rx.try_recv().ok()).collect();
        assert!(
            matches!(&told[..], [Event::Todos(t)] if t.len() == 2 && t[0].state == alpaa_core::TodoState::Done),
            "{told:?}"
        );
    }

    /// A reply, a tool call and its result, then the rest of the reply: each step logged in its
    /// order, thoughts never.
    #[test]
    fn a_turn_reads_into_its_steps() {
        let (tx, mut rx) = unbounded_channel();
        let mut u = Updates::new(Live::new(tx));
        u.note(&json!({"sessionUpdate": "agent_thought_chunk", "content": {"type": "text", "text": "hmm"}}));
        u.note(&json!({"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "Let me "}}));
        u.note(&json!({"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "look."}}));
        u.note(&json!({"sessionUpdate": "tool_call", "toolCallId": "c1", "title": "List", "kind": "execute", "status": "pending", "rawInput": {"command": "ls"}}));
        u.note(&json!({"sessionUpdate": "tool_call_update", "toolCallId": "c1", "status": "in_progress"}));
        u.note(&json!({"sessionUpdate": "tool_call_update", "toolCallId": "c1", "status": "completed", "content": [{"type": "content", "content": {"type": "text", "text": "a.rs"}}]}));
        u.note(&json!({"sessionUpdate": "tool_call_update", "toolCallId": "c1", "status": "completed"}));
        u.note(&json!({"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "One file."}}));
        u.end_reply();
        assert_eq!(
            entries(&mut rx),
            [
                (Kind::Agent, "Let me look.".to_string()),
                (
                    Kind::Tool,
                    r#"execute {"title":"List","command":"ls"}"#.to_string()
                ),
                (Kind::Echo, "a.rs".to_string()),
                (Kind::Agent, "One file.".to_string()),
            ]
        );
        assert_eq!(u.last, "One file.");
        assert!(u.seen().is_empty());
    }

    /// A reply written while a background command runs finishes on Antigravity's `usage_update`,
    /// before the command's result arrives; a resumed step's leading blank lines are dropped.
    /// The updates come in the order agy 1.5.19 sent them on 2026-11-28.
    #[test]
    fn antigravity_step_finishes_on_usage_update_while_a_tool_runs() {
        let (tx, mut rx) = unbounded_channel();
        let mut u = Updates::new(Live::new(tx));
        u.screen = true;
        u.note(
            &json!({"sessionUpdate": "tool_call", "toolCallId": "bg", "title": "Build",
            "kind": "execute", "status": "in_progress", "rawInput": {"command": "cargo test"}}),
        );
        u.note(&json!({"sessionUpdate": "agent_message_chunk",
            "content": {"type": "text", "text": "Waiting for the build to finish."}}));
        // Initial zero usage changes nothing; a positive count ends the step's reply at once.
        u.note(&json!({"sessionUpdate": "usage_update", "used": 0, "size": 1048576}));
        assert_eq!(u.writing(), "Waiting for the build to finish.");
        u.note(&json!({"sessionUpdate": "usage_update", "used": 2966, "size": 1048576}));
        assert!(u.writing().is_empty());
        assert_eq!(
            entries(&mut rx),
            [
                (
                    Kind::Tool,
                    r#"execute {"title":"Build","command":"cargo test"}"#.to_string()
                ),
                (Kind::Agent, "Waiting for the build to finish.".to_string()),
            ]
        );
        // The background command finishes later, then the next step starts with blank lines.
        u.note(
            &json!({"sessionUpdate": "tool_call_update", "toolCallId": "bg",
            "status": "completed", "rawOutput": "ok"}),
        );
        u.note(&json!({"sessionUpdate": "agent_message_chunk",
            "content": {"type": "text", "text": "\n\n"}}));
        u.note(&json!({"sessionUpdate": "agent_message_chunk",
            "content": {"type": "text", "text": "\nDone."}}));
        u.note(&json!({"sessionUpdate": "usage_update", "used": 3283, "size": 1048576}));
        u.end_reply();
        assert_eq!(
            entries(&mut rx),
            [
                (Kind::Echo, "ok".to_string()),
                (Kind::Agent, "Done.".to_string()),
            ]
        );
        assert_eq!(u.last, "Done.");
    }

    /// Antigravity's failure and plan-limit replies stay held across `usage_update`, a tool
    /// result and a call first seen ended, so the prompt's answer still catches them and drops
    /// them unlogged.
    #[test]
    fn antigravity_failure_stays_held_across_usage_update_and_tool_result() {
        for said in [
            format!(
                "\n{} failed to construct executor: bad state",
                crate::classify::AGY_WARNING
            ),
            "Usage Limit Reached\n\nYou have reached your current quota for this period.".into(),
        ] {
            let (tx, mut rx) = unbounded_channel();
            let mut u = Updates::new(Live::new(tx));
            u.screen = true;
            u.note(&json!({"sessionUpdate": "tool_call", "toolCallId": "bg",
                "kind": "execute", "status": "in_progress"}));
            u.note(&json!({"sessionUpdate": "agent_message_chunk",
                "content": {"type": "text", "text": said}}));
            u.note(&json!({"sessionUpdate": "usage_update", "used": 2966, "size": 1048576}));
            u.note(
                &json!({"sessionUpdate": "tool_call_update", "toolCallId": "bg",
                "status": "failed", "rawOutput": "stopped"}),
            );
            u.note(&json!({"sessionUpdate": "tool_call", "toolCallId": "quick",
                "kind": "read", "status": "completed", "rawOutput": "read"}));
            assert!(
                !u.writing().is_empty(),
                "failure reply must remain for said_failure()"
            );
            assert!(
                entries(&mut rx).iter().all(|(k, _)| *k != Kind::Agent),
                "failure reply must not be logged as an agent message"
            );
        }
    }

    /// Any ACP agent that writes a reply while a tool runs still logs that reply before the tool's
    /// result, even without `usage_update`.
    #[test]
    fn reply_during_a_running_tool_is_logged_before_its_result() {
        let (tx, mut rx) = unbounded_channel();
        let mut u = Updates::new(Live::new(tx));
        u.note(&json!({"sessionUpdate": "tool_call", "toolCallId": "bg",
            "kind": "execute", "status": "in_progress"}));
        u.note(&json!({"sessionUpdate": "agent_message_chunk",
            "content": {"type": "text", "text": "Still running."}}));
        u.note(
            &json!({"sessionUpdate": "tool_call_update", "toolCallId": "bg",
            "status": "completed", "rawOutput": "done"}),
        );
        u.note(&json!({"sessionUpdate": "agent_message_chunk",
            "content": {"type": "text", "text": "All good."}}));
        u.end_reply();
        assert_eq!(
            entries(&mut rx),
            [
                (Kind::Tool, "execute {}".to_string()),
                (Kind::Agent, "Still running.".to_string()),
                (Kind::Echo, "done".to_string()),
                (Kind::Agent, "All good.".to_string()),
            ]
        );
    }

    /// A call seen only once it ended, a failure, a change, and a call the user declined.
    #[test]
    fn results_say_what_came_of_each_call() {
        let (tx, mut rx) = unbounded_channel();
        let mut u = Updates::new(Live::new(tx));
        u.denied.insert("no".into(), DECLINED);
        u.note(&json!({"sessionUpdate": "tool_call_update", "toolCallId": "x", "kind": "read", "status": "failed", "rawOutput": "not found", "locations": [{"path": "/d/a"}]}));
        u.note(&json!({"sessionUpdate": "tool_call", "toolCallId": "e", "kind": "edit", "status": "completed", "content": [{"type": "diff", "path": "/d/b", "oldText": "a", "newText": "b"}]}));
        u.note(&json!({"sessionUpdate": "tool_call", "toolCallId": "no", "kind": "execute", "status": "pending", "rawInput": {"command": "rm x"}}));
        u.note(
            &json!({"sessionUpdate": "tool_call_update", "toolCallId": "no", "status": "failed"}),
        );
        assert_eq!(
            entries(&mut rx),
            [
                (Kind::Tool, r#"read {"paths":["/d/a"]}"#.to_string()),
                (Kind::Echo, "error: not found".to_string()),
                (Kind::Tool, "edit {}".to_string()),
                (Kind::Echo, "changed /d/b".to_string()),
                (Kind::Tool, r#"execute {"command":"rm x"}"#.to_string()),
                (Kind::Echo, format!("error: {DECLINED}")),
            ]
        );
    }

    #[test]
    fn usage_as_an_agent_counts_it() {
        assert_eq!(
            usage_of(
                &json!({"inputTokens": 100, "cachedReadTokens": 90, "outputTokens": 5, "totalTokens": 105})
            ),
            Some(Usage {
                input: 10,
                cache_read: 90,
                cache_write: 0,
                output: 5,
                web_searches: 0,
                cache_write_long: 0,
            })
        );
        assert_eq!(usage_of(&json!({"used": 5})), None);
        for field in ["cachedReadTokens", "cachedWriteTokens", "thoughtTokens"] {
            for invalid in [json!(-1), json!(1.5), json!("3")] {
                let mut usage = json!({"inputTokens": 50, "outputTokens": 3, "totalTokens": 53});
                usage[field] = invalid;
                assert_eq!(usage_of(&usage), None);
            }
        }
    }
}
