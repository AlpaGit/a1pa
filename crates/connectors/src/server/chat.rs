//! OpenAI's Chat Completions, as servers of every kind speak it: streamed, the usage asked for at
//! the end; tool calls built from their pieces; thoughts read from the field a server puts them
//! in (`reasoning_content`, `reasoning`, `reasoning_details`, or thinking chunks in the content)
//! or from a `<think>` block that opens the reply (`think`); an error sent mid-stream classified
//! by its code or its words.
//!
//! Within a call, thoughts go back to the server in the field they came in, as the servers that
//! reason between tool calls require (a model asked again without them is refused or loses its
//! thread); they are never logged (docs/MEMORY.md §2.5) and never reach another call.
//!
//! Only what the standard defines is sent, and only what the model's settings ask for: the most
//! tokens to write when they are known, the effort when one is picked, tools when it takes them,
//! cache marks when its cache is explicit. A stream ends at `[DONE]`, or when the server closes
//! it after a finish reason; a finish reason with the usage it was asked for ends it as well.

use std::sync::Arc;
use std::time::Duration;

use alpaa_core::{Ask, ImageCaps, Kind, ToolSpec, Usage};
use serde_json::{Map, Value, json};

use super::parts::{detail, mark, messages, set_usage};
use super::think::Think;
use super::{CacheStyle, Server};
use crate::agent::wire::{Halt, Item, Live, Step, Use, Wire, parse};
use crate::classify::{self, Class};

/// Marks a request may carry: Anthropic's models (the ones that take marks behind a server)
/// take four.
const MARKS: usize = 4;

pub(crate) struct Chat {
    server: Arc<Server>,
}

impl Chat {
    pub(crate) fn new(server: Arc<Server>) -> Chat {
        Chat { server }
    }
}

/// A tool call as its pieces come.
#[derive(Default)]
struct Call {
    id: String,
    name: String,
    args: String,
    /// What else the server wrote on it (a thought's signature some servers hang on the call):
    /// sent back as it came, or the server refuses the next request.
    extra: Map<String, Value>,
}

/// A stream read so far.
#[derive(Default)]
pub(crate) struct State {
    text: String,
    /// The thoughts as they came, and the field they came in (sent back in it).
    thought: String,
    thought_field: Option<&'static str>,
    /// Structured thoughts (`reasoning_details`), their pieces joined by index.
    details: Vec<Value>,
    think: Think,
    /// What `think` holds back while it cannot tell (reused for the whole stream).
    held: String,
    calls: Vec<Call>,
    finish: Option<String>,
    error: Option<Value>,
    usage: Usage,
    /// The usage was asked for (`stream_options`) and has come.
    told: bool,
}

impl Chat {
    fn thought(st: &mut State, live: &mut Live, field: &'static str, piece: &str) {
        live.thought(piece);
        st.thought.push_str(piece);
        st.thought_field.get_or_insert(field);
    }

    fn text(st: &mut State, live: &mut Live, piece: &str) {
        let split = st.think.push(&mut st.held, piece);
        Self::shown(st, live, split);
    }

    fn shown(st: &mut State, live: &mut Live, split: super::think::Split) {
        if !split.thought.is_empty() {
            live.thought(&split.thought);
        }
        if !split.text.is_empty() {
            st.text.push_str(&split.text);
            live.text(&split.text);
        }
    }

    fn call(st: &mut State, live: &mut Live, tc: &Value) {
        let id = tc["id"].as_str().filter(|id| !id.is_empty());
        // A server that numbers no call starts a new one with each new id.
        // An index past the calls so far starts the next one, whatever its number (a server's
        // number never sizes the list).
        let at = match tc["index"].as_u64() {
            Some(i) => (i as usize).min(st.calls.len()),
            None => match (id, st.calls.last()) {
                (Some(id), Some(last)) if last.id != id => st.calls.len(),
                (_, Some(_)) => st.calls.len() - 1,
                (_, None) => 0,
            },
        };
        if st.calls.len() <= at {
            st.calls.resize_with(at + 1, Call::default);
        }
        let call = &mut st.calls[at];
        // Owned: the call outlives the event its pieces come in (its id, its name, the fields
        // the server wants back, a thought's signature).
        if let Some(id) = id {
            call.id = id.to_string();
        }
        if let Some(fields) = tc.as_object() {
            for (k, v) in fields {
                if !matches!(k.as_str(), "index" | "id" | "type" | "function") && !v.is_null() {
                    call.extra.insert(k.clone(), v.clone());
                }
            }
        }
        let f = &tc["function"];
        if call.name.is_empty()
            && let Some(name) = f["name"].as_str().filter(|n| !n.is_empty())
        {
            call.name = name.to_string();
            // Shown at once, a space before its input (one short line per call).
            live.tool(&format!("{name} "), true);
        }
        match &f["arguments"] {
            Value::String(piece) => {
                call.args.push_str(piece);
                live.tool(piece, false);
            }
            Value::Null => {}
            // A server that sends the input whole, as JSON.
            whole => {
                // Owned: the input as text, shown and kept for the call (once per call).
                let text = whole.to_string();
                live.tool(&text, false);
                call.args.push_str(&text);
            }
        }
    }

    /// A server's error, by its code (an HTTP status, for those that give one) or its words; one
    /// that says nothing known may pass, so a summary is never cut for what may be an outage
    /// (docs/MEMORY.md §4.4). Its words as it wrote them: its message, the error itself when it
    /// is text, else the error as JSON.
    fn error(err: &Value) -> (Halt, String) {
        let raw;
        let message = match err["message"].as_str().or(err.as_str()) {
            Some(m) => m,
            None => {
                // Owned: an error with no text of its own is shown as the server sent it.
                raw = err.to_string();
                raw.as_str()
            }
        };
        let class = match err["code"].as_u64().filter(|c| (400..600).contains(c)) {
            // Copied: the HTTP classifier reads a body, as the server would have sent it.
            Some(code) => classify::http(code as u16, None, &json!({"error": err}).to_string()).0,
            None => classify::words(message).unwrap_or(Class::Busy),
        };
        let halt = match class {
            Class::Auth => Halt::Auth,
            Class::Limit => Halt::Limit,
            Class::Credit => Halt::Credit,
            Class::Reject => Halt::Reject,
            Class::Busy | Class::Down | Class::Unknown => Halt::Busy,
        };
        (halt, classify::mask(message))
    }
}

impl Wire for Chat {
    type State = State;

    const IDLE: Duration = super::IDLE;
    const TTL: Duration = super::UNKNOWN_TTL;
    const PATH: &'static str = "/chat/completions";
    /// None of its own: a server's settings always give one.
    const BASE: &'static str = "";

    fn idle(&self) -> Duration {
        self.server.idle
    }

    fn needs_key(&self) -> bool {
        false
    }

    fn repair(&self, model: &str, why: &str) -> bool {
        self.server.repair(model, why)
    }

    fn headers(&self, key: &str, _ask: &Ask) -> Vec<(&'static str, String)> {
        // Owned: the request takes its headers' values (two at most).
        let mut out = Vec::with_capacity(2);
        if !key.is_empty() && !self.server.replaces("authorization") {
            out.push(("authorization", format!("Bearer {key}")));
        }
        if !self.server.replaces("content-type") {
            out.push(("content-type", "application/json".to_string()));
        }
        out
    }

    fn extra(&self) -> &[(String, String)] {
        &self.server.headers
    }

    fn body(
        &self,
        ask: &Ask,
        items: &[Item],
        tools: &[ToolSpec],
        _max: u64,
    ) -> Result<Value, String> {
        let speed = self
            .server
            .speed(&ask.pick.model, ask.pick.speed.as_deref());
        let model = self.server.model(&ask.pick.model);
        let explicit = model.cache == CacheStyle::Explicit;
        let system = if explicit {
            json!({"role": "system", "content": [{"type": "text", "text": &*ask.system, "cache_control": mark()}]})
        } else {
            json!({"role": "system", "content": &*ask.system})
        };
        let marked: usize = items
            .iter()
            .map(|i| match i {
                Item::User { parts, .. } => parts.iter().filter(|p| p.mark).count(),
                _ => 0,
            })
            .sum();
        let mut skip = marked.saturating_sub(MARKS - 1);
        let mut all = vec![system];
        for item in items {
            messages(item, explicit, &mut skip, &mut all);
        }
        let mut body = Map::new();
        body.insert("model".into(), json!(ask.pick.model));
        body.insert("stream".into(), json!(true));
        if self.server.usage_option() {
            body.insert("stream_options".into(), json!({"include_usage": true}));
        }
        body.insert("messages".into(), Value::Array(all));
        if model.tools && !tools.is_empty() {
            // Copied: each tool's definition into the request (the tools stay fixed).
            let defs: Vec<Value> = tools
                .iter()
                .map(|t| json!({"type": "function", "function": {"name": t.name, "description": t.description, "parameters": t.schema}}))
                .collect();
            body.insert("tools".into(), Value::Array(defs));
        }
        // Not when it fills the whole window: a server that holds prompt and output to the window
        // would refuse it once the prompt grows; the server's own default, and the continuation
        // of a cut reply, serve better then.
        if let Some(max) = model
            .max_output
            .filter(|&max| model.context.is_none_or(|c| max < c))
        {
            body.insert("max_tokens".into(), json!(max));
        }
        if let Some(effort) = &ask.pick.effort {
            body.insert("reasoning_effort".into(), json!(effort));
        }
        // A speed the model was declared with, in the field OpenAI's dialect gives it.
        if let Some(speed) = speed {
            body.insert("service_tier".into(), json!(speed));
        }
        Ok(Value::Object(body))
    }

    fn start(&self, _ask: &Ask) -> State {
        State::default()
    }

    fn read(&self, st: &mut State, ev: &Value, live: &mut Live) -> bool {
        if ev["error"].is_object() || ev["error"].is_string() {
            // Owned: the error outlives this event, until the step is read.
            st.error = Some(ev["error"].clone());
            return true;
        }
        if ev["usage"].is_object() {
            set_usage(&mut st.usage, &ev["usage"]);
            st.told = true;
        }
        for choice in ev["choices"]
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or_default()
        {
            let delta = &choice["delta"];
            // The first field that holds it: a server that writes both (a name being renamed)
            // means one thought.
            if let Some((field, thought)) = ["reasoning_content", "reasoning"]
                .into_iter()
                .find_map(|f| delta[f].as_str().filter(|t| !t.is_empty()).map(|t| (f, t)))
            {
                Self::thought(st, live, field, thought);
            }
            for piece in delta["reasoning_details"]
                .as_array()
                .map(Vec::as_slice)
                .unwrap_or_default()
            {
                detail(&mut st.details, piece);
            }
            match &delta["content"] {
                Value::String(piece) if !piece.is_empty() => Self::text(st, live, piece),
                // Chunks: thinking (shown, not sent back: the server takes the reply alone) and
                // text.
                Value::Array(chunks) => {
                    for c in chunks {
                        match c["type"].as_str() {
                            Some("thinking") => {
                                let parts = c["thinking"]
                                    .as_array()
                                    .map(Vec::as_slice)
                                    .unwrap_or_default();
                                for t in parts.iter().filter_map(|t| t["text"].as_str()) {
                                    live.thought(t);
                                }
                            }
                            Some("text") => {
                                if let Some(t) = c["text"].as_str().filter(|t| !t.is_empty()) {
                                    Self::text(st, live, t);
                                }
                            }
                            _ => {}
                        }
                    }
                }
                _ => {}
            }
            for tc in delta["tool_calls"]
                .as_array()
                .map(Vec::as_slice)
                .unwrap_or_default()
            {
                Self::call(st, live, tc);
            }
            if let Some(finish) = choice["finish_reason"].as_str() {
                // Owned: read once the stream ends (one short word).
                st.finish = Some(finish.to_string());
            }
        }
        // Without the usage, the stream goes on to its end: a server may still send it.
        st.finish.is_some() && st.told
    }

    /// `[DONE]` ends a response whatever came before it; a stream closed without it, only after
    /// a finish reason.
    fn ended(&self, st: &State, sentinel: bool) -> bool {
        sentinel || st.finish.is_some()
    }

    fn begun(&self, ev: &Value) -> bool {
        ev["choices"].is_array()
    }

    fn step(&self, st: &mut State) -> Step {
        let rest = st.think.finish(&mut st.held);
        st.text.push_str(&rest.text);
        if let Some(err) = st.error.take() {
            let (halt, why) = Self::error(&err);
            return Step::answered(Vec::new(), Vec::new(), Vec::new()).halted(halt, why);
        }
        // One pass over the calls, each moved into what is run and what goes back: the use owns
        // the name and id the loop logs and answers; the wired call, the JSON the server reads.
        let mut uses: Vec<Use> = Vec::with_capacity(st.calls.len());
        let mut wired: Vec<Value> = Vec::with_capacity(st.calls.len());
        for (i, c) in std::mem::take(&mut st.calls).into_iter().enumerate() {
            // An empty input is an empty object (two bytes, only then).
            let args = if c.args.trim().is_empty() {
                "{}".to_string()
            } else {
                c.args
            };
            // A server that gives a call no id: one of ours, sent back with its result.
            let id = if c.id.is_empty() {
                format!("call_{i}")
            } else {
                c.id
            };
            // Copied into the JSON the server reads back; the use then takes the strings.
            let mut call = json!({"id": id, "type": "function", "function": {"name": c.name, "arguments": args}});
            for (k, v) in c.extra {
                call[k] = v;
            }
            wired.push(call);
            uses.push(Use {
                input: parse(&args),
                // The call as the conversation shows it.
                text: format!("{} {args}", c.name),
                id,
                name: c.name,
            });
        }
        let text = std::mem::take(&mut st.text);
        // A message of tool calls alone has no content, as the standard writes it.
        let content = if text.is_empty() && !uses.is_empty() {
            Value::Null
        } else {
            json!(text)
        };
        let mut message = json!({"role": "assistant", "content": content});
        if let Some(field) = st.thought_field.take()
            && !st.thought.is_empty()
        {
            message[field] = json!(std::mem::take(&mut st.thought));
        }
        if !st.details.is_empty() {
            message["reasoning_details"] = Value::Array(std::mem::take(&mut st.details));
        }
        if !wired.is_empty() {
            message["tool_calls"] = Value::Array(wired);
        }
        let entries = if text.trim().is_empty() {
            Vec::new()
        } else {
            // Owned: the reply goes into the log, its blank edges left out.
            vec![(Kind::Agent, text.trim().to_string())]
        };
        let step = Step::answered(vec![message], uses, entries);
        match st.finish.as_deref() {
            Some("length") => step.halted(Halt::Cut, "stopped: length"),
            Some("content_filter") => step.halted(Halt::Fail, "refused: content_filter"),
            _ => step,
        }
    }

    fn usage(&self, st: &State) -> Usage {
        st.usage
    }

    fn images(&self, _model: &str) -> ImageCaps {
        ImageCaps::ANY
    }

    fn said(&self, text: &str) -> Option<Vec<Value>> {
        Some(vec![json!({"role": "assistant", "content": text})])
    }
}
