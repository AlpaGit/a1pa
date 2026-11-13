//! One call's conversation with an agent, as JSON-RPC lines: `initialize`, the session
//! (`session/new`; with Smart-Compact off, the conversation's own, by `session/resume`, else
//! `session/load`, whose replayed history is already in the journal), the profile the
//! conversation chose when the session runs another (`session/set_config_option`, or the older
//! `session/set_mode`; first, since a profile may bring its own model), its model when the pick is
//! not the session's (`session/set_config_option`, or the older `session/set_model`), then
//! `session/prompt`. The system prompt goes in the session's opening when the agent takes one
//! (`caps`), else at the head of the prompt. Updates
//! stream in meanwhile; permission requests go to the mode or the user while the call reads on;
//! any other request of the agent's is refused at once (the client offers no file system nor
//! terminal: the agent works with its own tools). Messages handed during a prompt go on in a next
//! prompt of the same session once it ends.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;

use alpaa_core::{Ask, Decision, Event, Native, Say, ToolHost, Work};
use serde_json::{Value, json};
use tokio::sync::mpsc::UnboundedSender;

use super::ask::{self, Policy};
use super::caps::{AgentCaps, Efforts, Models, Profiles, system_prompt};
use super::prompt;
use super::update::{Updates, usage_of};
use crate::agent::wire::Live;
use crate::classify::{self, Class};
use crate::cli::asking::Asking;

/// The protocol version we speak.
const VERSION: u64 = 1;

/// The JSON-RPC code of an agent that needs its user to sign in first.
const AUTH_REQUIRED: i64 = -32000;

/// The JSON-RPC code of a resource that is not there (a session gone).
const NOT_FOUND: i64 = -32002;

/// Whether an agent's words say the session asked for is not there.
fn gone_words(why: &str) -> bool {
    let w = why.to_ascii_lowercase();
    w.contains("session")
        && (w.contains("not found") || w.contains("no such") || w.contains("unknown"))
}

/// The model id that sets none: the agent's own default.
pub const DEFAULT: &str = "default";

/// What one of our requests was.
enum Sent {
    Init,
    New,
    /// The conversation's own session, gone on (`resume`) or loaded with its history.
    Again,
    Profile,
    Model,
    Effort,
    /// A prompt, with the messages handed to the call it carries (none for the first).
    Prompt(Vec<Say>),
}

/// What answering a permission request needs.
pub(super) struct Tag {
    id: Value,
    options: Value,
    call: String,
    kind: String,
}

/// How the call ended.
pub(super) enum Outcome {
    /// The turn's last reply.
    Done(String),
    /// Stopped by the agent (`cancelled`).
    Lost,
    Failed(Class, String),
}

pub(super) struct Call<'a> {
    ask: &'a Ask,
    tools: Option<Arc<dyn ToolHost>>,
    work: Option<Work>,
    native: Option<Native>,
    cwd: PathBuf,
    mcp: Option<String>,
    /// The agent's input; None once hung up (a stop flushes what it says, then closes it).
    input: Option<UnboundedSender<String>>,
    next: u64,
    sent: HashMap<u64, Sent>,
    pub updates: Updates,
    pub asking: Asking<Tag>,
    session: Option<String>,
    caps: Option<AgentCaps>,
    /// Whether the prompt opens with the system prompt (the session took none).
    head: bool,
    /// Updates of a session being loaded: its history, already in the journal.
    loading: bool,
    /// Messages handed while a prompt runs, for the next one.
    queued: Vec<Say>,
    /// A request was declined by the user's message: the prompt under way was cancelled, and
    /// its `cancelled` end goes on with that message rather than ending the call.
    answering: bool,
    /// The session's options as last told (its opening, or the answer to setting one): what the
    /// model and the effort are chosen from.
    options: Value,
    /// The older `session/set_mode` switched the profile, and told nothing of the model it
    /// brought: the pick's model is set whatever the options said.
    stale: bool,
    /// The kinds the user allowed for this call.
    allowed: HashSet<String>,
    /// The permission requests the user has yet to answer, by key: a stop answers them.
    pending: HashMap<String, Value>,
    /// Each tool call's kind, as its update said: a permission request may leave it out.
    kinds: HashMap<String, String>,
    pub outcome: Option<Outcome>,
}

impl<'a> Call<'a> {
    pub(super) fn new(
        ask: &'a Ask,
        cwd: PathBuf,
        input: UnboundedSender<String>,
        events: &UnboundedSender<Event>,
    ) -> Call<'a> {
        // Shared: the call answers permissions and tells its session through the turn's host.
        let tools = ask.tools.as_ref().map(Arc::clone);
        let work = tools.as_ref().and_then(|t| t.work());
        let native = tools.as_ref().and_then(|t| t.native());
        let mcp = tools.as_ref().and_then(|t| t.mcp_url());
        Call {
            ask,
            tools,
            work,
            native,
            cwd,
            mcp,
            input: Some(input),
            next: 0,
            sent: HashMap::new(),
            // Cloned: the stream sends on its own handle of the call's events.
            updates: Updates::new(Live::new(events.clone())),
            asking: Asking::new(),
            session: None,
            caps: None,
            head: false,
            loading: false,
            queued: Vec::new(),
            answering: false,
            options: Value::Null,
            stale: false,
            allowed: HashSet::new(),
            pending: HashMap::new(),
            kinds: HashMap::new(),
            outcome: None,
        }
    }

    fn line(&self, v: &Value) {
        if let Some(input) = &self.input {
            let _ = input.send(format!("{v}\n"));
        }
    }

    /// Closes the agent's input once what was said is written (its writer then ends).
    pub(super) fn hang_up(&mut self) {
        self.input = None;
    }

    fn request(&mut self, method: &str, params: Value, what: Sent) {
        self.next += 1;
        self.sent.insert(self.next, what);
        self.line(&json!({"jsonrpc": "2.0", "id": self.next, "method": method, "params": params}));
    }

    fn respond(&self, id: &Value, result: Value) {
        self.line(&json!({"jsonrpc": "2.0", "id": id, "result": result}));
    }

    pub(super) fn start(&mut self) {
        let init = json!({
            "protocolVersion": VERSION,
            "clientCapabilities": {
                "fs": {"readTextFile": false, "writeTextFile": false},
                "terminal": false,
            },
            "clientInfo": {"name": "a1pa", "title": "a1pa", "version": env!("CARGO_PKG_VERSION")},
        });
        self.request("initialize", init, Sent::Init);
    }

    /// Asks the agent to stop the prompt under way (it answers it `cancelled`), each permission
    /// still waiting answered `cancelled` first, as the protocol asks.
    pub(super) fn cancel(&mut self) {
        for id in std::mem::take(&mut self.pending).into_values() {
            self.respond(&id, json!({"outcome": {"outcome": "cancelled"}}));
        }
        if let Some(session) = &self.session {
            self.line(&json!({"jsonrpc": "2.0", "method": "session/cancel", "params": {"sessionId": session}}));
        }
    }

    /// A message handed to the call: it goes in the next prompt of the session.
    pub(super) fn hand(&mut self, say: Say) {
        self.queued.push(say);
    }

    /// The messages handed to the call that no prompt took.
    pub(super) fn left(&mut self) -> Vec<Say> {
        let mut ids: Vec<u64> = self.sent.keys().copied().collect();
        ids.sort_unstable();
        let mut left: Vec<Say> = ids
            .into_iter()
            .filter_map(|id| match self.sent.remove(&id) {
                Some(Sent::Prompt(says)) => Some(says),
                _ => None,
            })
            .flatten()
            .collect();
        left.append(&mut self.queued);
        left
    }

    fn end(&mut self, outcome: Outcome) {
        if self.outcome.is_none() {
            self.outcome = Some(outcome);
        }
    }

    /// Reads one message of the agent's.
    pub(super) fn on(&mut self, msg: &Value) {
        match (msg.get("method").and_then(Value::as_str), msg.get("id")) {
            (Some(method), Some(id)) => self.requested(method, id, &msg["params"]),
            (Some("session/update"), None) => {
                let u = &msg["params"]["update"];
                if self.loading {
                    return;
                }
                if let (Some(id), Some(kind)) = (u["toolCallId"].as_str(), u["kind"].as_str()) {
                    // Owned: kept by call until its permission is asked.
                    self.kinds.insert(id.to_string(), kind.to_string());
                }
                self.updates.note(u);
            }
            (Some(_), None) => {}
            (None, Some(id)) => {
                let Some(sent) = id.as_u64().and_then(|n| self.sent.remove(&n)) else {
                    return;
                };
                match msg.get("error") {
                    Some(e) => self.failed(sent, e),
                    None => self.answered(sent, &msg["result"]),
                }
            }
            (None, None) => {}
        }
    }

    fn requested(&mut self, method: &str, id: &Value, params: &Value) {
        if method != "session/request_permission" {
            self.line(&json!({"jsonrpc": "2.0", "id": id, "error": {"code": -32601, "message": "Method not found"}}));
            return;
        }
        let mut call = params["toolCall"].clone();
        let tool = call["toolCallId"].as_str().unwrap_or_default().to_string();
        // The kind as the request says, else as the call's update said.
        let kind = call["kind"]
            .as_str()
            .map(str::to_string)
            .or_else(|| self.kinds.get(&tool).cloned())
            .unwrap_or_else(|| "other".to_string());
        call["kind"] = Value::from(kind.as_str());
        self.updates.started(&call);
        let options = &params["options"];
        let policy = match &self.tools {
            Some(_) => ask::policy(self.work.as_ref(), &kind, &self.allowed),
            // A compaction has no one to ask.
            None => Policy::Reject,
        };
        match policy {
            Policy::Allow => self.respond(id, ask::outcome(options, true)),
            Policy::Reject => {
                self.updates.refused.insert(tool);
                self.respond(id, ask::outcome(options, false));
            }
            Policy::Ask => {
                let approval = ask::approval(&call);
                let Some(tools) = &self.tools else {
                    return;
                };
                let answer = tools.approve(approval);
                let key = format!("{id}");
                let tag = Tag {
                    // Owned: the answer outlives the request it was read from.
                    id: id.clone(),
                    options: options.clone(),
                    call: tool,
                    kind,
                };
                // Owned: kept until the user answers, for a stop to answer it.
                self.pending.insert(key.clone(), id.clone());
                self.asking.push(key, tag, answer);
            }
        }
    }

    /// The user answered a permission request.
    pub(super) fn answer(&mut self, tag: Tag, decision: Decision) {
        self.pending.remove(&format!("{}", tag.id));
        let allow = ask::allows(decision);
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
        self.respond(&tag.id, ask::outcome(&tag.options, allow));
        // Declined by the user's message: the prompt stops at once, and the message goes on in
        // the same session, as the user's next words (docs/CONNECTORS.md §6.3). A refusal told
        // in the result alone is passed over by an agent that goes on with its plan.
        if decision == Decision::Answered && !self.answering {
            self.answering = true;
            if let Some(session) = &self.session {
                self.line(&json!({"jsonrpc": "2.0", "method": "session/cancel", "params": {"sessionId": session}}));
            }
        }
    }

    fn servers(&self, http: bool) -> Value {
        match (&self.mcp, http) {
            (Some(url), true) => {
                json!([{"type": "http", "name": crate::cli::SERVER, "url": url, "headers": []}])
            }
            (Some(_), false) => {
                tracing::warn!(
                    "acp: the agent takes no MCP server over HTTP; the call runs without the memory's tools"
                );
                json!([])
            }
            (None, _) => json!([]),
        }
    }

    fn answered(&mut self, sent: Sent, result: &Value) {
        match sent {
            Sent::Init => {
                let caps = AgentCaps::of(result);
                self.caps = Some(caps);
                let mut params = json!({
                    "cwd": self.cwd.to_string_lossy(),
                    "mcpServers": self.servers(caps.http),
                });
                if caps.dirs
                    && let Some(work) = &self.work
                {
                    // Allocated: the paths as the protocol takes them. The folder a1pa keeps
                    // the files of the user's messages in comes last, once it exists (an agent
                    // may refuse a directory that does not): a message names them by their path
                    // there, and an agent may read only inside its directories.
                    let extra: Vec<String> = work
                        .extra()
                        .iter()
                        .map(|d| d.as_path())
                        .chain(work.kept().filter(|d| d.is_dir()))
                        .map(|d| d.to_string_lossy().into_owned())
                        .collect();
                    if !extra.is_empty() {
                        params["additionalDirectories"] = json!(extra);
                    }
                }
                // Smart-Compact on: our system prompt, in place of the agent's own when it can;
                // off: the user's instructions after its own (docs/MEMORY.md §9 bis).
                // TEMP: the prefix cache measured with a real agent (docs/MEMORY.md §12), then the order
                // (the agent's prompt before ours when it takes no override) validated by the user
                // (waits on: an agent installed on the machine, the user's validation).
                match system_prompt(&caps, &self.ask.system, self.native.is_none()) {
                    Some(system) => params["systemPrompt"] = system,
                    None => self.head = true,
                }
                match self.native.as_ref().and_then(|n| n.resume.clone()) {
                    Some(id) if caps.resume || caps.load => {
                        self.session = Some(id.clone());
                        params["sessionId"] = Value::from(id);
                        let method = if caps.resume {
                            "session/resume"
                        } else {
                            self.loading = true;
                            "session/load"
                        };
                        self.request(method, params, Sent::Again);
                    }
                    // Smart-Compact off, and this agent keeps no session to go on: the engine
                    // starts a new one, handed what it should know.
                    Some(_) => self.gone("This agent cannot go on with a session."),
                    None => self.request("session/new", params, Sent::New),
                }
            }
            Sent::New | Sent::Again => {
                self.loading = false;
                if let Some(id) = result["sessionId"].as_str() {
                    self.session = Some(id.to_string());
                }
                let Some(session) = self.session.clone() else {
                    self.end(Outcome::Failed(
                        Class::Down,
                        "The agent opened no session.".into(),
                    ));
                    return;
                };
                // Kept only when the agent can go on with it: else each call would start the agent
                // once for nothing before a new session.
                let keeps = self.caps.is_some_and(|c| c.resume || c.load);
                if self.native.is_some()
                    && keeps
                    && let Some(tools) = &self.tools
                {
                    tools.session(Some(session.clone()));
                }
                // Owned: the options outlive this answer, for the requests that follow.
                self.options = result.clone();
                let profile = self.tools.as_ref().and_then(|t| t.profile());
                let set = profile.and_then(|p| Profiles::of(result).set(&session, &p));
                match set {
                    Some((method, params)) => self.request(method, params, Sent::Profile),
                    None => self.model(),
                }
            }
            // Its answer gives the session's options again (an option set, not the older
            // `session/set_mode`): the profile's own model among them.
            Sent::Profile => {
                if result["configOptions"].is_array() {
                    // Owned: as above.
                    self.options = result.clone();
                } else {
                    self.stale = true;
                }
                self.model();
            }
            // Its answer gives the session's options again: the model's own efforts among them.
            // An answer without them (the older `session/set_model`) offers no effort.
            Sent::Model => {
                // Owned: as above.
                self.options = result.clone();
                self.effort();
            }
            Sent::Effort => self.prompt_first(),
            Sent::Prompt(_) => {
                self.updates.end_reply();
                if let Some(usage) = usage_of(&result["usage"]) {
                    self.updates.send(Event::Usage(usage));
                }
                match result["stopReason"].as_str().unwrap_or("end_turn") {
                    // Cancelled for the user's message: it goes on now, or, none here (it waits
                    // for the next call), the call ends as the user asked.
                    "cancelled" if std::mem::take(&mut self.answering) => {
                        if self.queued.is_empty() {
                            let last = std::mem::take(&mut self.updates.last);
                            self.end(Outcome::Done(last));
                        } else {
                            self.prompt_more();
                        }
                    }
                    "cancelled" => self.end(Outcome::Lost),
                    "refusal" => {
                        let why = "The agent refused to go on.".to_string();
                        self.end(Outcome::Failed(Class::Reject, why));
                    }
                    // Done, or stopped by its own limits: what it wrote stands.
                    _ if self.queued.is_empty() => {
                        let last = std::mem::take(&mut self.updates.last);
                        self.end(Outcome::Done(last));
                    }
                    _ => self.prompt_more(),
                }
            }
        }
    }

    fn failed(&mut self, sent: Sent, error: &Value) {
        let why = error["message"]
            .as_str()
            .filter(|m| !m.trim().is_empty())
            .unwrap_or("The agent reported an error.")
            .to_string();
        let data = error.get("data").map(Value::to_string).unwrap_or_default();
        match sent {
            // Smart-Compact off, the session to go on is gone: a new one, at once. Any other
            // failure (a sign-in, a limit, the network) keeps it, for the next call.
            Sent::Again if error["code"].as_i64() == Some(NOT_FOUND) || gone_words(&why) => {
                self.gone(&why)
            }
            Sent::Again => {
                let class = class_of(error, &format!("{why}\n{data}"));
                self.end(Outcome::Failed(class, why));
            }
            // A profile the agent no longer has: the session's own goes on.
            Sent::Profile => {
                tracing::info!("acp: the profile was not set ({why}); the session's own runs");
                self.model();
            }
            // A model the agent no longer has: its own default answers.
            Sent::Model => {
                tracing::info!("acp: the model was not set ({why}); the agent's own answers");
                self.prompt_first();
            }
            // An effort it no longer takes: the model's own answers.
            Sent::Effort => {
                tracing::info!("acp: the effort was not set ({why}); the model's own answers");
                self.prompt_first();
            }
            Sent::Prompt(says) => {
                self.queued.splice(0..0, says);
                let class = class_of(error, &format!("{why}\n{data}"));
                self.end(Outcome::Failed(class, why));
            }
            Sent::Init | Sent::New => {
                let class = class_of(error, &format!("{why}\n{data}"));
                self.end(Outcome::Failed(class, why));
            }
        }
    }

    /// Sets the pick's model when the session's options run another, then its effort.
    fn model(&mut self) {
        let model = self.ask.pick.model.as_str();
        let set = match &self.session {
            Some(session) if model != DEFAULT => {
                let mut models = Models::of(&self.options);
                if self.stale {
                    models.current = None;
                }
                models.set(session, model)
            }
            _ => None,
        };
        match set {
            Some((method, params)) => self.request(method, params, Sent::Model),
            None => self.effort(),
        }
    }

    /// Sets the pick's effort when the session's options offer it, then prompts.
    fn effort(&mut self) {
        let set = match (&self.ask.pick.effort, &self.session) {
            (Some(effort), Some(session)) => {
                Efforts::of(&self.options).and_then(|e| e.set(session, effort))
            }
            _ => None,
        };
        match set {
            Some((method, params)) => self.request(method, params, Sent::Effort),
            None => self.prompt_first(),
        }
    }

    fn gone(&mut self, why: &str) {
        if let Some(tools) = &self.tools {
            tools.session(None);
        }
        self.end(Outcome::Failed(Class::Down, why.to_string()));
    }

    fn images(&self) -> bool {
        self.caps.is_some_and(|c| c.images)
    }

    fn prompt_first(&mut self) {
        // The session took no system prompt: it opens every call with Smart-Compact on; off, a
        // new session only (one gone on with has it already).
        let fresh = self.native.as_ref().is_none_or(|n| n.resume.is_none());
        let blocks = prompt::first(self.ask, self.head && fresh, self.images());
        self.send_prompt(blocks, Vec::new());
    }

    fn prompt_more(&mut self) {
        let says = std::mem::take(&mut self.queued);
        let blocks = prompt::more(&says, self.images());
        self.send_prompt(blocks, says);
    }

    fn send_prompt(&mut self, blocks: Vec<Value>, says: Vec<Say>) {
        let Some(session) = self.session.clone() else {
            return;
        };
        let params = json!({"sessionId": session, "prompt": blocks});
        self.request("session/prompt", params, Sent::Prompt(says));
    }
}

/// How an error of the agent's ends the call: one that asks for a sign-in is the connector's,
/// else its words decide, else nothing tells.
fn class_of(error: &Value, said: &str) -> Class {
    if error["code"].as_i64() == Some(AUTH_REQUIRED) {
        return Class::Auth;
    }
    classify::words(said).unwrap_or(Class::Unknown)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_error_that_asks_for_a_sign_in_is_the_connectors() {
        let auth = json!({"code": -32000, "message": "Authentication required"});
        assert_eq!(class_of(&auth, "Authentication required"), Class::Auth);
        let other = json!({"code": -32603, "message": "socket hang up"});
        assert_eq!(class_of(&other, "socket hang up"), Class::Down);
    }
}
