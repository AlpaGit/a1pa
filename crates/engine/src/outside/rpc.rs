//! The MCP protocol on stdio: one JSON-RPC message a line each way, answered in order. The
//! tools speak to the engine through the front end (`Front`): its list as last known, a read
//! asked of the engine that runs, a message sent as any front end sends one. Started by a CLI
//! that a1pa runs for a turn, the server has no front end and offers no tool.

use std::io::{self, BufRead, Write};
use std::time::{Duration, Instant};

use parking_lot::{Condvar, Mutex};
use serde_json::{Value, json};

use super::Read;
use crate::conversations::Meta;
use crate::host::{Command, Front, LinkState};
use crate::search::fold;

/// The longest line read: a message sent with a long text, a paste of a log.
const LINE_MAX: usize = 64 << 20;
/// How long a read waits for the engine: a long conversation opens in well under that.
const READ_WAIT: Duration = Duration::from_secs(30);
/// How long a tool waits for the engine to be reached: a client links in milliseconds, a
/// handover to a window that starts takes a second or two. Under test, no a1pa is coming.
const LINK_WAIT: Duration = if cfg!(test) {
    Duration::from_millis(100)
} else {
    Duration::from_secs(10)
};
/// Conversations listed when the agent names no number, and at most.
const LISTED: usize = 20;
const LISTED_MAX: usize = 200;
/// The protocol's versions this server speaks, the latest last: the tools answer the same in
/// each.
const VERSIONS: [&str; 4] = ["2024-11-05", "2025-03-26", "2025-06-18", "2025-11-25"];

pub(crate) const LIST: &str = "list_conversations";
pub(crate) const READ: &str = "read_conversation";
pub(crate) const SEND: &str = "send_message";

/// Where the front end stands, as its events tell it: a tool waits until an engine is reached.
#[derive(Default)]
pub(crate) struct Linked {
    state: Mutex<Option<LinkState>>,
    changed: Condvar,
}

impl Linked {
    pub(crate) fn now(&self, state: LinkState) {
        *self.state.lock() = Some(state);
        self.changed.notify_all();
    }

    /// None once an engine is reached (`LINK_WAIT` at most), else why not, for the agent.
    fn reached(&self) -> Option<String> {
        let end = Instant::now() + LINK_WAIT;
        let mut state = self.state.lock();
        loop {
            match &*state {
                Some(LinkState::Hosting | LinkState::Connected | LinkState::CaughtUp { .. }) => {
                    return None;
                }
                Some(LinkState::OtherBuild { theirs }) => {
                    // Allocated: the tool's short answer.
                    return Some(format!(
                        "The a1pa running on this computer is another version ({theirs}): its conversations are reachable once it restarts on this one."
                    ));
                }
                Some(LinkState::Moved) => {
                    // Allocated: the tool's short answer.
                    return Some(
                        "a1pa's conversations moved to Paseo on this computer: ask Paseo's own tools."
                            .into(),
                    );
                }
                None => {}
            }
            if self.changed.wait_until(&mut state, end).timed_out() {
                return Some(
                    "a1pa is not open on this computer: its conversations are reachable while the user has it open."
                        .into(),
                );
            }
        }
    }
}

/// The engine the tools speak to, and where its link stands; none for a server that offers no
/// tool.
type Tools<'a> = Option<(&'a Front, &'a Linked)>;

/// Answers the messages read from `r` on `w`, until `r` ends.
pub(crate) fn serve(mut r: impl BufRead, mut w: impl Write, tools: Tools<'_>) -> io::Result<()> {
    while let Some(line) = crate::host::wire::read_line(&mut r, LINE_MAX)? {
        if line.iter().all(u8::is_ascii_whitespace) {
            continue;
        }
        let answer = match serde_json::from_slice::<Value>(&line) {
            Ok(Value::Array(batch)) if !batch.is_empty() => {
                // Allocated: a batch's answers, one per request in it.
                let out: Vec<Value> = batch.into_iter().filter_map(|m| one(tools, m)).collect();
                (!out.is_empty()).then_some(Value::Array(out))
            }
            Ok(msg) => one(tools, msg),
            Err(_) => Some(error(Value::Null, -32700, "Parse error")),
        };
        if let Some(answer) = answer {
            // Allocated: the answer's line, written at once.
            let mut out = serde_json::to_vec(&answer).map_err(io::Error::other)?;
            out.push(b'\n');
            w.write_all(&out)?;
            w.flush()?;
        }
    }
    Ok(())
}

fn error(id: Value, code: i64, message: &str) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } })
}

/// A request's answer; None for a notification, or a client's answer (this server asks
/// nothing).
fn one(tools: Tools<'_>, mut msg: Value) -> Option<Value> {
    let Some(obj) = msg.as_object_mut() else {
        return Some(error(Value::Null, -32600, "Invalid Request"));
    };
    // Taken: the request is read once, its id goes into the answer.
    let id = obj.remove("id");
    let Some(method) = obj.get("method").and_then(Value::as_str) else {
        return match id {
            Some(_) if obj.contains_key("result") || obj.contains_key("error") => None,
            id => Some(error(id.unwrap_or(Value::Null), -32600, "Invalid Request")),
        };
    };
    let id = id?;
    let params = obj.get("params").unwrap_or(&Value::Null);
    let result = match method {
        "initialize" => {
            let asked = params.get("protocolVersion").and_then(Value::as_str);
            let version = asked
                .filter(|v| VERSIONS.contains(v))
                .unwrap_or(VERSIONS[VERSIONS.len() - 1]);
            json!({
                "protocolVersion": version,
                "capabilities": { "tools": { "listChanged": false } },
                "serverInfo": { "name": super::OUTSIDE, "version": env!("CARGO_PKG_VERSION") },
                "instructions": "The user's conversations in a1pa, their AI chat app: list them, read one word for word, or send one a message as the user's own words.",
            })
        }
        "ping" => json!({}),
        "tools/list" => json!({ "tools": if tools.is_some() { specs() } else { json!([]) } }),
        "tools/call" => {
            let args = params.get("arguments").unwrap_or(&Value::Null);
            let name = params.get("name").and_then(Value::as_str);
            let (text, failed) = match (tools, name) {
                (Some(tools), Some(LIST)) => engine(tools, |front| (list(front, args), false)),
                (Some(tools), Some(READ)) => engine(tools, |front| read(front, args)),
                (Some(tools), Some(SEND)) => engine(tools, |front| send(front, args)),
                _ => {
                    // Allocated: the error's words, naming what was asked.
                    let what = format!("Unknown tool: {}", name.unwrap_or("(none)"));
                    return Some(error(id, -32602, &what));
                }
            };
            json!({ "content": [{ "type": "text", "text": text }], "isError": failed })
        }
        _ => return Some(error(id, -32601, "Method not found")),
    };
    Some(json!({ "jsonrpc": "2.0", "id": id, "result": result }))
}

/// A tool's answer once an engine is reached; else why it is not, as a failed call.
fn engine(
    (front, linked): (&Front, &Linked),
    tool: impl FnOnce(&Front) -> (String, bool),
) -> (String, bool) {
    match linked.reached() {
        None => tool(front),
        Some(why) => (why, true),
    }
}

/// The tools, as `tools/list` gives them: built when asked, once or twice a session.
fn specs() -> Value {
    json!([
        {
            "name": LIST,
            "description": "List the user's a1pa conversations, the most recently active first: each one's id, title, last activity, the conversation it branches from if it does, and folders. With query, those whose title holds every word of it.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "query": { "type": "string" },
                    "limit": { "type": "integer", "description": "How many, 20 if not given." }
                }
            },
            "annotations": { "readOnlyHint": true, "openWorldHint": false }
        },
        {
            "name": READ,
            "description": "Read an a1pa conversation word for word, a page at a time: its latest messages, or with from, the messages from that one on (0 for its start). A line is id|kind: text, the kind one of user (the user's words), a1pa (its agent's replies), tool and echo (tool calls and results), work (a report), ai (an imported chat's AI), note.",
            "inputSchema": {
                "type": "object",
                "properties": { "id": { "type": "string" }, "from": { "type": "integer" } },
                "required": ["id"]
            },
            "annotations": { "readOnlyHint": true, "openWorldHint": false }
        },
        {
            "name": SEND,
            "description": "Send a message to an a1pa conversation, as the user's own words: a1pa logs it and its agent answers there, as to a message typed in a1pa (after a turn at work, if one is). Without id, a new conversation starts with it. Read the answer later with read_conversation.",
            "inputSchema": {
                "type": "object",
                "properties": { "id": { "type": "string" }, "text": { "type": "string" } },
                "required": ["text"]
            },
            "annotations": {
                "readOnlyHint": false,
                "destructiveHint": false,
                "idempotentHint": false,
                "openWorldHint": false
            }
        }
    ])
}

/// The conversations as the engine knows them, the most recent first: one line each.
fn list(front: &Front, args: &Value) -> String {
    // Allocated: the words asked, folded once a call.
    let words = crate::picks::filter_words(args.get("query").and_then(Value::as_str).unwrap_or(""));
    let limit = args
        .get("limit")
        .and_then(Value::as_u64)
        .map_or(LISTED, |n| (n as usize).clamp(1, LISTED_MAX));
    // Allocated: the list as last known, copied out of the front end's lock.
    let mut found: Vec<Meta> = front
        .known_conversations()
        .into_iter()
        .filter(|m| m.trashed.is_none())
        .filter(|m| {
            // Allocated: each title folded to be matched, once a call, only when words are asked.
            words.is_empty() || {
                let title = fold(&m.title);
                words.iter().all(|w| title.contains(w.as_str()))
            }
        })
        .collect();
    found.sort_by_key(|m| std::cmp::Reverse(m.updated));
    if found.is_empty() {
        return "No conversation found.".into();
    }
    // Allocated: the answer, a line per conversation.
    let mut out = String::new();
    for m in found.iter().take(limit) {
        row(m, &mut out);
        out.push('\n');
    }
    if found.len() > limit {
        // Allocated: the count's few words.
        out.push_str(&format!(
            "[{} more; a query finds them]",
            found.len() - limit
        ));
    }
    out
}

/// A conversation as the list says it: `id | title | last activity`, then the conversation it
/// branches from and its folders when it has them.
fn row(m: &Meta, out: &mut String) {
    use std::fmt::Write as _;
    let title = match m.title.trim() {
        "" => "(untitled)",
        t => t,
    };
    let _ = write!(out, "{} | {title}", m.id);
    if let Some(t) = chrono::DateTime::from_timestamp_millis(m.updated) {
        let _ = write!(
            out,
            " | {}",
            t.with_timezone(&chrono::Local).format("%Y-%m-%d %H:%M")
        );
    }
    if let Some(p) = &m.parent {
        let _ = write!(out, " | branch of {} at message {}", p.id, p.at);
    }
    for (i, f) in m.folders.iter().enumerate() {
        let head = if i == 0 { " | folders: " } else { "; " };
        let _ = write!(out, "{head}{}", f.display());
    }
}

/// A conversation read (`read::page`), asked of the engine that runs.
fn read(front: &Front, args: &Value) -> (String, bool) {
    let Some(id) = args.get("id").and_then(Value::as_str) else {
        return (
            "Give the conversation's id (list_conversations lists them).".into(),
            true,
        );
    };
    let from = args.get("from").and_then(Value::as_u64);
    // Copied: the command owns its id.
    let command = Command::read_conversation {
        id: id.to_string(),
        from,
    };
    match front.ask_within::<Option<Read>>(command, READ_WAIT) {
        Some(Some(Read::Page(page))) => (page, false),
        Some(Some(Read::NotNow)) => (
            "a1pa could not open this conversation now: ask again in a moment.".into(),
            true,
        ),
        // Allocated: the tool's short answer, naming what was asked.
        Some(None) => (
            format!("No conversation {id} (list_conversations lists them)."),
            true,
        ),
        None => ("a1pa did not answer in time: ask again.".into(), true),
    }
}

/// A message sent to a conversation (a new one without an id), as the user's own words; the
/// draft typed there stays as it is.
fn send(front: &Front, args: &Value) -> (String, bool) {
    let text = args.get("text").and_then(Value::as_str).unwrap_or("");
    if text.trim().is_empty() {
        return ("Give the message's text.".into(), true);
    }
    let (id, title) = match args.get("id").and_then(Value::as_str) {
        Some(id) => {
            // Allocated: the list as last known, copied out of the front end's lock; the one
            // asked for is moved out of it.
            let known = front.known_conversations();
            let Some(m) = known
                .into_iter()
                .find(|m| m.id == id && m.trashed.is_none())
            else {
                // Allocated: the tool's short answer, naming what was asked.
                return (
                    format!("No conversation {id} (list_conversations lists them)."),
                    true,
                );
            };
            (m.id, m.title)
        }
        None => match front.create() {
            Some(m) => (m.id, String::new()),
            None => {
                return (
                    "a1pa could not start a conversation: ask again.".into(),
                    true,
                );
            }
        },
    };
    // Copied: the command owns its id and the message.
    front.send_outside(id.clone(), text.to_string());
    // Allocated: the answer's words, once a call.
    let named = match title.trim() {
        "" => String::new(),
        t => format!(" \"{t}\""),
    };
    (
        format!(
            "Sent to the conversation{named} ({id}): a1pa logs it as the user's message and answers there. Read the answer with read_conversation."
        ),
        false,
    )
}
