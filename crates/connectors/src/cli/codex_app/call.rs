//! A coding call's state, from its first request to its end: our requests and their answers,
//! Codex's requests and notifications, the turns of its thread, the messages steered in.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use alpaa_core::{Ask, Event, Img, Native, Need, Say, ToolHost};
use serde_json::{Value, json};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender};
use tokio::time::Instant;

use super::LIMITS;
use super::reply::Tag;
use super::rpc::{Rpc, Sent};
use super::session;
use crate::agent::wire::Live;
use crate::cli::asking::Asking;
use crate::cli::codex_app_stream::{AppStream, Outcome, key};
use crate::cli::codex_args::Policy;
use crate::cli::codex_limits;
use crate::cli::plan::Windows;

/// How long the thread waits for Codex to take a1pa's skills' root: a version that never
/// answers works on without them.
const ROOTS_WAIT: std::time::Duration = std::time::Duration::from_secs(5);

mod requests;

/// A call's state, from the first request to the end.
pub(super) struct Call<'a> {
    ask: &'a Ask,
    /// Where Codex works: the first folder, or a chat's steady empty folder.
    cwd: PathBuf,
    /// Our tools; None: a compaction, with none.
    tools: Option<Arc<dyn ToolHost>>,
    policy: Policy,
    pub(super) rpc: Rpc,
    pub(super) stream: AppStream,
    pub(super) asking: Asking<Tag>,
    events: &'a UnboundedSender<Event>,
    windows: Arc<Windows>,
    /// Where images are written for Codex to read.
    dir: PathBuf,
    imgs: usize,
    thread: Option<String>,
    /// The thread id this conversation's calls resume (`session`); None: a fresh thread.
    key: Option<String>,
    /// Smart-Compact off: the conversation's own thread, kept and resumed with its turns (the
    /// one to resume, or a new one); None: a thread opened empty.
    pub(super) native: Option<Native>,
    /// The turn under way, once Codex told its id.
    pub(super) turn: Option<String>,
    /// How many `turn/start`s wait on their answer.
    starting: usize,
    /// Turns that ended: an answer to their start coming late starts nothing.
    ended: HashSet<String>,
    /// A turn that ended while messages steered into it still waited on their answer: what
    /// follows it waits for those answers.
    held: Option<Outcome>,
    /// What the user allowed the like of until the call ends: Codex's own "for the session"
    /// covers only the very command or patch, so the rest is answered here.
    allowed: HashSet<Need>,
    /// Messages a steer did not take: they go on in the next turn, or back to the engine.
    pub(super) back: Vec<Say>,
    pub(super) outcome: Option<Outcome>,
    /// Plan windows were told during the call.
    pub(super) told: bool,
    /// The windows' read after the turn, and until when it is waited for.
    pub(super) reading: Option<Instant>,
    pub(super) done: bool,
    /// a1pa's skills for the call, the folder of their `SKILL.md`s (`Work::skills`).
    pub(super) skills: Option<PathBuf>,
    /// The thread waits for Codex to take the skills' root, until then at most, for Codex of
    /// that version (its rollouts record it): an answer or the time opens it.
    pub(super) roots: Option<(Instant, String)>,
}

impl<'a> Call<'a> {
    /// A call on `ask`, in `cwd` with `policy`, whose requests are written to `input`; images
    /// go in `dir`.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn new(
        ask: &'a Ask,
        cwd: PathBuf,
        policy: Policy,
        input: UnboundedSender<String>,
        events: &'a UnboundedSender<Event>,
        windows: Arc<Windows>,
        dir: &Path,
    ) -> Call<'a> {
        let key = session::key(ask).map(|k| session::thread_id(&ask.pick.connector, &k));
        Call {
            ask,
            cwd,
            tools: ask.tools.clone(),
            policy,
            rpc: Rpc::new(input),
            stream: AppStream::new(Live::new(events.clone())),
            asking: Asking::new(),
            events,
            windows,
            dir: dir.to_path_buf(),
            imgs: 0,
            thread: None,
            key,
            native: None,
            turn: None,
            starting: 0,
            ended: HashSet::new(),
            held: None,
            allowed: HashSet::new(),
            back: Vec::new(),
            outcome: None,
            told: false,
            reading: None,
            done: false,
            skills: None,
            roots: None,
        }
    }
}

impl Call<'_> {
    /// One message from Codex: an answer to ours, a request, a notification.
    pub(super) async fn on(&mut self, msg: &Value, inbox: &mut UnboundedReceiver<Say>) {
        let method = msg["method"].as_str();
        match (method, msg.get("id")) {
            (Some(method), Some(id)) => self.request(id.clone(), method, &msg["params"]),
            (Some(method), None) => self.note(method, &msg["params"], inbox).await,
            (None, Some(id)) => {
                if let Some(sent) = self.rpc.answered(id) {
                    self.answered(sent, msg, inbox).await;
                }
            }
            (None, None) => {}
        }
    }

    async fn answered(&mut self, sent: Sent, msg: &Value, inbox: &mut UnboundedReceiver<Say>) {
        let failed = msg["error"]["message"]
            .as_str()
            .map(|why| format!("Codex: {why}"));
        let result = &msg["result"];
        match (sent, failed) {
            (Sent::Init, None) => {
                self.rpc.notify("initialized");
                let agent = result["userAgent"].as_str().unwrap_or_default();
                let version = session::version(agent).to_string();
                // a1pa's skills, for this app server only (nothing written in the user's
                // config), taken before the thread that lists them opens.
                match &self.skills {
                    Some(root) => {
                        // Allocated: the root as the request carries it.
                        let params = json!({"extraRoots": [root.display().to_string()]});
                        self.rpc
                            .request("skills/extraRoots/set", params, Sent::Roots);
                        self.roots = Some((Instant::now() + ROOTS_WAIT, version));
                    }
                    None => self.thread_for(version).await,
                }
            }
            (Sent::Resume, None) if self.native.is_none() && has_turns(result) => {
                tracing::debug!("codex resumed a thread with turns of its own: a fresh one");
                self.fresh();
            }
            (Sent::Resume, None) => self.begin(result).await,
            // The conversation's own thread is not there (another account's, its files gone):
            // the engine starts a new one, handed what it should know, at once.
            (Sent::Resume, Some(why)) if self.native.is_some() => {
                if let Some(tools) = &self.tools {
                    tools.session(None);
                }
                self.end(failure(why));
            }
            (Sent::Resume, Some(why)) => {
                tracing::debug!("codex resumed no thread ({why}): a fresh one");
                self.fresh();
            }
            (Sent::Thread, None) => self.begin(result).await,
            (Sent::Turn(_), None) => {
                self.starting = self.starting.saturating_sub(1);
                let id = result["turn"]["id"].as_str().map(str::to_string);
                if id.as_ref().is_some_and(|id| !self.ended.contains(id)) {
                    self.turn = id;
                }
            }
            (Sent::Turn(says), Some(why)) => {
                self.starting = self.starting.saturating_sub(1);
                self.back.extend(says);
                self.end(failure(why));
            }
            (Sent::Steer(says), Some(why)) => {
                tracing::debug!("codex took no steer ({why}): it goes on in a next turn");
                self.back.extend(says);
            }
            // Taken: a steer answered after its turn ended was taken before it did (one that
            // came too late is refused).
            (Sent::Steer(_), None) => {}
            (Sent::Limits, None) => {
                self.windows_from(result);
                self.done = true;
            }
            (Sent::Limits, Some(why)) => {
                tracing::debug!("the plan windows: {why}");
                self.done = true;
            }
            // A Codex that does not take them works without them.
            // Taken or not, the thread opens: a version that knows no extra roots works on.
            (Sent::Roots, failed) => {
                if let Some(why) = failed {
                    tracing::debug!("codex took no skills: {why}");
                }
                self.roots_done().await;
            }
            (Sent::Init | Sent::Thread, Some(why)) => self.end(failure(why)),
        }
        if !self.rpc.steering()
            && let Some(out) = self.held.take()
        {
            self.after_turn(out, inbox).await;
        }
    }

    /// The call's thread: this conversation's, resumed from a rollout of its opening only
    /// (`session`), else a fresh one.
    /// The skills' root taken, refused or waited for long enough: the thread opens, once.
    pub(super) async fn roots_done(&mut self) {
        if let Some((_, version)) = self.roots.take() {
            self.thread_for(version).await;
        }
    }

    async fn thread_for(&mut self, version: String) {
        // Cloned: a few bytes (the thread to resume), read while `own` borrows the call.
        if let Some(native) = self.native.clone() {
            return self.own(native);
        }
        let Some(id) = self.key.clone() else {
            return self.fresh();
        };
        let cwd = &self.cwd;
        match session::rollout(&self.dir, &id, cwd, &self.ask.system, &version).await {
            Ok(path) => {
                let p = &self.policy;
                let params = json!({
                    "threadId": id,
                    "path": path.display().to_string(),
                    "cwd": cwd.display().to_string(),
                    "model": self.ask.pick.model,
                    "approvalPolicy": p.approval,
                    "approvalsReviewer": p.reviewer,
                    "sandbox": p.sandbox,
                });
                self.rpc.request("thread/resume", params, Sent::Resume);
            }
            Err(e) => {
                tracing::debug!("codex: could not write the thread's opening ({e}): a fresh one");
                self.fresh();
            }
        }
    }

    /// Smart-Compact off: the conversation's own thread, resumed with its turns, or a new one
    /// kept by Codex, with the user's instructions after its own prompt.
    fn own(&mut self, native: Native) {
        let p = &self.policy;
        let mut params = json!({
            "cwd": self.cwd.display().to_string(),
            "model": self.ask.pick.model,
            "approvalPolicy": p.approval,
            "approvalsReviewer": p.reviewer,
            "sandbox": p.sandbox,
        });
        match native.resume {
            Some(id) => {
                params["threadId"] = json!(id);
                self.rpc.request("thread/resume", params, Sent::Resume);
            }
            None => {
                params["ephemeral"] = json!(false);
                if !self.ask.system.trim().is_empty() {
                    params["developerInstructions"] = json!(&*self.ask.system);
                }
                self.rpc.request("thread/start", params, Sent::Thread);
            }
        }
    }

    /// A fresh thread, ephemeral: nothing of it is saved.
    fn fresh(&mut self) {
        let p = &self.policy;
        let params = json!({
            "cwd": self.cwd.display().to_string(),
            "model": self.ask.pick.model,
            "ephemeral": true,
            "approvalPolicy": p.approval,
            "approvalsReviewer": p.reviewer,
            "sandbox": p.sandbox,
        });
        self.rpc.request("thread/start", params, Sent::Thread);
    }

    /// The thread is there (`result` of its start or resume): the call's first turn, with the
    /// call's blocks as its input, laid out as the engine laid them.
    async fn begin(&mut self, result: &Value) {
        self.thread = result["thread"]["id"].as_str().map(str::to_string);
        // The conversation's own thread: told, so its next turn resumes it.
        if self.native.is_some()
            && let (Some(tools), Some(id)) = (&self.tools, &self.thread)
        {
            // Cloned: the engine keeps its own, the call keeps the thread it runs on.
            tools.session(Some(id.clone()));
        }
        let text: String = self.ask.blocks.iter().map(|b| b.text.as_str()).collect();
        let imgs = self.ask.imgs.clone();
        self.start(&text, &imgs, Vec::new()).await;
    }

    /// Starts a turn on the thread with `text` and `imgs`; `says`: the messages it carries, if
    /// it follows another turn, given back if it cannot start.
    async fn start(&mut self, text: &str, imgs: &[Img], says: Vec<Say>) {
        let Some(thread) = self.thread.clone() else {
            self.back.extend(says);
            return self.end(failure("Codex started no thread.".into()));
        };
        let input = match self.input(text, imgs).await {
            Ok(input) => input,
            Err(e) => {
                self.back.extend(says);
                return self.end(failure(format!("Could not prepare Codex: {e}")));
            }
        };
        let p = &self.policy;
        let mut params = json!({
            "threadId": thread,
            "input": input,
            "cwd": self.cwd.display().to_string(),
            "model": self.ask.pick.model,
            "approvalPolicy": p.approval,
            "approvalsReviewer": p.reviewer,
            "sandboxPolicy": p.sandbox_policy,
        });
        if let Some(effort) = &self.ask.pick.effort {
            params["effort"] = json!(effort);
        }
        // Always said: the account's own `config.toml` may set a tier, and the conversation's
        // choice is the one that runs (docs/CONNECTORS.md §7).
        params["serviceTier"] = json!(service_tier(self.ask.pick.speed.as_deref()));
        self.starting += 1;
        self.rpc.request("turn/start", params, Sent::Turn(says));
    }

    /// Hands messages to the turn under way.
    pub(super) async fn steer(&mut self, says: Vec<Say>) {
        let (Some(thread), Some(turn)) = (self.thread.clone(), self.turn.clone()) else {
            self.back.extend(says);
            return;
        };
        let (text, imgs) = joined(&says);
        match self.input(&text, &imgs).await {
            Ok(input) => {
                let params = json!({"threadId": thread, "expectedTurnId": turn, "input": input});
                self.rpc.request("turn/steer", params, Sent::Steer(says));
            }
            Err(e) => {
                tracing::debug!("codex: could not write a message's images: {e}");
                self.back.extend(says);
            }
        }
    }

    /// A turn's input: the text, then the images as files Codex reads.
    async fn input(&mut self, text: &str, imgs: &[Img]) -> std::io::Result<Value> {
        // Never a command of Codex's: the user's words (`cli::words`).
        let mut items = vec![json!({"type": "text", "text": super::super::words::as_words(text)})];
        // Codex hands them to the API as they are: fit to its limits first (a BMP or a TIFF made
        // a PNG, a picture too large made smaller). Copied: the images' bytes are shared, the
        // list is the fitting's own.
        let caps = crate::models::codex(&self.ask.pick.model).images;
        let imgs = crate::images::fit_list(imgs.to_vec(), caps, imgs.len()).await;
        for img in &imgs {
            let ext = img.mime.rsplit('/').next().unwrap_or("png");
            let path = self.dir.join(format!("image-{}.{ext}", self.imgs));
            self.imgs += 1;
            tokio::fs::write(&path, &img.data[..]).await?;
            items.push(json!({"type": "localImage", "path": path.display().to_string()}));
        }
        Ok(Value::Array(items))
    }

    async fn note(&mut self, method: &str, p: &Value, inbox: &mut UnboundedReceiver<Say>) {
        match method {
            "serverRequest/resolved" => self.asking.withdraw(&key(&p["requestId"])),
            "account/rateLimits/updated" => self.windows_from(p),
            // Every thread's requests use the account: a subagent's too.
            "thread/tokenUsage/updated" => self.stream.usage(p),
            _ => {
                // Another thread's (a subagent of its own): its steps are not the call's.
                if let (Some(of), Some(ours)) = (p["threadId"].as_str(), self.thread.as_deref())
                    && of != ours
                {
                    return;
                }
                // Before its start is answered, the turn's end may come first.
                let turn = if self.starting > 0 {
                    None
                } else {
                    Some(self.turn.clone().unwrap_or_default())
                };
                if let Some(out) = self.stream.note(method, p, turn.as_deref()) {
                    if let Some(id) = p["turn"]["id"].as_str() {
                        self.ended.insert(id.to_string());
                    }
                    self.turn = None;
                    if self.rpc.steering() {
                        // Whether its steers were taken decides what follows.
                        self.held = Some(out);
                    } else {
                        self.after_turn(out, inbox).await;
                    }
                }
            }
        }
    }

    /// What follows a turn: messages handed as it ended go on in the same thread, as Claude
    /// Code's do; else the call ends.
    async fn after_turn(&mut self, out: Outcome, inbox: &mut UnboundedReceiver<Say>) {
        if out.ok {
            let mut more = std::mem::take(&mut self.back);
            more.extend(std::iter::from_fn(|| inbox.try_recv().ok()));
            if !more.is_empty() {
                let (text, imgs) = joined(&more);
                return self.start(&text, &imgs, more).await;
            }
        }
        self.end(out);
    }

    /// The call's end: then the plan's windows, unless they came with it.
    fn end(&mut self, out: Outcome) {
        self.outcome = Some(out);
        if self.told {
            self.done = true;
        } else {
            let params = json!({"excludeResetCreditDetails": true});
            self.rpc
                .request("account/rateLimits/read", params, Sent::Limits);
            self.reading = Some(Instant::now() + LIMITS);
        }
    }

    /// Plan windows Codex told (`{rateLimits}`), for the call and for the account. A model's own
    /// allowance (`limitId` other than `codex`) never stands for the account's, as they merge
    /// them; a snapshot without a window keeps those told before.
    fn windows_from(&mut self, p: &Value) {
        let limit = p["rateLimits"]["limitId"].as_str();
        if limit.is_some_and(|id| id != "codex") {
            return;
        }
        let limits = codex_limits::read_limits(p);
        if limits.windows.is_empty() {
            return;
        }
        self.told = true;
        for window in &limits.windows {
            let _ = self.events.send(window.clone());
        }
        self.windows.told(limits);
    }

    /// The messages handed to the call that no turn is known to have taken: those a steer or a
    /// start gave back, and those whose steer or start was never answered. The engine sends them
    /// again.
    pub(super) fn left(&mut self) -> Vec<Say> {
        let mut left = std::mem::take(&mut self.back);
        left.extend(self.rpc.untaken());
        left
    }
}

/// A failure of the call's own requests, as its outcome.
fn failure(text: String) -> Outcome {
    Outcome {
        ok: false,
        text,
        info: Value::Null,
    }
}

/// Messages as one input: their texts, then their images.
fn joined(says: &[Say]) -> (String, Vec<Img>) {
    let text = says
        .iter()
        .map(|s| s.text.as_str())
        .collect::<Vec<_>>()
        .join("\n\n");
    let imgs = says.iter().flat_map(|s| s.imgs.iter().cloned()).collect();
    (text, imgs)
}

/// Whether a resumed thread holds turns: the rollout we wrote holds none, so these would be
/// another's (a thread of that id Codex already knew), and the view must stay the only thing a
/// call carries (docs/MEMORY.md §7).
fn has_turns(result: &Value) -> bool {
    result["thread"]["turns"]
        .as_array()
        .is_some_and(|turns| !turns.is_empty())
}

/// The tier a speed is asked of Codex under (`turn/start`'s `serviceTier`, Codex 0.166): its Fast
/// tier is `priority`, `default` is its explicit normal speed, and any other is the word its
/// model list gave (`codex_limits::read_models`).
pub(super) fn service_tier(speed: Option<&str>) -> &str {
    match speed {
        None => "default",
        Some(alpaa_core::FAST) => "priority",
        Some(other) => other,
    }
}
