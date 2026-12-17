//! One call's state: what Pi said read into the turn's events, its confirmations answered by
//! the mode or the user, the messages handed to it, how it ended.

use std::collections::HashSet;
use std::sync::Arc;

use alpaa_core::{Ask, Decision, Event, Say, ToolHost, Usage};
use base64::Engine as _;
use serde_json::{Value, json};
use tokio::sync::mpsc::UnboundedSender;

use super::super::kind_of;
use crate::acp::ask::{self, Policy};
use crate::acp::update::Updates;
use crate::classify::{self, Class};
use crate::cli::asking::Asking;
use crate::cli::words::as_words;

/// What answering a confirmation needs.
pub(super) struct Tag {
    pub(super) id: String,
    pub(super) call: String,
    pub(super) kind: String,
}

/// How a model's failure ends the call: by the provider's status when Pi's words lead with it
/// (`401: {...}`), else by the words.
pub(super) fn class_of(why: &str) -> Class {
    let status = why
        .get(..3)
        .and_then(|s| s.parse::<u16>().ok())
        .filter(|s| (400..600).contains(s) && !why[3..].starts_with(|c: char| c.is_ascii_digit()));
    match status {
        Some(status) => classify::http(status, None, why[3..].trim_start_matches(':')).0,
        None => classify::words(why).unwrap_or(Class::Unknown),
    }
}

/// An image of the turn as Pi takes it.
pub(super) fn image(mime: &str, data: &[u8]) -> Value {
    json!({
        "type": "image",
        "mimeType": mime,
        "data": base64::engine::general_purpose::STANDARD.encode(data),
    })
}

/// The turn's prompt: its blocks as one text (the history, then the new messages), the user's
/// words never read as one of Pi's commands, its images when Pi takes them.
pub(super) fn prompt(text: &str, imgs: Vec<Value>) -> Value {
    json!({
        "type": "prompt",
        "message": as_words(text),
        "images": imgs,
        "streamingBehavior": "steer",
    })
}

/// A line of Pi's, read only for a piece of the reply (the rest skipped without being kept).
#[derive(serde::Deserialize)]
pub(super) struct Update<'a> {
    #[serde(rename = "type")]
    pub(super) kind: &'a str,
    #[serde(rename = "assistantMessageEvent", borrow)]
    pub(super) event: Option<Piece<'a>>,
}

#[derive(serde::Deserialize)]
pub(super) struct Piece<'a> {
    #[serde(rename = "type")]
    pub(super) kind: &'a str,
    #[serde(borrow)]
    pub(super) delta: Option<std::borrow::Cow<'a, str>>,
}

pub(super) struct Call<'a> {
    pub(super) ask: &'a Ask,
    pub(super) tools: Option<Arc<dyn ToolHost>>,
    pub(super) work: Option<alpaa_core::Work>,
    pub(super) images: bool,
    pub(super) input: Option<UnboundedSender<String>>,
    /// What to send before the prompt, in order, each once the one before answered.
    pub(super) steps: Vec<Value>,
    pub(super) updates: Updates,
    pub(super) asking: Asking<Tag>,
    pub(super) allowed: HashSet<String>,
    /// The confirmations the user has yet to answer: a stop answers them.
    pub(super) pending: Vec<String>,
    /// The last error Pi told of a model's answer: the turn's, unless a later answer went well.
    pub(super) error: Option<String>,
    /// Sent to Pi, not yet taken in a prompt it answered; a slot emptied once Pi refused it.
    pub(super) handed: Vec<Option<Say>>,
    /// Unadmitted tickets wait until the session's prompt is ready.
    pub(super) queued: Vec<alpaa_core::Input>,
    /// The prompts Pi has answered: the turn's, then each message handed, in order.
    pub(super) acks: usize,
    /// The turn's prompt went: a message handed is sent at once.
    pub(super) prompted: bool,
    /// The user's messages Pi put in its context: the turn's prompt, then the handed ones.
    pub(super) users: usize,
    /// How many messages were handed when Pi's state was last asked.
    pub(super) handed_at_state: usize,
    /// Handed messages Pi refused (one sent while it compacts): given back, never lost.
    pub(super) refused: Vec<Say>,
    pub(super) settles: u32,
    pub(super) outcome: Option<Result<String, (Class, String)>>,
}

impl Call<'_> {
    pub(super) fn line(&self, v: &Value) {
        if let Some(input) = &self.input {
            let _ = input.send(format!("{v}\n"));
        }
    }

    /// A piece of the reply or of its thinking.
    pub(super) fn delta(&mut self, kind: &str, text: &str) {
        let word = match kind {
            "text_delta" => "agent_message_chunk",
            "thinking_delta" => "agent_thought_chunk",
            _ => return,
        };
        self.updates.note(&json!({"sessionUpdate": word,
            "content": {"type": "text", "text": text}}));
    }

    /// Asks Pi's state, noting how many messages were handed by then: one handed later is not
    /// in the answer.
    pub(super) fn ask_state(&mut self) {
        self.settles += 1;
        self.handed_at_state = self.handed.len();
        // Owned: the id goes into the line, and the answer is matched by its prefix.
        let id = format!("settled-{}", self.settles);
        self.line(&json!({"id": id, "type": "get_state"}));
    }

    pub(super) fn end(&mut self, outcome: Result<String, (Class, String)>) {
        if self.outcome.is_none() {
            self.outcome = Some(outcome);
        }
    }

    /// The next step before the prompt, else the prompt.
    pub(super) fn next_step(&mut self) {
        if self.steps.is_empty() {
            // Allocated once per call: Pi takes the turn as one text.
            let text: String = self.ask.blocks.iter().map(|b| b.text.as_str()).collect();
            let imgs = match self.images {
                true => self
                    .ask
                    .imgs
                    .iter()
                    .map(|i| image(&i.mime, &i.data))
                    .collect(),
                false => Vec::new(),
            };
            self.line(&prompt(&text, imgs));
            self.prompted = true;
            // Handed before the prompt went: sent after it, in order, so Pi's answers keep
            // the order of `handed`.
            for i in 0..self.handed.len() {
                self.send_handed(i);
            }
            return;
        }
        let step = self.steps.remove(0);
        self.line(&step);
    }

    pub(super) fn on(&mut self, msg: &Value) {
        match msg["type"].as_str().unwrap_or_default() {
            "response" => self.response(msg),
            // A user's message in Pi's context: the turn's prompt, then each handed one it took,
            // which a stop no longer gives back (a model has it).
            "message_end" if msg["message"]["role"] == "user" => {
                self.users += 1;
                if self.users > 1
                    && let Some(slot) = self.handed.iter_mut().find(|s| s.is_some())
                {
                    *slot = None;
                }
            }
            "message_end" if msg["message"]["role"] == "assistant" => {
                let m = &msg["message"];
                let u = &m["usage"];
                if let Some(input) = u["input"].as_u64() {
                    self.updates.send(Event::Usage(Usage {
                        input,
                        cache_read: u["cacheRead"].as_u64().unwrap_or(0),
                        cache_write: u["cacheWrite"].as_u64().unwrap_or(0),
                        output: u["output"].as_u64().unwrap_or(0),
                        web_searches: 0,
                        cache_write_long: 0,
                    }));
                }
                self.error = match m["stopReason"].as_str() {
                    // Owned: kept until the turn settles.
                    Some("error") => Some(
                        m["errorMessage"]
                            .as_str()
                            .unwrap_or("Pi reported an error.")
                            .to_string(),
                    ),
                    _ => None,
                };
            }
            "tool_execution_start" => {
                let tool = msg["toolName"].as_str().unwrap_or_default();
                self.updates.note(&json!({"sessionUpdate": "tool_call",
                    "toolCallId": msg["toolCallId"], "status": "in_progress",
                    "kind": kind_of(tool), "title": tool, "name": tool, "rawInput": msg["args"]}));
            }
            "tool_execution_end" => {
                let text = crate::cli::show(&msg["result"]["content"]);
                let status = if msg["isError"] == true {
                    "failed"
                } else {
                    "completed"
                };
                self.updates
                    .note(&json!({"sessionUpdate": "tool_call_update",
                    "toolCallId": msg["toolCallId"], "status": status,
                    "content": [{"type": "content", "content": {"type": "text", "text": text}}]}));
            }
            "extension_ui_request" => self.requested(msg),
            // Pi asks again on its own: what streamed of the failed attempt goes.
            "auto_retry_start" => {
                let why = msg["errorMessage"].as_str().unwrap_or("Pi retries.");
                self.updates
                    .retry(why, msg["delayMs"].as_u64().unwrap_or(0));
            }
            "auto_retry_end" if msg["success"] == false => {
                let why = msg["finalError"].as_str().unwrap_or("Pi gave up retrying.");
                self.error = Some(why.to_string());
            }
            // Settled may still leave work queued (a message handed, Pi managing its context): its state
            // says. Completion of that work may leave Pi idle without settling again.
            "agent_settled" | "compaction_end" if self.prompted => self.ask_state(),
            _ => {}
        }
    }

    pub(super) fn response(&mut self, msg: &Value) {
        let failed = msg["success"] != true;
        let why = || {
            msg["error"]
                .as_str()
                .unwrap_or("Pi refused the command.")
                .to_string()
        };
        match (msg["id"].as_str(), msg["command"].as_str()) {
            // The conversation's session file is gone: a new session, handed what it should know.
            (Some("again"), _) if failed || msg["data"]["cancelled"] == true => {
                if let Some(tools) = &self.tools {
                    tools.session(None);
                }
                self.end(Err((Class::Down, why())));
            }
            (Some("state"), _) => {
                if let (Some(tools), Some(file)) =
                    (&self.tools, msg["data"]["sessionFile"].as_str())
                    && tools.native().is_some()
                {
                    // Owned: the engine keeps the session file with the conversation.
                    tools.session(Some(file.to_string()));
                }
                self.next_step();
            }
            // A model or a level Pi no longer has: its own answers.
            (Some("again" | "model" | "level"), _) => {
                if failed {
                    tracing::info!("pi: {} not set ({})", msg["command"], why());
                }
                self.next_step();
            }
            (Some(id), _) if id.starts_with("settled-") => {
                let s = &msg["data"];
                let idle = s["isStreaming"] != true
                    && s["isCompacting"] != true
                    && s["pendingMessageCount"].as_u64().unwrap_or(0) == 0;
                // A message handed after the state was asked: Pi runs it, and settles again.
                let later = self.handed[self.handed_at_state.min(self.handed.len())..]
                    .iter()
                    .any(Option::is_some);
                if !idle || later {
                    return;
                }
                self.handed.clear();
                self.updates.end_reply();
                match self.error.take() {
                    Some(why) => {
                        let class = class_of(&why);
                        self.end(Err((class, why)));
                    }
                    None => {
                        let last = std::mem::take(&mut self.updates.last);
                        self.end(Ok(last));
                    }
                }
            }
            (None, Some("prompt")) => {
                self.acks += 1;
                if !failed {
                    return;
                }
                // A handed message refused: the turn goes on, the message comes back.
                if let Some(say) = self
                    .acks
                    .checked_sub(2)
                    .and_then(|i| self.handed.get_mut(i))
                {
                    tracing::info!("pi: a message handed was refused ({})", why());
                    if let Some(say) = say.take() {
                        self.refused.push(say);
                    }
                    return;
                }
                let why = why();
                let class = class_of(&why);
                self.end(Err((class, why)));
            }
            _ => {}
        }
    }

    /// A confirmation of a1pa's extension: a tool that is not a read, outside full access. The
    /// mode answers, else the user.
    pub(super) fn requested(&mut self, msg: &Value) {
        // Owned: the answer outlives the request.
        let id = msg["id"].as_str().unwrap_or_default().to_string();
        if msg["method"] == "confirm" && msg["title"] != "a1pa" {
            self.their_confirm(id, msg);
            return;
        }
        if msg["method"] != "confirm" {
            // A dialog of another extension's that only a person at Pi could fill: cancelled.
            if matches!(msg["method"].as_str(), Some("select" | "input" | "editor")) {
                self.line(&json!({"type": "extension_ui_response", "id": id, "cancelled": true}));
            }
            return;
        }
        let asked: Value =
            serde_json::from_str(msg["message"].as_str().unwrap_or("{}")).unwrap_or(Value::Null);
        let tool = asked["tool"].as_str().unwrap_or_default();
        let kind = kind_of(tool);
        let call = json!({"toolCallId": asked["id"], "kind": kind, "title": tool,
            "name": tool, "rawInput": asked["input"]});
        self.updates.started(&call);
        // Owned: the step and the answer outlive the request.
        let call_id = asked["id"].as_str().unwrap_or_default().to_string();
        let policy = match &self.tools {
            Some(_) => ask::policy(self.work.as_ref(), kind, &self.allowed),
            None => Policy::Reject,
        };
        match policy {
            Policy::Allow => self.confirm(&id, true),
            Policy::Reject => {
                self.updates.refused.insert(call_id);
                self.confirm(&id, false);
            }
            Policy::Ask => {
                let Some(tools) = &self.tools else {
                    return;
                };
                let answer = tools.approve(ask::approval(&call));
                self.pending.push(id.clone());
                let tag = Tag {
                    id: id.clone(),
                    call: call_id,
                    kind: kind.to_string(),
                };
                self.asking.push(id, tag, answer);
            }
        }
    }

    /// A confirmation of one of the user's own extensions (a gate before a command): allowed at
    /// once in full access, asked of the user elsewhere by its own words, refused in a chat.
    pub(super) fn their_confirm(&mut self, id: String, msg: &Value) {
        let title = msg["title"].as_str().unwrap_or_default();
        let message = msg["message"].as_str().unwrap_or_default();
        // Owned: the card shows the extension's words, its title then its message.
        let said = format!("{title}: {message}");
        let call = json!({"toolCallId": id, "kind": "other", "title": said, "name": "confirm",
            "rawInput": {"command": said}});
        let policy = match &self.tools {
            Some(_) => ask::policy(self.work.as_ref(), "other", &self.allowed),
            None => Policy::Reject,
        };
        match policy {
            Policy::Allow => self.confirm(&id, true),
            Policy::Reject => self.confirm(&id, false),
            Policy::Ask => {
                let Some(tools) = &self.tools else {
                    return;
                };
                let answer = tools.approve(ask::approval(&call));
                // Cloned: the id names the pending answer and its tag.
                self.pending.push(id.clone());
                let tag = Tag {
                    id: id.clone(),
                    call: id.clone(),
                    kind: "other".to_string(),
                };
                self.asking.push(id, tag, answer);
            }
        }
    }

    pub(super) fn confirm(&self, id: &str, allowed: bool) {
        self.line(&json!({"type": "extension_ui_response", "id": id, "confirmed": allowed}));
    }

    pub(super) fn answer(&mut self, tag: Tag, decision: Decision) {
        self.pending.retain(|p| *p != tag.id);
        match decision {
            Decision::AllowTurn => {
                self.allowed.insert(tag.kind);
            }
            Decision::Deny | Decision::Answered => {
                // Said in its result, by how the user declined it.
                let words = crate::cli::refusal(decision);
                self.updates.denied.insert(tag.call, words);
            }
            Decision::Allow => {}
        }
        self.confirm(&tag.id, ask::allows(decision));
    }

    /// A message handed to the call: it steers the turn under way, once the turn's prompt went.
    pub(super) fn hand(&mut self, say: Say) {
        self.handed.push(Some(say));
        if self.prompted {
            self.send_handed(self.handed.len() - 1);
        }
    }

    pub(super) fn send_handed(&self, i: usize) {
        let Some(Some(say)) = self.handed.get(i) else {
            return;
        };
        let imgs = match self.images {
            true => say.imgs.iter().map(|i| image(&i.mime, &i.data)).collect(),
            false => Vec::new(),
        };
        self.line(&prompt(&say.text, imgs));
    }

    /// Stops the turn: what waits on the user is refused, then the turn is aborted.
    pub(super) fn cancel(&mut self) {
        for id in std::mem::take(&mut self.pending) {
            self.confirm(&id, false);
        }
        // Its queue emptied first: an older Pi starts what waits there as soon as it aborts.
        self.line(&json!({"type": "clear_queue"}));
        self.line(&json!({"type": "abort"}));
    }
}
