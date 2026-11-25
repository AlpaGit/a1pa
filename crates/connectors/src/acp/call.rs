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

mod error;
mod now;
mod permissions;
#[cfg(test)]
mod tests;

use error::{class_of, gone_words};

/// The protocol version we speak.
const VERSION: u64 = 1;

/// The JSON-RPC code of an agent that needs its user to sign in first.
const AUTH_REQUIRED: i64 = -32000;

/// The JSON-RPC code of a resource that is not there (a session gone).
const NOT_FOUND: i64 = -32002;

/// The JSON-RPC code of a request cancelled (the language-server convention some agents answer a
/// cancelled prompt with, rather than its `cancelled` stop reason).
const CANCELLED: i64 = -32800;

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
    queued: Vec<alpaa_core::Input>,
    /// Admission may await the engine's durable logging, outside protocol parsing.
    want_more: bool,
    /// A request was declined by the user's message, or a message was sent now (`now`): the
    /// prompt under way was cancelled, and its end goes on with that message rather than ending
    /// the call.
    answering: bool,
    /// A message was handed while a prompt runs: it is sent now, once the turn is between two
    /// steps (`now`).
    steer: bool,
    /// Only a new session's first prompt has the same count if usage is per-turn or cumulative.
    first_usage: bool,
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
    /// Antigravity's CLI (a Google account): it takes our MCP server over HTTP though its
    /// `initialize` announces none, and words some failures as its reply (`antigravity`).
    pub antigravity: bool,
    /// A Google account's turn: the conversation's session it goes on, and what it adds to it
    /// (`kept`). None: any other call.
    pub keeping: Option<super::kept::Keeping>,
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
        let first_usage = native.as_ref().is_none_or(|n| n.resume.is_none());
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
            want_more: false,
            answering: false,
            steer: false,
            first_usage,
            options: Value::Null,
            stale: false,
            allowed: HashSet::new(),
            pending: HashMap::new(),
            kinds: HashMap::new(),
            outcome: None,
            antigravity: false,
            keeping: None,
        }
    }

    /// Whether the reply being written is Antigravity's own failure or its plan's limit, written
    /// as the reply of a turn it ends well (`antigravity::failure`, `antigravity::limit`): how
    /// the call then fails, in its words. It was held unshown (`Updates::screen`), and goes
    /// unlogged: it is no reply of the model's.
    fn said_failure(&self) -> Option<(Class, String)> {
        if !self.updates.screen {
            return None;
        }
        let reply = self.updates.writing();
        // Owned, as below: the words outlive the reply they were read from.
        if let Some(why) = super::antigravity::limit(reply) {
            return Some((Class::Limit, why.to_string()));
        }
        let why = super::antigravity::failure(reply)?;
        Some((
            classify::words(why).unwrap_or(Class::Unknown),
            why.to_string(),
        ))
    }

    /// The session the call opened or went on, once the agent named it.
    pub(super) fn session(&self) -> Option<&str> {
        self.session.as_deref()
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

    /// Closes only when negotiated. This id is read separately after the turn has ended, so a
    /// late prompt response cannot continue the call while its resources are being released.
    pub(super) fn close(&mut self) -> Option<u64> {
        if !self.caps.is_some_and(|c| c.close) {
            return None;
        }
        let session = self.session.as_deref()?;
        self.next += 1;
        // Owned JSON and line: the writer runs independently of this borrow of the session.
        self.line(&json!({"jsonrpc": "2.0", "id": self.next,
            "method": "session/close", "params": {"sessionId": session}}));
        Some(self.next)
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
    pub(super) fn hand(&mut self, say: impl Into<alpaa_core::Input>) {
        self.queued.push(say.into());
        self.steer = true;
        self.send_now();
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
        left.extend(
            self.queued
                .drain(..)
                .filter_map(alpaa_core::Input::returned),
        );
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
                if let Some(keeping) = &mut self.keeping {
                    keeping.note(u);
                }
                if let (Some(id), Some(kind)) = (u["toolCallId"].as_str(), u["kind"].as_str()) {
                    // Owned: kept by call until its permission is asked.
                    self.kinds.insert(id.to_string(), kind.to_string());
                }
                self.updates.note(u);
                // A message handed waits for the turn to be between two steps.
                self.send_now();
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
                self.updates.screen = self.antigravity || caps.antigravity;
                let mut params = json!({
                    "cwd": self.cwd.to_string_lossy(),
                    "mcpServers": self.servers(caps.http || self.antigravity),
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
                    Some((field, system)) => params[field] = system,
                    None => self.head = true,
                }
                let kept = self
                    .keeping
                    .as_mut()
                    .filter(|_| caps.resume)
                    .and_then(|k| k.resume.clone().map(|id| (k, id)));
                if let Some((keeping, id)) = kept {
                    // A Google account's kept session, resumed (no history comes back). Copied:
                    // the same opening without its id, for a new session if it is gone.
                    keeping.reopen = Some(params.clone());
                    self.session = Some(id.clone());
                    params["sessionId"] = Value::from(id);
                    self.request("session/resume", params, Sent::Again);
                    return;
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
                if let Some(keeping) = &mut self.keeping {
                    keeping.resumed = matches!(sent, Sent::Again);
                }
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
                let failed = self.said_failure();
                match failed {
                    Some(_) => self.updates.drop_reply(),
                    None => self.updates.end_reply(),
                }
                if std::mem::take(&mut self.first_usage)
                    && let Some(usage) = usage_of(&result["usage"])
                {
                    self.updates.send(Event::Usage(usage));
                }
                // Whatever the prompt's end, what was handed goes in the next one, if any.
                self.steer = false;
                let answering = std::mem::take(&mut self.answering);
                match result["stopReason"].as_str().unwrap_or("end_turn") {
                    // Cancelled for the user's message: it goes on now, or, none here (it waits
                    // for the next call), the call ends as the user asked.
                    "cancelled" if answering => {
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
                    _ => match failed {
                        // Antigravity's own failure or its plan's limit, worded as the reply: it
                        // fails the call in its words.
                        Some((class, why)) => self.end(Outcome::Failed(class, why)),
                        // Done, or stopped by its own limits: what it wrote stands.
                        None if self.queued.is_empty() => {
                            let last = std::mem::take(&mut self.updates.last);
                            self.end(Outcome::Done(last));
                        }
                        None => self.prompt_more(),
                    },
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
        // A Google account's kept session that does not go on, whatever the reason: a new one,
        // opened as it would have been.
        if matches!(sent, Sent::Again)
            && let Some(params) = self.keeping.as_mut().and_then(|k| k.reopen.take())
        {
            tracing::debug!("acp: the kept session did not go on ({why}); a new one opens");
            self.session = None;
            self.request("session/new", params, Sent::New);
            return;
        }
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
            // Cancelled for the user's message, and ended by an error rather than `cancelled`:
            // one that says so, and nothing only the user can act on (a sign-in, a limit, a
            // credit), ends as a cancelled prompt does; any other fails the call, its messages
            // kept for the next.
            Sent::Prompt(says) if self.answering => {
                self.answering = false;
                self.steer = false;
                let class = class_of(error, &format!("{why}\n{data}"));
                let cancelled = (error["code"].as_i64() == Some(CANCELLED)
                    || why.to_ascii_lowercase().contains("cancel"))
                    && !matches!(class, Class::Auth | Class::Limit | Class::Credit);
                if !cancelled {
                    self.queued
                        .splice(0..0, says.into_iter().map(alpaa_core::Input::Ready));
                    self.end(Outcome::Failed(class, why));
                    return;
                }
                if let Some((class, why)) = self.said_failure() {
                    self.updates.drop_reply();
                    self.end(Outcome::Failed(class, why));
                } else {
                    self.updates.end_reply();
                    if self.queued.is_empty() {
                        let last = std::mem::take(&mut self.updates.last);
                        self.end(Outcome::Done(last));
                    } else {
                        self.prompt_more();
                    }
                }
            }
            Sent::Prompt(says) => {
                self.queued
                    .splice(0..0, says.into_iter().map(alpaa_core::Input::Ready));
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
        // A kept session gone on with holds the view: only the turn's state and messages go.
        let from = self
            .keeping
            .as_ref()
            .filter(|k| k.resumed)
            .map_or(0, |k| k.tail);
        let blocks = prompt::first(self.ask, self.head && fresh, self.images(), from);
        self.send_prompt(blocks, Vec::new());
    }

    fn prompt_more(&mut self) {
        if self
            .queued
            .iter()
            .any(|i| matches!(i, alpaa_core::Input::Pending(_)))
        {
            self.want_more = true;
            return;
        }
        let says: Vec<Say> = self
            .queued
            .drain(..)
            .filter_map(alpaa_core::Input::returned)
            .collect();
        let blocks = prompt::more(&says, self.images());
        self.send_prompt(blocks, says);
    }

    pub(super) async fn flush_pending(&mut self, stop: &tokio_util::sync::CancellationToken) {
        if !std::mem::take(&mut self.want_more) {
            return;
        }
        let says = alpaa_core::Input::claim_all(std::mem::take(&mut self.queued)).await;
        if stop.is_cancelled() {
            self.queued
                .extend(says.into_iter().map(alpaa_core::Input::Ready));
            return;
        }
        if says.is_empty() {
            let last = std::mem::take(&mut self.updates.last);
            self.end(Outcome::Done(last));
        } else {
            let blocks = prompt::more(&says, self.images());
            self.send_prompt(blocks, says);
        }
    }

    fn send_prompt(&mut self, blocks: Vec<Value>, says: Vec<Say>) {
        let Some(session) = self.session.clone() else {
            return;
        };
        if let Some(keeping) = &mut self.keeping {
            keeping.sent(&blocks);
        }
        let params = json!({"sessionId": session, "prompt": blocks});
        self.request("session/prompt", params, Sent::Prompt(says));
    }
}
