//! What every source maps to: messages with a kind and a date, what is known of their
//! conversation, and the pages the memory logs them in.

use alpaa_core::Kind;
use alpaa_memory::store::MsgRecord;
use alpaa_memory::text::{clip_output, pages};
use serde_json::Value;

use super::Origin;

/// A message read from a source, before its pages.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Msg {
    pub kind: Kind,
    pub text: String,
    /// Milliseconds since the Unix epoch.
    pub date: i64,
}

impl Msg {
    /// None for a text with nothing in it: no empty message is logged.
    pub fn new(kind: Kind, text: String, date: i64) -> Option<Msg> {
        if text.trim().is_empty() {
            return None;
        }
        // A tool's output keeps its head and tail (docs/MEMORY.md §2.5); nothing else is cut.
        let text = if kind == Kind::Echo {
            clip_output(&text)
        } else {
            text
        };
        Some(Msg { kind, text, date })
    }

    /// Its pages as the memory logs them: `CAP` characters each, cut after a newline
    /// (docs/MEMORY.md §2.5), all but the last `more`.
    pub fn records(&self) -> Vec<MsgRecord> {
        let texts = pages(&self.text);
        let n = texts.len();
        texts
            .into_iter()
            .enumerate()
            .map(|(k, text)| MsgRecord {
                kind: self.kind,
                date: self.date,
                text: text.to_string(),
                line: None,
                images: Vec::new(),
                imported: true,
                more: k + 1 < n,
            })
            .collect()
    }
}

/// How much a title says: one the user gave beats one an app made up, which beats a summary.
pub(crate) const TITLE_SUMMARY: u8 = 1;
pub(crate) const TITLE_MADE: u8 = 2;
pub(crate) const TITLE_GIVEN: u8 = 3;

/// What a source tells of a conversation besides its messages.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct About {
    /// The source's own title, and how much it says.
    pub title: Option<(u8, String)>,
    /// The user's first words: the title when the source has none.
    pub first_user: Option<String>,
    /// The folder its session worked in.
    pub cwd: Option<String>,
    /// Its first and last messages' dates.
    pub first: Option<i64>,
    pub last: Option<i64>,
    /// Not the user's conversation (another agent's session): nothing of it is imported.
    pub foreign: bool,
}

impl About {
    pub fn titled(&mut self, rank: u8, title: &str) {
        let title = title.trim();
        if title.is_empty() {
            return;
        }
        if self.title.as_ref().is_none_or(|(r, _)| rank >= *r) {
            self.title = Some((rank, title.to_string()));
        }
    }

    /// Notes the messages a source gave.
    pub fn saw(&mut self, msgs: &[Msg]) {
        for m in msgs {
            self.first = Some(self.first.map_or(m.date, |d| d.min(m.date)));
            self.last = Some(self.last.map_or(m.date, |d| d.max(m.date)));
            if m.kind == Kind::User && self.first_user.is_none() {
                self.first_user = Some(m.text.clone());
            }
        }
    }

    /// The conversation's title: the source's, else the user's first words.
    pub fn title(&self) -> String {
        match (&self.title, &self.first_user) {
            (Some((_, t)), _) => crate::conversations::title_from(t),
            (None, Some(words)) => crate::conversations::title_from(words),
            (None, None) => String::new(),
        }
    }
}

/// The note that opens an imported conversation: which app, where, from when. The models read it
/// (in English, like every text they get).
pub(crate) fn note(origin: Origin, about: &About, date: i64) -> Msg {
    let app = match origin {
        Origin::ClaudeCode => "Claude Code",
        Origin::Codex => "Codex",
        Origin::Antigravity => "Antigravity",
        Origin::Jsonl => "JSONL",
        Origin::ChatGpt => "ChatGPT",
        Origin::Claude => "Claude",
    };
    let place = match (origin, &about.cwd, &about.title) {
        (Origin::ChatGpt | Origin::Claude, _, Some((_, t))) => format!(" chat \"{t}\""),
        (Origin::ChatGpt | Origin::Claude, _, None) => " chat".to_string(),
        (_, Some(cwd), _) => format!(" session in {cwd}"),
        (_, None, _) => " session".to_string(),
    };
    let when = chrono::DateTime::from_timestamp_millis(date)
        .map(|d| {
            d.with_timezone(&chrono::Local)
                .format("%Y-%m-%d %H:%M")
                .to_string()
        })
        .unwrap_or_default();
    Msg {
        kind: Kind::Note,
        text: format!("{app}{place}, from {when} (imported)"),
        date,
    }
}

/// A date as a source writes it (ISO 8601, or seconds since the epoch) in milliseconds; `last`
/// when it has none or it can't be read.
pub(crate) fn date(at: Option<&Value>, last: i64) -> i64 {
    match at {
        Some(Value::String(s)) => iso(s).unwrap_or(last),
        Some(Value::Number(n)) => n
            .as_f64()
            .filter(|s| s.is_finite() && *s > 0.0)
            .map_or(last, |s| (s * 1000.0) as i64),
        _ => last,
    }
}

pub(crate) fn iso(s: &str) -> Option<i64> {
    chrono::DateTime::parse_from_rfc3339(s.trim())
        .ok()
        .map(|d| d.timestamp_millis())
}

/// Content as text: a string, or parts (texts; an image as `[image]`), one per line.
pub(crate) fn parts_text(content: &Value) -> String {
    match content {
        Value::String(s) => s.clone(),
        Value::Array(parts) => parts
            .iter()
            .map(|p| match p {
                Value::String(s) => s.clone(),
                Value::Object(o) => match o.get("text") {
                    Some(Value::String(t)) => t.clone(),
                    _ if kind_of(p).contains("image") => "[image]".to_string(),
                    _ => String::new(),
                },
                _ => String::new(),
            })
            .filter(|t| !t.is_empty())
            .collect::<Vec<_>>()
            .join("\n"),
        _ => String::new(),
    }
}

/// A part's type, as Claude (`type`) or ChatGPT (`content_type`) names it.
pub(crate) fn kind_of(part: &Value) -> &str {
    part.get("type")
        .or_else(|| part.get("content_type"))
        .and_then(Value::as_str)
        .unwrap_or("")
}

/// A tool call as the memory keeps it: its name, then its input as compact JSON.
pub(crate) fn call(name: &str, input: &str) -> String {
    if input.is_empty() {
        name.to_string()
    } else {
        format!("{name} {input}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_texts_go_in_pages_and_outputs_keep_head_and_tail() {
        let cap = alpaa_memory::text::CAP;
        let long = format!("{}\n{}", "a".repeat(cap - 10), "b".repeat(100));
        let m = Msg::new(Kind::Ai, long.clone(), 5).expect("a message");
        let recs = m.records();
        assert_eq!(recs.len(), 2);
        assert!(recs[0].more && !recs[1].more);
        assert!(
            recs.iter()
                .all(|r| r.imported && r.kind == Kind::Ai && r.date == 5)
        );
        assert_eq!(recs.concat_text(), long);

        let out = Msg::new(Kind::Echo, "x".repeat(cap * 3), 0).expect("an output");
        assert!(out.text.chars().count() <= cap);
        assert!(out.text.contains("characters cut"));
        assert_eq!(out.records().len(), 1);

        assert!(Msg::new(Kind::User, " \n ".into(), 0).is_none());
    }

    trait Concat {
        fn concat_text(&self) -> String;
    }

    impl Concat for Vec<MsgRecord> {
        fn concat_text(&self) -> String {
            self.iter().map(|r| r.text.as_str()).collect()
        }
    }

    #[test]
    fn titles_rank_and_notes_say_where() {
        let mut a = About::default();
        a.saw(&[Msg {
            kind: Kind::User,
            text: "fix the build please".into(),
            date: 10,
        }]);
        assert_eq!(a.title(), "fix the build please");
        a.titled(TITLE_MADE, "Build fix");
        a.titled(TITLE_SUMMARY, "Older summary");
        assert_eq!(a.title(), "Build fix");
        a.titled(TITLE_GIVEN, "My title");
        assert_eq!(a.title(), "My title");
        a.cwd = Some("D:\\work".into());
        let n = note(Origin::ClaudeCode, &a, 0);
        assert_eq!(n.kind, Kind::Note);
        assert!(n.text.starts_with("Claude Code session in D:\\work, from "));
        assert!(n.text.ends_with(" (imported)"));
        let n = note(Origin::ChatGpt, &a, 0);
        assert!(n.text.starts_with("ChatGPT chat \"My title\", from "));
    }

    #[test]
    fn dates_and_parts() {
        assert_eq!(
            date(Some(&Value::String("2026-10-29T23:05:37.772Z".into())), 1),
            1_793_315_137_772
        );
        assert_eq!(
            date(Some(&serde_json::json!(1700000000.5)), 1),
            1_700_000_000_500
        );
        assert_eq!(date(Some(&Value::String("never".into())), 7), 7);
        assert_eq!(date(None, 7), 7);
        let parts = serde_json::json!([
            "a",
            {"type": "text", "text": "b"},
            {"content_type": "image_asset_pointer"},
            {"type": "thinking", "thinking": "no"}
        ]);
        assert_eq!(parts_text(&parts), "a\nb\n[image]");
    }
}
