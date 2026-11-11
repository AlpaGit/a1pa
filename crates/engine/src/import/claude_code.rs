//! Claude Code's sessions: `~/.claude/projects/<folder>/<session>.jsonl`, one JSON object a line.
//!
//! The user's words are the user lines' texts and images, and what they typed while Claude
//! worked (queued); Claude's replies are the assistant lines' texts. Never imported: thinking,
//! and what Claude Code writes for itself (meta lines, compaction summaries, slash commands and
//! their output, background tasks' notices, reminders, "[Request interrupted…]", API errors), nor
//! sidechains and subagents' logs (a subagent's report comes back as a tool result). Tool calls
//! and their results only when the user asks for them. The title is the one the user gave
//! (`custom-title`), else Claude Code's (`ai-title`), else an older version's `summary`.

use std::borrow::Cow;

use alpaa_core::Kind;
use serde::Deserialize;
use serde_json::Value;

use super::logs::LineMap;
use super::map::{About, Msg, TITLE_GIVEN, TITLE_MADE, TITLE_SUMMARY, call, date, iso, parts_text};

/// Texts Claude Code adds to a user line that the user never wrote (a `!command` the user typed,
/// `<bash-input>`, is theirs; its output is not).
const NOT_SAID: [&str; 7] = [
    "<command-",
    "<local-command",
    "[Request interrupted",
    "<task-notification",
    "<system-reminder",
    "<bash-stdout",
    "<bash-stderr",
];

fn said(text: &str) -> bool {
    let t = text.trim_start();
    !NOT_SAID.iter().any(|p| t.starts_with(p))
}

/// What every line is read for first, the rest skipped unread (most lines are requests, usage
/// and state, often large).
#[derive(Deserialize)]
struct Head<'a> {
    #[serde(rename = "type", borrow, default)]
    kind: Option<Cow<'a, str>>,
    #[serde(rename = "isMeta", default)]
    meta: Option<bool>,
    #[serde(rename = "isSidechain", default)]
    sidechain: Option<bool>,
    #[serde(rename = "isCompactSummary", default)]
    compact: Option<bool>,
    #[serde(rename = "isApiErrorMessage", default)]
    api_error: Option<bool>,
}

/// A user or assistant line read without its tool steps: a tool's input or output (a file, an
/// image, hundreds of MB at times) is skipped unread.
#[derive(Deserialize)]
struct Light {
    #[serde(default)]
    timestamp: Option<String>,
    #[serde(default)]
    cwd: Option<String>,
    #[serde(default)]
    message: Option<LightMessage>,
}

#[derive(Deserialize)]
struct LightMessage {
    #[serde(default)]
    content: Said,
}

/// A message's texts and images, in order.
#[derive(Default)]
struct Said(Vec<Piece>);

enum Piece {
    Text(String),
    Image,
}

#[derive(Deserialize)]
struct LightBlock {
    #[serde(rename = "type", default)]
    kind: String,
    #[serde(default)]
    text: Option<String>,
}

impl<'de> Deserialize<'de> for Said {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Said, D::Error> {
        struct V;
        impl<'de> serde::de::Visitor<'de> for V {
            type Value = Said;

            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("a message's content")
            }

            fn visit_str<E: serde::de::Error>(self, s: &str) -> Result<Said, E> {
                Ok(Said(vec![Piece::Text(s.to_string())]))
            }

            fn visit_unit<E: serde::de::Error>(self) -> Result<Said, E> {
                Ok(Said::default())
            }

            fn visit_seq<A: serde::de::SeqAccess<'de>>(self, mut seq: A) -> Result<Said, A::Error> {
                let mut out = Vec::new();
                while let Some(b) = seq.next_element::<LightBlock>()? {
                    match (b.kind.as_str(), b.text) {
                        ("text", Some(t)) => out.push(Piece::Text(t)),
                        ("image", _) => out.push(Piece::Image),
                        _ => {}
                    }
                }
                Ok(Said(out))
            }

            fn visit_map<A: serde::de::MapAccess<'de>>(self, mut map: A) -> Result<Said, A::Error> {
                while map
                    .next_entry::<serde::de::IgnoredAny, serde::de::IgnoredAny>()?
                    .is_some()
                {}
                Ok(Said::default())
            }
        }
        d.deserialize_any(V)
    }
}

pub(crate) struct ClaudeCode {
    tools: bool,
    /// The last date seen: a line without one is of it.
    date: i64,
    about: About,
}

impl ClaudeCode {
    pub fn new(tools: bool, date: i64) -> ClaudeCode {
        ClaudeCode {
            tools,
            date,
            about: About::default(),
        }
    }

    fn user(&mut self, content: &Value, out: &mut Vec<Msg>) {
        if let Value::String(s) = content {
            if said(s) {
                out.extend(Msg::new(Kind::User, s.clone(), self.date));
            }
            return;
        }
        let Value::Array(blocks) = content else {
            return;
        };
        let say: Vec<Value> = blocks
            .iter()
            .filter(|b| match b.get("type").and_then(Value::as_str) {
                Some("text") => b.get("text").and_then(Value::as_str).is_some_and(said),
                Some("image") => true,
                _ => false,
            })
            .cloned()
            .collect();
        out.extend(Msg::new(
            Kind::User,
            parts_text(&Value::Array(say)),
            self.date,
        ));
        if self.tools {
            for b in blocks {
                if b.get("type").and_then(Value::as_str) == Some("tool_result") {
                    let text = b.get("content").map(parts_text).unwrap_or_default();
                    out.extend(Msg::new(Kind::Echo, text, self.date));
                }
            }
        }
    }

    /// A line's messages without its tool steps, from its light reading.
    fn light(&mut self, user: bool, said: Said, out: &mut Vec<Msg>) {
        let texts: Vec<String> = said
            .0
            .into_iter()
            .filter_map(|p| match p {
                Piece::Text(t) if !user || self::said(&t) => Some(t),
                Piece::Text(_) => None,
                Piece::Image => Some("[image]".to_string()),
            })
            .filter(|t| !t.is_empty())
            .collect();
        let kind = if user { Kind::User } else { Kind::Ai };
        out.extend(Msg::new(kind, texts.join("\n"), self.date));
    }

    fn assistant(&mut self, content: &Value, out: &mut Vec<Msg>) {
        let blocks = match content {
            Value::String(s) => {
                out.extend(Msg::new(Kind::Ai, s.clone(), self.date));
                return;
            }
            Value::Array(blocks) => blocks,
            _ => return,
        };
        let texts: Vec<&str> = blocks
            .iter()
            .filter(|b| b.get("type").and_then(Value::as_str) == Some("text"))
            .filter_map(|b| b.get("text").and_then(Value::as_str))
            .collect();
        out.extend(Msg::new(Kind::Ai, texts.join("\n"), self.date));
        if self.tools {
            for b in blocks {
                if b.get("type").and_then(Value::as_str) == Some("tool_use") {
                    let name = b.get("name").and_then(Value::as_str).unwrap_or("tool");
                    let input = b.get("input").map(Value::to_string).unwrap_or_default();
                    out.extend(Msg::new(Kind::Tool, call(name, &input), self.date));
                }
            }
        }
    }
}

impl LineMap for ClaudeCode {
    fn line(&mut self, line: &[u8], out: &mut Vec<Msg>) {
        let Ok(head) = serde_json::from_slice::<Head>(line) else {
            return;
        };
        let kind = head.kind.as_deref().unwrap_or("");
        let own = matches!(kind, "user" | "assistant")
            && ![head.meta, head.sidechain, head.compact, head.api_error].contains(&Some(true));
        let wanted = own || matches!(kind, "attachment" | "custom-title" | "ai-title" | "summary");
        if !wanted {
            return;
        }
        if own && !self.tools {
            let Ok(l) = serde_json::from_slice::<Light>(line) else {
                return;
            };
            if let Some(at) = l.timestamp.as_deref().and_then(iso) {
                self.date = at;
            }
            if self.about.cwd.is_none() {
                self.about.cwd = l.cwd;
            }
            let start = out.len();
            let said = l.message.map(|m| m.content).unwrap_or_default();
            self.light(kind == "user", said, out);
            self.about.saw(&out[start..]);
            return;
        }
        let Ok(v) = serde_json::from_slice::<Value>(line) else {
            return;
        };
        let text = |key: &str| v.get(key).and_then(Value::as_str).unwrap_or("");
        match kind {
            "custom-title" => self.about.titled(TITLE_GIVEN, text("customTitle")),
            "ai-title" => self.about.titled(TITLE_MADE, text("aiTitle")),
            "summary" => self.about.titled(TITLE_SUMMARY, text("summary")),
            _ => {}
        }
        if !own && kind != "attachment" {
            return;
        }
        self.date = date(v.get("timestamp"), self.date);
        if self.about.cwd.is_none()
            && let Some(cwd) = v.get("cwd").and_then(Value::as_str)
        {
            self.about.cwd = Some(cwd.to_string());
        }
        let start = out.len();
        match kind {
            "user" => self.user(&v["message"]["content"], out),
            "assistant" => self.assistant(&v["message"]["content"], out),
            // What the user typed while Claude worked (not a task's notice, nor another
            // session's message).
            _ => {
                let a = &v["attachment"];
                let human = a["origin"]["kind"].as_str().is_none_or(|k| k == "human");
                let prompt = a["commandMode"].as_str().is_none_or(|m| m == "prompt");
                if a["type"] == "queued_command"
                    && human
                    && prompt
                    && let Some(p) = a["prompt"].as_str()
                    && said(p)
                {
                    out.extend(Msg::new(Kind::User, p.to_string(), self.date));
                }
            }
        }
        self.about.saw(&out[start..]);
    }

    fn about(&self) -> &About {
        &self.about
    }
}
