//! The exports ChatGPT and Claude email on request: a zip holding `conversations.json` (or that
//! file alone), a list of chats read one at a time, never whole in memory.
//!
//! A ChatGPT chat is a tree (`mapping`): the thread shown is the path from `current_node` up to
//! the root, an edit or a retry leaving its old branch out. Its messages: the user's, ChatGPT's
//! (`recipient` "all"); never its thoughts nor what is hidden from the chat (instructions,
//! memory). With tool steps: what ChatGPT sent a tool (`recipient`), and the tools' answers.
//!
//! A Claude chat is a list (`chat_messages`): the user's say (its texts and its files' names),
//! Claude's; never thinking. With tool steps: Claude's tool calls and their results.

use std::cell::RefCell;
use std::fmt;
use std::io::{BufReader, Read};
use std::path::Path;

use alpaa_core::Kind;
use serde::de::{DeserializeSeed, Deserializer, SeqAccess, Visitor};
use serde_json::Value;

use super::map::{About, Msg, TITLE_GIVEN, call, date, kind_of, parts_text};
use super::{Origin, Problem, zip};

/// One chat of an export.
pub(crate) struct Chat {
    pub origin: Origin,
    /// Its id in the export.
    pub id: String,
    pub about: About,
    pub msgs: Vec<Msg>,
}

/// Reads an export, a chat at a time; `each` answers whether to go on. Answers how many chats
/// it holds, or why it is no export.
pub(crate) fn read(
    path: &Path,
    tools: bool,
    each: &mut dyn FnMut(Chat) -> Result<bool, Problem>,
) -> Result<usize, Problem> {
    let unreadable = |e: std::io::Error| Problem::Unreadable(format!("{}: {e}", path.display()));
    if !zip::is_zip(path) {
        let file = std::fs::File::open(path).map_err(unreadable)?;
        return chats(BufReader::with_capacity(1 << 20, file), tools, each);
    }
    let entries = zip::entries(path).map_err(|_| Problem::NotExport)?;
    // `conversations.json`, at any depth; a large export may split it (`conversations-001.json`).
    let mut lists: Vec<&zip::Entry> = entries
        .iter()
        .filter(|e| {
            let name = e.name.rsplit('/').next().unwrap_or(&e.name);
            name.starts_with("conversations") && name.ends_with(".json")
        })
        .collect();
    lists.sort_by(|a, b| a.name.cmp(&b.name));
    if lists.is_empty() {
        return Err(Problem::NotExport);
    }
    let mut total = 0;
    for entry in lists {
        // serde reads a byte at a time: a buffer keeps the inflater from doing so too.
        let data = BufReader::with_capacity(1 << 20, zip::open(path, entry).map_err(unreadable)?);
        total += chats(data, tools, each)?;
    }
    Ok(total)
}

/// The chats of one list.
fn chats(
    data: impl Read,
    tools: bool,
    each: &mut dyn FnMut(Chat) -> Result<bool, Problem>,
) -> Result<usize, Problem> {
    let failed = RefCell::new(None);
    let stopped = RefCell::new(None);
    let seed = Each {
        tools,
        each,
        failed: &failed,
        stopped: &stopped,
    };
    let mut de = serde_json::Deserializer::from_reader(data);
    let read = seed.deserialize(&mut de);
    if let Some(problem) = failed.into_inner() {
        return Err(problem);
    }
    // Stopped before the list's end: the rest is left unread (the reader says so; it is not a
    // malformed export).
    if let Some(n) = stopped.into_inner() {
        return Ok(n);
    }
    read.map_err(|_| Problem::NotExport)
}

struct Each<'a, 'b> {
    tools: bool,
    each: &'a mut dyn FnMut(Chat) -> Result<bool, Problem>,
    failed: &'b RefCell<Option<Problem>>,
    /// The chats taken before `each` asked to stop.
    stopped: &'b RefCell<Option<usize>>,
}

impl<'de> DeserializeSeed<'de> for Each<'_, '_> {
    type Value = usize;

    fn deserialize<D: Deserializer<'de>>(self, d: D) -> Result<usize, D::Error> {
        d.deserialize_seq(self)
    }
}

impl<'de> Visitor<'de> for Each<'_, '_> {
    type Value = usize;

    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("a list of chats")
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<usize, A::Error> {
        let mut n = 0;
        while let Some(v) = seq.next_element::<Value>()? {
            let chat = match chat(&v, self.tools) {
                Some(c) => c,
                // The first item says whether this is an export at all.
                None if n == 0 => {
                    *self.failed.borrow_mut() = Some(Problem::NotExport);
                    return Err(serde::de::Error::custom("not an export"));
                }
                None => continue,
            };
            n += 1;
            match (self.each)(chat) {
                Ok(true) => {}
                Ok(false) => {
                    *self.stopped.borrow_mut() = Some(n);
                    return Ok(n);
                }
                Err(p) => {
                    *self.failed.borrow_mut() = Some(p);
                    return Err(serde::de::Error::custom("stopped"));
                }
            }
        }
        Ok(n)
    }
}

/// A chat of either app; None if it is neither's.
pub(crate) fn chat(v: &Value, tools: bool) -> Option<Chat> {
    if v.get("mapping").is_some_and(Value::is_object) {
        chatgpt(v, tools)
    } else if v.get("chat_messages").is_some_and(Value::is_array) {
        claude(v, tools)
    } else {
        None
    }
}

fn id_of(v: &Value, keys: &[&str]) -> Option<String> {
    keys.iter()
        .find_map(|k| v.get(*k).and_then(Value::as_str))
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

fn chatgpt(chat: &Value, tools: bool) -> Option<Chat> {
    let mapping = chat["mapping"].as_object()?;
    let id = id_of(chat, &["conversation_id", "id"])?;
    // The thread shown: current_node up to the root (a cycle in a damaged file stops it).
    let mut thread = Vec::new();
    let mut node = chat["current_node"].as_str().and_then(|n| mapping.get(n));
    while let Some(n) = node {
        if thread.len() > mapping.len() {
            break;
        }
        thread.push(n);
        node = n["parent"].as_str().and_then(|p| mapping.get(p));
    }
    thread.reverse();
    if thread.is_empty() {
        // No current node: from the root, the latest child each time.
        let mut node = mapping.values().find(|n| {
            n["parent"]
                .as_str()
                .is_none_or(|p| !mapping.contains_key(p))
        });
        while let Some(n) = node {
            if thread.len() > mapping.len() {
                break;
            }
            thread.push(n);
            node = n["children"]
                .as_array()
                .and_then(|c| c.last())
                .and_then(Value::as_str)
                .and_then(|c| mapping.get(c));
        }
    }
    let mut about = About::default();
    if let Some(t) = chat["title"].as_str() {
        about.titled(TITLE_GIVEN, t);
    }
    let mut at = date(chat.get("create_time"), 0);
    let mut msgs = Vec::new();
    for n in thread {
        let m = &n["message"];
        if m.is_null() {
            continue;
        }
        at = date(m.get("create_time"), at);
        let content = &m["content"];
        let shape = content["content_type"].as_str().unwrap_or("");
        let hidden = m["metadata"]["is_visually_hidden_from_conversation"] == Value::Bool(true);
        if hidden
            || matches!(
                shape,
                "thoughts" | "reasoning_recap" | "user_editable_context" | "model_editable_context"
            )
        {
            continue;
        }
        let recipient = m["recipient"].as_str().unwrap_or("all");
        let kind = match m["author"]["role"].as_str() {
            Some("user") => Kind::User,
            Some("assistant") if recipient == "all" => Kind::Ai,
            Some("assistant") if tools => Kind::Tool,
            Some("tool") if tools => Kind::Echo,
            _ => continue,
        };
        let body = match content.get("parts") {
            Some(parts) => parts_text(parts),
            None => content["text"].as_str().unwrap_or("").to_string(),
        };
        let text = if kind == Kind::Tool {
            call(recipient, &body)
        } else {
            body
        };
        msgs.extend(Msg::new(kind, text, at));
    }
    about.saw(&msgs);
    Some(Chat {
        origin: Origin::ChatGpt,
        id,
        about,
        msgs,
    })
}

fn claude(chat: &Value, tools: bool) -> Option<Chat> {
    let id = id_of(chat, &["uuid", "id"])?;
    let mut about = About::default();
    if let Some(t) = chat["name"].as_str() {
        about.titled(TITLE_GIVEN, t);
    }
    let mut at = date(chat.get("created_at"), 0);
    let mut msgs = Vec::new();
    for m in chat["chat_messages"].as_array().into_iter().flatten() {
        at = date(m.get("created_at"), at);
        let kind = if m["sender"] == "human" {
            Kind::User
        } else {
            Kind::Ai
        };
        let blocks: Vec<Value> = match m["content"].as_array() {
            Some(b) if !b.is_empty() => b.clone(),
            _ => vec![serde_json::json!({ "type": "text", "text": m["text"] })],
        };
        let files = ["attachments", "files"]
            .iter()
            .flat_map(|k| m[*k].as_array().into_iter().flatten())
            .filter_map(|f| f["file_name"].as_str())
            .map(|name| serde_json::json!({ "type": "text", "text": format!("[file {name}]") }));
        let say: Vec<Value> = blocks
            .iter()
            .filter(|b| matches!(kind_of(b), "text" | "image"))
            .cloned()
            .chain(files)
            .collect();
        msgs.extend(Msg::new(kind, parts_text(&Value::Array(say)), at));
        if !tools {
            continue;
        }
        for b in &blocks {
            match kind_of(b) {
                "tool_use" => {
                    let name = b["name"].as_str().unwrap_or("tool");
                    let input = b.get("input").map(Value::to_string).unwrap_or_default();
                    msgs.extend(Msg::new(Kind::Tool, call(name, &input), at));
                }
                "tool_result" => {
                    let text = b.get("content").map(parts_text).unwrap_or_default();
                    msgs.extend(Msg::new(Kind::Echo, text, at));
                }
                _ => {}
            }
        }
    }
    about.saw(&msgs);
    Some(Chat {
        origin: Origin::Claude,
        id,
        about,
        msgs,
    })
}
