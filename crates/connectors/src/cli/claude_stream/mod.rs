//! Claude Code's `stream-json` output, read into our events.
//!
//! What it tells (verified on Claude Code 2.1.x): `system`/`init` (the MCP servers and their
//! status); `stream_event` (the Messages API's own stream events: live text, thoughts, tool
//! input, and each request's usage); `assistant` (a finished message; `error` set when the API
//! failed: `authentication_failed`, `rate_limit`, `billing_error`, `overloaded`…); `user` (tool
//! results); `rate_limit_event` (the plan's windows: `five_hour`, `seven_day`… with their
//! utilization and reset time); `result` (the turn's end, its text, its usage).
//!
//! Why a call failed is read from its error channels only: an error `result`, its `errors`, an
//! `assistant` message Claude Code wrote about an API error, its stderr. Never from what the
//! model wrote, which may well speak of `/login` or of refresh tokens.

use std::collections::HashSet;

use alpaa_core::{ANSWERED, Ask, Event, Kind, Stop, Usage};
use serde_json::Value;

use crate::agent::wire::Live;
use crate::anthropic;
use crate::classify::{self, Class, clip};
use crate::cli::{SERVER, show};
use crate::limits;
use crate::reset::{self, LIMIT};

/// The prefix Claude Code puts on our tools' names: `mcp__{SERVER}__`.
pub(crate) const PREFIX: &str = "mcp__a1pa__";

/// A tool's name as we know it.
pub(crate) fn name(name: &str) -> String {
    name.strip_prefix(PREFIX).unwrap_or(name).to_string()
}

/// A turn's end, as its `result` line says.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Outcome {
    pub ok: bool,
    /// The turn's reply, when it ended answered.
    pub text: String,
    /// It ended on a refusal: the model's answer failed.
    pub refused: bool,
    /// What Claude Code said went wrong (its error result, its `errors`), when it failed.
    pub errors: String,
}

/// What the stream has read so far.
pub(crate) struct ClaudeStream {
    /// Our MCP server must connect.
    tools: bool,
    live: Live,
    /// Partial messages stream (a `message_start` came): finished messages were shown live
    /// already. Claude Code writes one finished message per content block, so it stays set.
    streamed: bool,
    /// The turn's replies, joined.
    text: String,
    usage: Usage,
    told: bool,
    stop_reason: String,
    /// The API answered: the session works.
    pub began: bool,
    /// The API error a message carried, and the words Claude Code put in that message.
    pub error: Option<String>,
    pub error_text: String,
    /// A plan window refused requests.
    pub rejected: bool,
    /// A used-up window was told with its reset.
    reset_told: bool,
    /// Where an API key came from, when the session started on one (`apiKeySource`).
    pub key: Option<String>,
    /// The permission mode the session started in (`permissionMode`).
    pub mode: Option<String>,
    /// The session it runs on, as it said when it started (`session_id`).
    pub session: Option<String>,
    /// Fast mode was refused for want of usage credits during the turn: Claude Code sent the
    /// requests again at the normal speed, while its state still says `on`.
    fast_refused: bool,
    /// Its work in the background (`claude_jobs`).
    pub jobs: crate::cli::claude_jobs::Jobs,
    /// The tool calls the user declined by a message (`Decision::Answered`): their results say
    /// so in a1pa's fixed words (`ANSWERED`), whatever Claude Code put there when its turn
    /// stopped for the message.
    pub answered: HashSet<String>,
}

/// The `apiKeySource`s of a session billed to an API key (the Agent SDK's `ApiKeySource`): an
/// environment key, a key helper, a Console login. Any other (`none`, an OAuth login, a value a
/// newer CLI adds) lets the call run: a guard must never lock its owner out.
const KEY_SOURCES: [&str; 3] = ["ANTHROPIC_API_KEY", "apiKeyHelper", "/login managed key"];

impl ClaudeStream {
    pub(crate) fn new(tools: bool, live: Live) -> ClaudeStream {
        ClaudeStream {
            tools,
            live,
            streamed: false,
            text: String::new(),
            usage: Usage::default(),
            told: false,
            stop_reason: String::new(),
            began: false,
            error: None,
            error_text: String::new(),
            rejected: false,
            reset_told: false,
            key: None,
            mode: None,
            session: None,
            fast_refused: false,
            jobs: Default::default(),
            answered: HashSet::new(),
        }
    }

    fn send(&self, ev: Event) {
        self.live.send(ev);
    }

    /// What streamed since the last finished message, to log, cut, when the call ends early.
    pub(crate) fn seen(&self) -> &[(Kind, String)] {
        &self.live.seen
    }

    /// Reads one line; the turn's end once its `result` comes. An error: the stream broke.
    pub(crate) fn line(&mut self, line: &str) -> Result<Option<Outcome>, String> {
        let msg: Value = serde_json::from_str(line).map_err(|_| {
            format!(
                "Claude Code wrote a line that is not JSON: {}",
                clip(line, 200)
            )
        })?;
        let ty = msg["type"].as_str().unwrap_or_default();
        if ty == "system" {
            self.jobs.read(&msg, crate::cli::claude_jobs::now_ms());
        }
        if ty == "system" && msg["subtype"] == "init" {
            self.mode = msg["permissionMode"].as_str().map(str::to_string);
            // Allocated: kept for the call's end, a few dozen bytes.
            self.session = msg["session_id"].as_str().map(str::to_string);
            tracing::debug!(
                "claude code started: {:?}, key source {:?}",
                self.mode,
                msg["apiKeySource"].as_str()
            );
            // A key a setting gave it (a project's, the user's), in place of the account's
            // subscription: the call stops before anything is billed to it.
            if let Some(source) = msg["apiKeySource"]
                .as_str()
                .filter(|s| KEY_SOURCES.contains(s))
            {
                self.key = Some(source.to_string());
                return Ok(None);
            }
        }
        if ty == "system" && msg["subtype"] == "init" && self.tools {
            let ours = msg["mcp_servers"]
                .as_array()
                .and_then(|list| list.iter().find(|s| s["name"] == SERVER));
            let status = ours.map_or("missing", |s| s["status"].as_str().unwrap_or("unknown"));
            // Only a server that will not connect breaks the call: one still connecting
            // (`pending`), or a status this does not know, may well serve the tools in time.
            if matches!(status, "missing" | "failed" | "needs-auth" | "disabled") {
                return Err(format!(
                    "Claude Code could not connect to a1pa's tools: {status}"
                ));
            }
            if status != "connected" {
                tracing::debug!("claude code: our tools' server is {status}");
            }
        }
        // Its notice that fast mode ran out of usage credits (once a turn): the requests went
        // again at the normal speed.
        if ty == "system"
            && msg["subtype"] == "notification"
            && msg["key"] == "fast-mode-overage-rejected"
        {
            self.fast_refused = true;
        }
        if msg["parent_tool_use_id"].is_string() {
            return Ok(None);
        }
        match ty {
            "stream_event" => self.event(&msg["event"]),
            "assistant" => self.assistant(&msg),
            "user" => {
                for block in msg["message"]["content"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter(|b| b["type"] == "tool_result")
                {
                    let answered = block["tool_use_id"]
                        .as_str()
                        .is_some_and(|id| self.answered.contains(id));
                    let text = show(&block["content"]);
                    let text = if answered {
                        // Allocated: the result's text, owned by its entry.
                        format!("error: {ANSWERED}")
                    } else if text.is_empty() {
                        "(no output)".to_string()
                    } else {
                        text
                    };
                    let text = if block["is_error"] == true && !answered {
                        format!("error: {text}")
                    } else {
                        text
                    };
                    self.send(Event::Entry {
                        kind: Kind::Echo,
                        text,
                    });
                }
            }
            "rate_limit_event" => {
                self.began = true;
                let info = &msg["rate_limit_info"];
                if info["status"] == "rejected" {
                    self.rejected = true;
                }
                for w in windows(info) {
                    if let Event::Window {
                        used,
                        resets_in: Some(_),
                        ..
                    } = &w
                        && *used >= 1.0
                    {
                        self.reset_told = true;
                    }
                    self.send(w);
                }
            }
            "result" => return Ok(Some(self.result(&msg))),
            _ => {}
        }
        Ok(None)
    }

    fn event(&mut self, ev: &Value) {
        match ev["type"].as_str().unwrap_or_default() {
            "message_start" => {
                self.streamed = true;
                self.began = true;
                self.usage = Usage::default();
                read_usage(&mut self.usage, &ev["message"]["usage"]);
            }
            "message_delta" => {
                if let Some(stop) = ev["delta"]["stop_reason"].as_str() {
                    self.stop_reason = stop.to_string();
                }
                read_usage(&mut self.usage, &ev["usage"]);
            }
            "message_stop" => {
                self.told = true;
                self.send(Event::Usage(self.usage));
            }
            _ => {}
        }
        anthropic::live(ev, &mut self.live, name);
    }

    fn assistant(&mut self, msg: &Value) {
        if let Some(error) = msg["error"].as_str() {
            // A message Claude Code writes about an API error is not the model's reply: the
            // call's end tells it. Nor does it show the session works.
            self.error = Some(error.to_string());
            self.error_text = msg["message"]["content"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|b| b["text"].as_str())
                .collect::<Vec<_>>()
                .join("\n");
            return;
        }
        self.began = true;
        let mut joined = false;
        for b in msg["message"]["content"].as_array().into_iter().flatten() {
            match b["type"].as_str().unwrap_or_default() {
                "text" => {
                    let text = b["text"].as_str().unwrap_or_default().trim();
                    if text.is_empty() {
                        continue;
                    }
                    if !self.streamed {
                        self.send(Event::Text(text.to_string()));
                    }
                    self.send(Event::Entry {
                        kind: Kind::Agent,
                        text: text.to_string(),
                    });
                    if !self.text.is_empty() {
                        self.text.push_str(if joined { "" } else { "\n\n" });
                    }
                    self.text.push_str(text);
                    joined = true;
                    continue;
                }
                "thinking" if !self.streamed => {
                    let thought = b["thinking"].as_str().unwrap_or_default();
                    if !thought.is_empty() {
                        self.send(Event::Thought(thought.to_string()));
                    }
                }
                "tool_use" | "server_tool_use" => {
                    let text = format!(
                        "{} {}",
                        name(b["name"].as_str().unwrap_or_default()),
                        b["input"]
                    );
                    self.send(Event::Entry {
                        kind: Kind::Tool,
                        text,
                    });
                }
                _ => {}
            }
            joined = false;
        }
        // Logged: what streamed of it is no longer a cut piece to log if the call ends early.
        self.live.seen.clear();
    }

    fn result(&mut self, msg: &Value) -> Outcome {
        let failed = msg["is_error"] == true;
        let ok = !failed && msg["subtype"] == "success";
        let result = msg["result"].as_str().unwrap_or_default();
        // An error result's text is Claude Code's word on the failure, not a reply.
        let mut errors: Vec<&str> = Vec::new();
        if failed && !result.trim().is_empty() {
            errors.push(result);
        }
        errors.extend(
            msg["errors"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str),
        );
        let mut errors = errors.join("\n");
        // When a usage limit lifts, as its message says it ("Claude AI usage limit
        // reached|<reset>", "You've hit your 5-hour limit, resets 3am"), if no window said it.
        if !ok
            && !self.reset_told
            && let Some(window) = self.limit_window(&errors)
        {
            self.reset_told = true;
            self.send(window);
        }
        if !ok && errors.trim().is_empty() {
            let subtype = msg["subtype"].as_str().unwrap_or("error");
            errors = format!("Claude Code ended the turn: {subtype}.");
        }
        // The speed the turn ran at, as Claude Code tells it (`fast_mode_state`: `on`, `off`, or
        // `cooldown` after fast mode's own rate limit; why it can't serve, when it says, in the
        // words of its SDK's `fast_mode_disabled_reason`). Refused for want of credits during
        // the turn, it ran at the normal speed whatever the state says.
        if self.fast_refused {
            self.send(Event::Speed {
                ran: None,
                // Owned: the event goes on to the engine (one short word).
                why: Some("out_of_credits".to_string()),
            });
        } else if let Some(state) = msg["fast_mode_state"].as_str() {
            let why = msg["fast_mode_disabled_reason"]
                .as_str()
                .or((state == "cooldown").then_some(state));
            self.send(Event::Speed {
                ran: (state == "on").then(|| alpaa_core::FAST.to_string()),
                // Owned: the event goes on to the engine (one short word).
                why: why.map(str::to_string),
            });
        }
        if !self.told {
            let mut usage = Usage::default();
            read_usage(&mut usage, &msg["usage"]);
            if usage.prefix() + usage.output > 0 {
                self.send(Event::Usage(usage));
            }
        }
        if ok && self.text.is_empty() && !result.is_empty() {
            self.send(Event::Entry {
                kind: Kind::Agent,
                text: result.to_string(),
            });
        }
        let text = if ok {
            [result, &self.text]
                .into_iter()
                .find(|t| !t.trim().is_empty())
                .unwrap_or("Claude Code ended without an answer.")
        } else {
            ""
        };
        let outcome = Outcome {
            ok,
            text: text.to_string(),
            refused: self.stop_reason == "refusal",
            errors,
        };
        self.text.clear();
        self.told = false;
        self.stop_reason.clear();
        if ok {
            // A turn that ended answered leaves nothing to sort the next one's failure by
            // (a message handed mid-call goes on in the same session).
            self.error = None;
            self.error_text.clear();
            self.rejected = false;
            self.reset_told = false;
        }
        outcome
    }

    /// Why a call failed: the API error its messages carried, a rejected plan window, else what
    /// its error channels say (`told`: the error result, stderr…; never the model's words).
    pub(crate) fn stop(&self, told: &str, ask: &Ask) -> Stop {
        let said = classify::words(&format!("{}\n{told}", self.error_text));
        let class = match self.error.as_deref() {
            // A plan's limit, whatever error Claude Code tags it with: it lifts on its own.
            Some(error) if error != "max_output_tokens" && said == Some(Class::Limit) => {
                Class::Limit
            }
            Some(
                "authentication_failed"
                | "oauth_org_not_allowed"
                | "verification_required"
                | "cloud_credential_error"
                | "account_on_hold",
            ) => Class::Auth,
            // Credit or billing the account lacks: only its owner can act, nothing resets it,
            // and signing in again changes nothing.
            Some("billing_error") => Class::Credit,
            // The output limit, which Claude Code meets on its own: all it wrote stands, said
            // as such for a reply someone waits on; a compaction stops as a refusal would.
            Some("max_output_tokens") if ask.foreground => return Stop::Cut,
            Some("max_output_tokens") => return Stop::Fail,
            // The API rejected the request as it is (a 400: too long, a model it has not).
            Some("invalid_request") => Class::Reject,
            _ if self.rejected => Class::Limit,
            _ => said.unwrap_or(Class::Unknown),
        };
        classify::stop(class, ask)
    }

    /// The used-up window a usage limit's message says (the error result, or the message Claude
    /// Code wrote about the API error), when it says when the limit lifts.
    fn limit_window(&self, errors: &str) -> Option<Event> {
        let said = format!("{errors}\n{}", self.error_text);
        if classify::words(&said) == Some(Class::Limit) {
            reset::window(&said)
        } else {
            None
        }
    }
}

fn read_usage(usage: &mut Usage, u: &Value) {
    let get = |k: &str| u.get(k).and_then(Value::as_u64);
    usage.input = get("input_tokens").unwrap_or(usage.input);
    usage.cache_write = get("cache_creation_input_tokens").unwrap_or(usage.cache_write);
    usage.cache_read = get("cache_read_input_tokens").unwrap_or(usage.cache_read);
    usage.output = get("output_tokens").unwrap_or(usage.output);
}

/// A rate limit event's windows: each of `unifiedWindows`, and the limiting one it names. A
/// window counts as used up, whether or not its utilization comes with it, only when the event
/// itself refuses requests (its top-level `status`): Claude Code's own schema says a window
/// marked `rejected` alone does not mean requests are refused (another may still let them go).
fn windows(info: &Value) -> Vec<Event> {
    let now = limits::now();
    let refused = info["status"] == "rejected";
    let window = |name: &str, w: &Value| {
        let used = if refused && w["status"] == "rejected" {
            1.0
        } else {
            w["utilization"].as_f64()?
        };
        let resets_in = w["resetsAt"].as_u64().map(|at| at.saturating_sub(now));
        Some(Event::Window {
            name: name.to_string(),
            used: used.clamp(0.0, 1.0) as f32,
            resets_in,
        })
    };
    let mut out: Vec<Event> = info["unifiedWindows"]
        .as_object()
        .into_iter()
        .flatten()
        .filter_map(|(name, w)| window(name, w))
        .collect();
    let named = info["rateLimitType"]
        .as_str()
        .or_else(|| (info["status"] == "rejected").then_some(LIMIT));
    if let Some(name) = named {
        let known = out
            .iter()
            .any(|w| matches!(w, Event::Window { name: n, .. } if n == name));
        if !known {
            out.extend(window(name, info));
        }
    }
    out
}

#[cfg(test)]
mod tests;
