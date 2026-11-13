//! What Codex's app server tells of a turn, read into our events (its protocol as its schema
//! says it): `item/agentMessage/delta` (live text),
//! `item/reasoning/summaryTextDelta` (live thoughts), `item/started` and `item/completed` (each
//! item: `agentMessage`, `reasoning`, `commandExecution` with `command`, `cwd`, `status`,
//! `exitCode`, `aggregatedOutput`; `fileChange` with its `changes`; `mcpToolCall`; `webSearch`;
//! others of its own), `thread/tokenUsage/updated` (each request's usage, `last`), `error` (with
//! `willRetry`: Codex asks again on its own), and `turn/completed` (its `status` and `error`).
//!
//! A tool call is logged as it starts, its result as it completes: both reach the journal as
//! they arrive, an approval in between.

use std::collections::{HashMap, HashSet};

use alpaa_core::{Event, Kind, Usage};
use serde_json::{Map, Value, json};

use crate::agent::wire::Live;
use crate::cli::{SERVER, show};

/// A turn's end, as `turn/completed` says it.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Outcome {
    pub ok: bool,
    /// The turn's reply (ok), or why it failed.
    pub text: String,
    /// Codex's own word on a failure (`codexErrorInfo`).
    pub info: Value,
}

pub(crate) struct AppStream {
    live: Live,
    /// Items whose call was logged.
    logged: HashSet<String>,
    /// Items whose text streamed.
    streamed: HashSet<String>,
    /// What each tool item does, as it started: what its approval shows.
    pub doing: HashMap<String, String>,
    /// The replies since the last tool result: the turn's answer once it ends.
    reply: Vec<String>,
    /// Each thread's tokens so far: a usage told again is not counted twice.
    tokens: HashMap<String, u64>,
    /// The items whose approval the user declined, and what their result says
    /// (`cli::refusal`): only those say so in the journal.
    pub denied: HashMap<String, &'static str>,
    /// The model answered: the session works.
    pub began: bool,
    /// The last error Codex told.
    pub error: Option<String>,
}

impl AppStream {
    pub(crate) fn new(live: Live) -> AppStream {
        AppStream {
            live,
            logged: HashSet::new(),
            streamed: HashSet::new(),
            doing: HashMap::new(),
            reply: Vec::new(),
            tokens: HashMap::new(),
            denied: HashMap::new(),
            began: false,
            error: None,
        }
    }

    /// What streamed since the last finished message, to log, cut, when the call ends early.
    pub(crate) fn seen(&self) -> &[(Kind, String)] {
        &self.live.seen
    }

    /// Reads one notification about `turn` (None: a turn whose id is not known yet); the turn's
    /// end once it comes.
    pub(crate) fn note(&mut self, method: &str, p: &Value, turn: Option<&str>) -> Option<Outcome> {
        let ours = |t: &Value| {
            let id = t["id"].as_str();
            turn.is_none_or(|turn| id.is_none_or(|id| id == turn))
        };
        match method {
            "item/agentMessage/delta" => {
                if let Some(delta) = p["delta"].as_str().filter(|d| !d.is_empty()) {
                    self.began = true;
                    self.streamed.insert(key(&p["itemId"]));
                    self.live.text(delta);
                }
            }
            "item/reasoning/summaryTextDelta" => {
                if let Some(delta) = p["delta"].as_str().filter(|d| !d.is_empty()) {
                    self.began = true;
                    self.streamed.insert(key(&p["itemId"]));
                    self.live.thought(delta);
                }
            }
            "item/reasoning/summaryPartAdded" if p["summaryIndex"].as_u64() > Some(0) => {
                self.live.thought("\n\n");
            }
            // Its plan, as it now stands, for the card (this turn's, not another thread's).
            "turn/plan/updated"
                if turn.is_none_or(|t| p["turnId"].as_str().is_none_or(|id| id == t)) =>
            {
                if let Some(todos) = alpaa_core::todos::from_codex_plan(p) {
                    self.live.send(Event::Todos(todos));
                }
            }
            "item/started" => self.started(&p["item"]),
            "item/completed" => self.completed(&p["item"]),
            "thread/tokenUsage/updated" => self.usage(p),
            "error" => {
                let why = p["error"]["message"]
                    .as_str()
                    .unwrap_or("Codex reported an error.")
                    .to_string();
                tracing::debug!("codex: {why}");
                if p["willRetry"] == true {
                    // Codex asks again on its own: what streamed of the failed request goes.
                    self.live.seen.clear();
                    self.live.send(Event::Retry {
                        why: why.clone(),
                        wait_ms: 0,
                    });
                }
                self.error = Some(why);
            }
            "turn/completed" if ours(&p["turn"]) => return Some(self.end(&p["turn"])),
            _ => {}
        }
        None
    }

    fn end(&mut self, t: &Value) -> Outcome {
        let reply = std::mem::take(&mut self.reply).join("\n\n");
        match t["status"].as_str().unwrap_or_default() {
            "completed" => Outcome {
                ok: true,
                text: reply,
                info: Value::Null,
            },
            status => {
                let e = &t["error"];
                let message = e["message"].as_str().unwrap_or_default();
                let details = e["additionalDetails"].as_str().unwrap_or_default();
                let text = [message, details]
                    .into_iter()
                    .filter(|s| !s.trim().is_empty())
                    .collect::<Vec<_>>()
                    .join("\n");
                let text = if text.is_empty() {
                    format!("Codex ended the turn: {status}.")
                } else {
                    text
                };
                Outcome {
                    ok: false,
                    text,
                    info: e["codexErrorInfo"].clone(),
                }
            }
        }
    }

    /// A thread's usage (`thread/tokenUsage/updated`): its last request's, unless told already.
    pub(crate) fn usage(&mut self, p: &Value) {
        let u = &p["tokenUsage"];
        let thread = p["threadId"].as_str().unwrap_or_default().to_string();
        if let Some(total) = u["total"]["totalTokens"].as_u64() {
            if self.tokens.get(&thread) == Some(&total) {
                return;
            }
            self.tokens.insert(thread, total);
        }
        let last = &u["last"];
        let get = |k: &str| last[k].as_u64().unwrap_or(0);
        let (read, write) = (get("cachedInputTokens"), get("cacheWriteInputTokens"));
        self.began = true;
        self.live.send(Event::Usage(Usage {
            input: get("inputTokens").saturating_sub(read + write),
            cache_read: read,
            cache_write: write,
            output: get("outputTokens"),
            web_searches: 0,
            cache_write_long: 0,
        }));
    }

    fn started(&mut self, item: &Value) {
        let ty = item["type"].as_str().unwrap_or_default();
        if matches!(ty, "agentMessage" | "reasoning") {
            self.began = true;
        }
        self.log_call(item);
    }

    /// Logs a tool item's call, once.
    fn log_call(&mut self, item: &Value) {
        let Some(call) = call(item) else { return };
        let id = key(&item["id"]);
        if !self.logged.insert(id.clone()) {
            return;
        }
        self.began = true;
        if let Some(doing) = doing(item) {
            self.doing.insert(id, doing);
        }
        self.live.send(Event::Entry {
            kind: Kind::Tool,
            text: call,
        });
    }

    fn completed(&mut self, item: &Value) {
        let id = key(&item["id"]);
        match item["type"].as_str().unwrap_or_default() {
            "agentMessage" => {
                let text = item["text"].as_str().unwrap_or_default().trim();
                if text.is_empty() {
                    return;
                }
                self.began = true;
                if !self.streamed.contains(&id) {
                    self.live.text(text);
                }
                self.live.send(Event::Entry {
                    kind: Kind::Agent,
                    text: text.to_string(),
                });
                self.live.seen.clear();
                self.reply.push(text.to_string());
            }
            // A thought that did not stream shows whole.
            "reasoning" if !self.streamed.contains(&id) => {
                let parts: Vec<&str> = item["summary"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str)
                    .collect();
                if !parts.is_empty() {
                    self.live.thought(&parts.join("\n\n"));
                }
            }
            _ if call(item).is_some() => {
                self.log_call(item);
                self.live.send(Event::Entry {
                    kind: Kind::Echo,
                    text: echo(item, self.denied.get(&id).copied()),
                });
                self.reply.clear();
            }
            _ => {}
        }
    }
}

/// A JSON-RPC id, an item's id, as a key.
pub(crate) fn key(v: &Value) -> String {
    v.as_str().map_or_else(|| v.to_string(), str::to_string)
}

/// What a tool item does, as its approval shows it: the command, or each file and its change.
fn doing(item: &Value) -> Option<String> {
    match item["type"].as_str()? {
        "commandExecution" => item["command"].as_str().map(str::to_string),
        "fileChange" => Some(
            item["changes"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|c| {
                    let kind = c["kind"]["type"].as_str().unwrap_or("update");
                    let path = c["path"].as_str().unwrap_or_default();
                    let diff = c["diff"].as_str().unwrap_or_default();
                    format!("{kind} {path}\n{diff}").trim_end().to_string()
                })
                .collect::<Vec<_>>()
                .join("\n\n"),
        ),
        _ => None,
    }
}

/// A tool item's call as it is logged (name and JSON input); None: not a tool item.
fn call(item: &Value) -> Option<String> {
    let ty = item["type"].as_str()?;
    let input = match ty {
        "agentMessage" | "reasoning" | "userMessage" | "hookPrompt" | "plan"
        | "contextCompaction" | "enteredReviewMode" | "exitedReviewMode" => return None,
        // A sub-agent of Codex's own (`codex_app::agents`): its start is a step of the turn,
        // by its name; its end and the waits on it are Codex's bookkeeping, nothing to log.
        "subAgentActivity" if item["kind"] == "started" => {
            json!({"agent": item["agentPath"]})
        }
        "subAgentActivity" => return None,
        "collabAgentToolCall" if item["tool"] == "wait" => return None,
        "collabAgentToolCall" => json!({
            "tool": item["tool"],
            "prompt": item["prompt"],
            "agents": item["receiverThreadIds"],
        }),
        "commandExecution" => json!({"command": item["command"], "cwd": item["cwd"]}),
        "fileChange" => json!({"changes": item["changes"]}),
        "mcpToolCall" => {
            let server = item["server"].as_str().unwrap_or_default();
            let tool = item["tool"].as_str().unwrap_or_default();
            // Ours by their own names, as the model calls them; another server's, as Claude
            // Code names them.
            let name = if server == SERVER {
                tool.to_string()
            } else {
                format!("mcp__{server}__{tool}")
            };
            let args = match &item["arguments"] {
                Value::String(s) => s.clone(),
                Value::Null => "{}".to_string(),
                other => other.to_string(),
            };
            return Some(format!("{name} {args}"));
        }
        "webSearch" => json!({"query": item["query"]}),
        _ => {
            let mut rest: Map<String, Value> = item.as_object().cloned().unwrap_or_default();
            for k in ["id", "type", "status", "durationMs"] {
                rest.remove(k);
            }
            Value::Object(rest)
        }
    };
    Some(format!("{ty} {input}"))
}

/// A completed tool item's result, as it is logged; `denied`: the user declined it, and the words
/// its result says. The journal
/// is read for good: a decline nobody asked the user about (Codex's own review) never says the
/// user declined.
fn echo(item: &Value, denied: Option<&str>) -> String {
    let status = item["status"].as_str().unwrap_or_default();
    if status == "declined" {
        return match denied {
            Some(words) => format!("error: {words}"),
            None => "error: declined".to_string(),
        };
    }
    let or_none = |t: String| {
        if t.trim().is_empty() {
            "(no output)".to_string()
        } else {
            t
        }
    };
    match item["type"].as_str().unwrap_or_default() {
        "commandExecution" => {
            let out = or_none(
                item["aggregatedOutput"]
                    .as_str()
                    .unwrap_or_default()
                    .to_string(),
            );
            match item["exitCode"].as_i64() {
                Some(code) if code != 0 => format!("error: exit code {code}\n{out}"),
                _ if status == "failed" => format!("error: {out}"),
                _ => out,
            }
        }
        "fileChange" if status == "failed" => "error: the changes were not applied".to_string(),
        "fileChange" => item["changes"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|c| {
                let kind = c["kind"]["type"].as_str().unwrap_or("update");
                format!("{kind} {}", c["path"].as_str().unwrap_or_default())
            })
            .collect::<Vec<_>>()
            .join("\n"),
        "mcpToolCall" => match item["error"]["message"].as_str() {
            Some(why) => format!("error: {why}"),
            None => or_none(show(&item["result"]["content"])),
        },
        "webSearch" => match &item["results"] {
            Value::Null => "(no output)".to_string(),
            results => results.to_string(),
        },
        "dynamicToolCall" => or_none(show(&item["contentItems"])),
        _ if status == "failed" => "error: it failed".to_string(),
        _ => "(done)".to_string(),
    }
}

#[cfg(test)]
mod tests;
