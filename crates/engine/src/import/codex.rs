//! Codex's sessions: `~/.codex/sessions/YYYY/MM/DD/rollout-<date>-<id>.jsonl`, and the archived
//! ones (`~/.codex/archived_sessions`, zstd-compressed or not). Each line is an event; the
//! conversation is in its `response_item`s (older logs write the items bare).
//!
//! The user's words are the user messages' texts and images, but for what Codex adds to them
//! (its environment, instructions: a text starting with a tag, or AGENTS.md); Codex's replies are
//! the assistant messages' texts. Never imported: reasoning, developer and system messages, and
//! the sessions of Codex's own subagents. Tool calls and their results only when the user asks
//! for them. The title is the thread's name in `~/.codex/session_index.jsonl`.

use std::borrow::Cow;
use std::collections::HashMap;
use std::io::BufRead;
use std::path::Path;

use alpaa_core::Kind;
use serde::Deserialize;
use serde_json::Value;

use super::logs::LineMap;
use super::map::{About, Msg, TITLE_MADE, call, date, parts_text};

#[derive(Deserialize)]
struct Head<'a> {
    #[serde(rename = "type", borrow, default)]
    kind: Option<Cow<'a, str>>,
    #[serde(borrow, default)]
    payload: Option<PayloadHead<'a>>,
}

#[derive(Deserialize)]
struct PayloadHead<'a> {
    #[serde(rename = "type", borrow, default)]
    kind: Option<Cow<'a, str>>,
}

/// Items of the conversation, as a payload's type or a bare line's.
const ITEMS: [&str; 7] = [
    "message",
    "function_call",
    "custom_tool_call",
    "local_shell_call",
    "function_call_output",
    "custom_tool_call_output",
    "session_meta",
];

/// Codex's own tags whose content is the user's words all the same: their answer to a question
/// Codex asked.
const SAID: [&str; 1] = ["send_user_message_question_reply"];

/// What Codex puts in a user message that the user never wrote: its environment, its context,
/// its instructions (`<environment_context>`, `<codex_internal_context>`…), AGENTS.md. Codex names
/// its tags in snake case; HTML's never hold an underscore, so a user's `<div>` stays theirs.
fn injected(text: &str) -> bool {
    let t = text.trim_start();
    if t.starts_with("# AGENTS.md") {
        return true;
    }
    let Some(rest) = t.strip_prefix('<') else {
        return false;
    };
    let name: String = rest
        .chars()
        .take_while(|c| c.is_ascii_lowercase() || *c == '_')
        .collect();
    name.contains('_')
        && !SAID.contains(&name.as_str())
        && matches!(rest[name.len()..].chars().next(), Some(' ' | '>'))
}

pub(crate) struct Codex {
    tools: bool,
    date: i64,
    about: About,
}

impl Codex {
    /// `name`: the thread's, if Codex gave it one.
    pub fn new(tools: bool, date: i64, name: Option<&str>) -> Codex {
        let mut about = About::default();
        if let Some(name) = name {
            about.titled(TITLE_MADE, name);
        }
        Codex { tools, date, about }
    }

    fn item(&mut self, p: &Value, out: &mut Vec<Msg>) {
        let text = |v: &Value| v.as_str().unwrap_or("").to_string();
        let (kind, body) = match p["type"].as_str().unwrap_or("") {
            "session_meta" => {
                let source = &p["source"];
                if source.get("subagent").is_some() || source.get("internal").is_some() {
                    self.about.foreign = true;
                }
                if let Some(cwd) = p["cwd"].as_str() {
                    self.about.cwd = Some(cwd.to_string());
                }
                return;
            }
            "message" => {
                let kind = match p["role"].as_str() {
                    Some("user") => Kind::User,
                    Some("assistant") => Kind::Ai,
                    _ => return,
                };
                let parts: Vec<Value> = p["content"]
                    .as_array()
                    .map(|c| {
                        c.iter()
                            .filter(|part| !part["text"].as_str().is_some_and(injected))
                            .cloned()
                            .collect()
                    })
                    .unwrap_or_default();
                (kind, parts_text(&Value::Array(parts)))
            }
            _ if !self.tools => return,
            "function_call" => (
                Kind::Tool,
                call(p["name"].as_str().unwrap_or("tool"), &text(&p["arguments"])),
            ),
            "custom_tool_call" => {
                let input = serde_json::json!({ "input": p["input"] }).to_string();
                (
                    Kind::Tool,
                    call(p["name"].as_str().unwrap_or("tool"), &input),
                )
            }
            "local_shell_call" => {
                let input = serde_json::json!({ "command": p["action"]["command"] }).to_string();
                (Kind::Tool, call("shell", &input))
            }
            "function_call_output" | "custom_tool_call_output" => {
                let output = &p["output"];
                // An output is a text, parts, or (older logs) an object holding its text.
                let body = match output.get("content") {
                    Some(c) => parts_text(c),
                    None => parts_text(output),
                };
                (Kind::Echo, body)
            }
            _ => return,
        };
        out.extend(Msg::new(kind, body, self.date));
    }
}

impl LineMap for Codex {
    fn line(&mut self, line: &[u8], out: &mut Vec<Msg>) {
        if self.about.foreign {
            return;
        }
        let Ok(head) = serde_json::from_slice::<Head>(line) else {
            return;
        };
        let (wrapped, kind) = match (&head.kind, &head.payload) {
            (Some(k), Some(p)) if k == "response_item" || k == "session_meta" => {
                (true, p.kind.as_deref().unwrap_or(k))
            }
            (Some(k), None) => (false, k.as_ref()),
            _ => return,
        };
        // Without tool steps, a call or an output (often large) is not even read.
        let tool = !matches!(kind, "message" | "session_meta");
        if !ITEMS.contains(&kind) || (tool && !self.tools) {
            return;
        }
        let Ok(mut v) = serde_json::from_slice::<Value>(line) else {
            return;
        };
        self.date = date(v.get("timestamp"), self.date);
        let mut item = if wrapped { v["payload"].take() } else { v };
        if kind == "session_meta" {
            item["type"] = Value::from("session_meta");
        }
        let start = out.len();
        self.item(&item, out);
        self.about.saw(&out[start..]);
    }

    fn about(&self) -> &About {
        &self.about
    }
}

/// The session's id in a rollout's file name (`rollout-<date>-<id>.jsonl`, `.jsonl.zst`).
pub(crate) fn session_id(path: &Path) -> Option<String> {
    let name = path.file_name()?.to_str()?;
    let stem = name
        .strip_suffix(".jsonl.zst")
        .or_else(|| name.strip_suffix(".jsonl"))?;
    let id = stem.get(stem.len().checked_sub(36)?..)?;
    (stem.starts_with("rollout-") && id.chars().all(|c| c.is_ascii_hexdigit() || c == '-'))
        .then(|| id.to_string())
}

/// The threads' names Codex keeps (`session_index.jsonl`): the last one written wins.
pub(crate) fn names(home: &Path) -> HashMap<String, String> {
    let mut out = HashMap::new();
    let Ok(file) = std::fs::File::open(home.join("session_index.jsonl")) else {
        return out;
    };
    for line in std::io::BufReader::new(file).lines().map_while(Result::ok) {
        let Ok(v) = serde_json::from_str::<Value>(&line) else {
            continue;
        };
        if let (Some(id), Some(name)) = (v["id"].as_str(), v["thread_name"].as_str()) {
            out.insert(id.to_string(), name.to_string());
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_codex_adds_is_not_the_users() {
        assert!(injected("<environment_context>\n  <cwd>C:\\</cwd>"));
        assert!(injected("<user_instructions> be brief"));
        assert!(injected("# AGENTS.md instructions for D:\\x"));
        assert!(!injected("fix the <div> please"));
        assert!(!injected("<3 thanks"));
        assert!(!injected("<Div>"));
        assert!(!injected("<div class=\"card\"> center this"));
        assert!(injected("<codex_internal_context source=\"x\">"));
        assert!(!injected(
            "<send_user_message_question_reply>\n[{\"answer\":\"x\"}]"
        ));
        assert_eq!(
            session_id(Path::new(
                "rollout-2026-10-30T00-05-05-01a189e8-eba9-7f93-8ca1-6b6b289f7b30.jsonl"
            ))
            .as_deref(),
            Some("01a189e8-eba9-7f93-8ca1-6b6b289f7b30")
        );
        assert!(
            session_id(Path::new(
                "rollout-2026-04-05T15-06-55-019d5dc0-e33e-7911-a0d4-02620a2604ae.jsonl.zst"
            ))
            .is_some()
        );
        assert_eq!(session_id(Path::new("notes.jsonl")), None);
    }
}
