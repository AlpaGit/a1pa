//! One call's state on the server: its session's events read into the turn's events, the
//! permissions it asks answered by the mode or the user, the messages handed to it.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use alpaa_core::{Ask, Decision, Event, Say, ToolHost, Usage, Work};
use base64::Engine as _;
use reqwest::Method;
use serde_json::{Value, json};

use super::super::{Server, kind_of};
use crate::acp::ask::{self, Policy};
use crate::acp::update::Updates;
use crate::classify::{self, Class};
use crate::cli::asking::Asking;
use crate::cli::words::as_words;

/// Sends a prompt to session `session`.
pub(super) async fn send(
    server: &Server,
    dir: Option<&str>,
    session: &str,
    body: Value,
) -> Result<(), (u16, String)> {
    // Owned: the request keeps its address.
    let path = format!("/session/{session}/prompt_async");
    let r = server
        .request(Method::POST, &path, dir)
        .header("content-type", "application/json")
        .body(body.to_string());
    server.json(r).await.map(|_| ())
}

/// Answers permission `id`: once, or refused with a word for the model, which goes on after it
/// (a bare refusal ends OpenCode's turn).
pub(super) async fn reply_permission(server: &Server, dir: Option<&str>, id: &str, allow: bool) {
    let body = match allow {
        true => json!({"reply": "once"}),
        false => json!({"reply": "reject", "message": crate::cli::DECLINED}),
    };
    let r = server
        .request(Method::POST, &format!("/permission/{id}/reply"), dir)
        .header("content-type", "application/json")
        .body(body.to_string());
    if let Err((status, why)) = server.json(r).await {
        tracing::info!("opencode: a permission's answer failed ({status}: {why})");
    }
}

/// What answering a permission needs.
pub(super) struct Tag {
    pub(super) id: String,
    pub(super) call: String,
    pub(super) kind: String,
}
pub(super) struct Call<'a> {
    pub(super) ask: &'a Ask,
    pub(super) server: &'a Server,
    pub(super) dir: Option<String>,
    pub(super) session: String,
    pub(super) tools: Option<Arc<dyn ToolHost>>,
    pub(super) work: Option<Work>,
    pub(super) images: bool,
    pub(super) updates: Updates,
    pub(super) asking: Asking<Tag>,
    pub(super) allowed: HashSet<String>,
    /// What each part is (`text`, `reasoning`, `tool`…) and how much of its text streamed.
    pub(super) parts: HashMap<String, (String, usize)>,
    /// The assistant's messages of the session: only their parts are the reply.
    pub(super) replies: HashSet<String>,
    /// The steps whose usage was counted.
    pub(super) counted: HashSet<String>,
    /// The session took our prompt: an idle seen before it is the previous turn's.
    pub(super) busy: bool,
    /// The session asks again after a failed attempt, until its next step starts.
    pub(super) retrying: bool,
    /// The sessions our session started (a subagent's): their permissions are answered here.
    pub(super) children: HashSet<String>,
    /// The user's messages the session holds: the turn's prompt, then each handed one it took.
    pub(super) users: HashSet<String>,
    pub(super) handed: Vec<Say>,
    pub(super) outcome: Option<Result<String, (Class, String)>>,
}

impl Call<'_> {
    pub(super) fn end(&mut self, outcome: Result<String, (Class, String)>) {
        if self.outcome.is_none() {
            self.outcome = Some(outcome);
        }
    }

    /// A prompt as the server takes it: the text, its images as data addresses, our system
    /// prompt, the model and its variant, the conversation's agent.
    pub(super) fn prompt(&self, text: &str, imgs: &[alpaa_core::Img]) -> Value {
        // Allocated: the prompt's parts, built once per prompt.
        let mut parts = vec![json!({"type": "text", "text": as_words(text)})];
        if self.images {
            parts.extend(imgs.iter().map(|i| {
                let data = base64::engine::general_purpose::STANDARD.encode(&i.data);
                json!({"type": "file", "mime": i.mime, "filename": "image",
                    "url": format!("data:{};base64,{data}", i.mime)})
            }));
        }
        let mut body = json!({"parts": parts});
        if let Some((provider, model)) = crate::pi::split_model(&self.ask.pick.model) {
            body["model"] = json!({"providerID": provider, "modelID": model});
            if let Some(variant) = &self.ask.pick.effort {
                body["variant"] = Value::from(variant.as_str());
            }
        }
        if !self.ask.system.trim().is_empty() {
            body["system"] = Value::from(&*self.ask.system);
        }
        if let Some(profile) = self.tools.as_ref().and_then(|t| t.profile()) {
            body["agent"] = Value::from(profile);
        }
        body
    }

    /// One event of the server's, ours or not.
    /// One event of the server's: true when it is our session's or one of its children's.
    pub(super) async fn on(&mut self, e: &Value) -> bool {
        let p = &e["properties"];
        if matches!(
            e["type"].as_str(),
            Some("session.created" | "session.updated")
        ) && let (Some(id), Some(parent)) =
            (p["info"]["id"].as_str(), p["info"]["parentID"].as_str())
            && (parent == self.session || self.children.contains(parent))
        {
            // Owned: kept by id while the call runs.
            self.children.insert(id.to_string());
            return true;
        }
        let session = p["sessionID"]
            .as_str()
            .or_else(|| p["part"]["sessionID"].as_str())
            .or_else(|| p["info"]["sessionID"].as_str());
        let Some(session) = session else {
            return false;
        };
        if session != self.session {
            // A subagent's: only what it asks is ours to answer.
            if !self.children.contains(session) {
                return false;
            }
            if e["type"] == "permission.asked" {
                self.permission(p).await;
            }
            return true;
        }
        match e["type"].as_str().unwrap_or_default() {
            "message.updated" => {
                let info = &p["info"];
                if info["role"] == "user"
                    && let Some(id) = info["id"].as_str()
                    && !self.users.contains(id)
                {
                    // Owned: kept by id while the call runs.
                    self.users.insert(id.to_string());
                }
                if info["role"] == "assistant" {
                    self.busy = true;
                    if let Some(id) = info["id"].as_str() {
                        // Owned: kept by id while the call runs.
                        self.replies.insert(id.to_string());
                    }
                }
            }
            "message.part.updated" => self.part(&p["part"]),
            "message.part.delta" => {
                let (Some(part), Some(delta)) = (p["partID"].as_str(), p["delta"].as_str()) else {
                    return true;
                };
                if p["field"] != "text"
                    || !p["messageID"]
                        .as_str()
                        .is_some_and(|m| self.replies.contains(m))
                {
                    return true;
                }
                let Some((kind, seen)) = self.parts.get_mut(part) else {
                    return true;
                };
                *seen += delta.len();
                let word = match kind.as_str() {
                    "text" => "agent_message_chunk",
                    "reasoning" => "agent_thought_chunk",
                    _ => return true,
                };
                self.updates.note(&json!({"sessionUpdate": word,
                    "content": {"type": "text", "text": delta}}));
            }
            // Asks again on its own: what streamed of the failed attempt goes.
            "session.status" if p["status"]["type"] == "retry" && !self.retrying => {
                self.retrying = true;
                self.busy = true;
                let why = p["status"]["message"]
                    .as_str()
                    .unwrap_or("OpenCode retries.");
                self.updates.retry(why, 0);
            }
            "session.status" => match p["status"]["type"].as_str() {
                Some("busy" | "retry") => self.busy = true,
                Some("idle") if self.busy => self.idle(),
                _ => {}
            },
            "session.idle" if self.busy => self.idle(),
            "session.error" => {
                let err = &p["error"];
                let name = err["name"].as_str().unwrap_or_default();
                if name == "MessageAbortedError" {
                    return true;
                }
                let why = err["data"]["message"]
                    .as_str()
                    .filter(|m| !m.is_empty() && *m != "<none>")
                    .unwrap_or(name)
                    .to_string();
                let class = match (name, err["data"]["statusCode"].as_u64()) {
                    ("ProviderAuthError", _) => Class::Auth,
                    (_, Some(status)) => classify::http(status as u16, None, &why).0,
                    _ => classify::words(&why).unwrap_or(Class::Unknown),
                };
                self.end(Err((class, why)));
            }
            "permission.asked" => self.permission(p).await,
            _ => {}
        }
        true
    }

    /// A part as it stands now: a reply's text or thought (what did not stream yet), a tool
    /// call as it starts and ends, a step's usage.
    pub(super) fn part(&mut self, part: &Value) {
        let (Some(id), Some(kind)) = (part["id"].as_str(), part["type"].as_str()) else {
            return;
        };
        let mine = part["messageID"]
            .as_str()
            .is_some_and(|m| self.replies.contains(m));
        if !mine {
            return;
        }
        // Owned: kept by id while the call runs.
        let (_, seen) = self
            .parts
            .entry(id.to_string())
            .or_insert_with(|| (kind.to_string(), 0));
        match kind {
            "text" | "reasoning" if part["synthetic"] != true => {
                let text = part["text"].as_str().unwrap_or_default();
                let rest = text.get(*seen..).unwrap_or_default();
                *seen = text.len();
                if !rest.is_empty() {
                    let word = if kind == "text" {
                        "agent_message_chunk"
                    } else {
                        "agent_thought_chunk"
                    };
                    self.updates.note(&json!({"sessionUpdate": word,
                        "content": {"type": "text", "text": rest}}));
                }
            }
            "tool" => {
                let state = &part["state"];
                let tool = part["tool"].as_str().unwrap_or_default();
                let call = part["callID"].as_str().unwrap_or(id);
                // A command that exits with another code than 0 failed, though its call ran.
                let exit = state["metadata"]["exit"].as_i64();
                let status = match state["status"].as_str() {
                    Some("completed") if exit.is_some_and(|c| c != 0) => "failed",
                    Some("completed") => "completed",
                    Some("error") => "failed",
                    Some("running") => {
                        self.retrying = false;
                        "in_progress"
                    }
                    _ => return,
                };
                let mut u = json!({"sessionUpdate": "tool_call_update", "toolCallId": call,
                    "status": status, "kind": kind_of(tool), "title": state["title"].as_str().unwrap_or(tool),
                    "name": tool, "rawInput": state["input"]});
                if status != "in_progress" {
                    let text = state["output"]
                        .as_str()
                        .or_else(|| state["error"].as_str())
                        .unwrap_or_default();
                    u["content"] =
                        json!([{"type": "content", "content": {"type": "text", "text": text}}]);
                }
                self.updates.note(&u);
            }
            "step-finish" if self.counted.insert(id.to_string()) => {
                let t = &part["tokens"];
                let n = |v: &Value| v.as_u64().unwrap_or(0);
                self.updates.send(Event::Usage(Usage {
                    input: n(&t["input"]),
                    cache_read: n(&t["cache"]["read"]),
                    cache_write: n(&t["cache"]["write"]),
                    output: n(&t["output"]) + n(&t["reasoning"]),
                    web_searches: 0,
                    cache_write_long: 0,
                }));
            }
            _ => {}
        }
    }

    pub(super) fn idle(&mut self) {
        // A handed prompt the session does not hold yet: it goes busy again with it.
        if self.users.len() < 1 + self.handed.len() {
            return;
        }
        self.handed.clear();
        self.updates.end_reply();
        let last = std::mem::take(&mut self.updates.last);
        self.end(Ok(last));
    }

    /// A permission the server asks: the mode answers, else the user.
    pub(super) async fn permission(&mut self, p: &Value) {
        let Some(id) = p["id"].as_str() else {
            return;
        };
        let what = p["permission"].as_str().unwrap_or_default();
        let kind = kind_of(what);
        // Owned: the step and the answer outlive the event.
        let call_id = p["tool"]["callID"].as_str().unwrap_or(id).to_string();
        // Allocated: the step the card and the journal read.
        let call = json!({"toolCallId": call_id, "kind": kind, "title": what, "name": what,
            "rawInput": {"command": p["patterns"].as_array().map(|ps| ps.iter()
                .filter_map(Value::as_str).collect::<Vec<_>>().join("\n")).unwrap_or_default()}});
        self.updates.started(&call);
        let policy = match &self.tools {
            Some(_) => ask::policy(self.work.as_ref(), kind, &self.allowed),
            None => Policy::Reject,
        };
        match policy {
            Policy::Allow => reply_permission(self.server, self.dir.as_deref(), id, true).await,
            Policy::Reject => {
                self.updates.refused.insert(call_id);
                reply_permission(self.server, self.dir.as_deref(), id, false).await;
            }
            Policy::Ask => {
                let Some(tools) = &self.tools else {
                    return;
                };
                let answer = tools.approve(ask::approval(&call));
                let tag = Tag {
                    id: id.to_string(),
                    call: call_id,
                    kind: kind.to_string(),
                };
                self.asking.push(id.to_string(), tag, answer);
            }
        }
    }

    pub(super) async fn answer(&mut self, tag: Tag, decision: Decision) {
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
        reply_permission(
            self.server,
            self.dir.as_deref(),
            &tag.id,
            ask::allows(decision),
        )
        .await;
    }
}
