//! A question of the benchmark as the selection script wrote it, and the Claude export that puts
//! its haystack in one chat: its sessions in date order, each message at its session's date.

use std::path::Path;

use alpaa_memory::text::pages;
use chrono::{Local, NaiveDateTime, TimeZone};
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Debug, Deserialize)]
pub struct Turn {
    pub role: String,
    pub content: String,
    pub has_answer: bool,
}

#[derive(Debug, Deserialize)]
pub struct Session {
    pub date: String,
    pub turns: Vec<Turn>,
}

#[derive(Debug, Deserialize)]
pub struct Question {
    pub question_id: String,
    pub question_type: String,
    pub abstention: bool,
    pub question: String,
    pub answer: String,
    /// Sorted by date, as the official code sorts them.
    pub sessions: Vec<Session>,
    /// The official full-history prompt (orig-session, json history, step by step).
    pub full_prompt: String,
    /// The same instructions and question for a1pa, without the history.
    pub smart_message: String,
    /// The official judge template, split on its three slots.
    pub judge_parts: Vec<String>,
}

impl Question {
    /// Whether the selection script wrote what the bench reads.
    pub fn check(&self) -> Result<(), String> {
        if self.judge_parts.len() != 4 {
            return Err(format!(
                "{}: the judge template has no three slots",
                self.question_id
            ));
        }
        if self.sessions.is_empty() {
            return Err(format!("{}: no session", self.question_id));
        }
        Ok(())
    }

    /// The official judge prompt for `response` (`check` made sure of its four parts).
    pub fn judge_prompt(&self, response: &str) -> String {
        let p = &self.judge_parts;
        // Allocated once per judgment: the prompt is the call's one block.
        format!(
            "{}{}{}{}{}{}{}",
            p[0], self.question, p[1], self.answer, p[2], response, p[3]
        )
    }
}

/// A session's date ("2023/05/20 (Sat) 02:21") as RFC 3339 in this machine's time zone, so the
/// memory's `date(id)` shows the wall clock the benchmark gives. A time that does not exist here
/// (the hour skipped in spring) moves an hour on, as a clock does.
fn rfc3339(date: &str) -> Result<String, String> {
    let naive = NaiveDateTime::parse_from_str(date, "%Y/%m/%d (%a) %H:%M")
        .map_err(|e| format!("date {date:?}: {e}"))?;
    let local = Local
        .from_local_datetime(&naive)
        .earliest()
        .or_else(|| {
            Local
                .from_local_datetime(&(naive + chrono::Duration::hours(1)))
                .earliest()
        })
        .ok_or_else(|| format!("date {date:?} does not exist here"))?;
    Ok(local.to_rfc3339())
}

/// The export, and where each message of the haystack lands in the conversation: the import
/// opens it with a note (id 0), skips a message with no text, and logs a long one in pages.
pub struct Export {
    /// For each session, for each turn, its first id (None: skipped).
    pub ids: Vec<Vec<Option<u64>>>,
    /// Messages the conversation holds once imported (pages, the note included).
    pub count: u64,
}

pub fn write_export(q: &Question, path: &Path) -> Result<Export, String> {
    // Allocated: the export's messages, written once (about 500 KB), and each turn's id.
    let mut msgs = Vec::new();
    let mut ids = Vec::with_capacity(q.sessions.len());
    let mut next = 1u64;
    for s in &q.sessions {
        let at = rfc3339(&s.date)?;
        // Allocated: the session's ids, kept with the export.
        let mut these = Vec::with_capacity(s.turns.len());
        for t in &s.turns {
            if t.content.trim().is_empty() {
                these.push(None);
                continue;
            }
            these.push(Some(next));
            next += pages(&t.content).len() as u64;
            let sender = if t.role == "user" {
                "human"
            } else {
                "assistant"
            };
            msgs.push(json!({ "sender": sender, "text": t.content, "created_at": at }));
        }
        ids.push(these);
    }
    let first = rfc3339(&q.sessions.first().ok_or("no session")?.date)?;
    // Allocated: the export, written once, as a Claude export holds its chats.
    let chat = json!([{
        "uuid": format!("lme-{}", q.question_id),
        "created_at": first,
        "chat_messages": Value::Array(msgs),
    }]);
    let bytes = serde_json::to_vec(&chat).map_err(|e| e.to_string())?;
    std::fs::write(path, bytes).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(Export { ids, count: next })
}

/// Each message of the haystack with its id in the conversation, and whether it holds the
/// answer (`has_answer`), in order.
pub fn placed<'a>(q: &'a Question, export: &Export) -> Vec<(u64, &'a str, bool)> {
    // Allocated: one entry per message, read once to check the import and find the evidence.
    let mut out = Vec::new();
    for (s, these) in q.sessions.iter().zip(&export.ids) {
        for (t, id) in s.turns.iter().zip(these) {
            if let Some(id) = id {
                out.push((*id, t.content.as_str(), t.has_answer));
            }
        }
    }
    out
}

/// The ids of the messages that hold the answer, in order.
pub fn evidence(q: &Question, export: &Export) -> Vec<u64> {
    placed(q, export)
        .into_iter()
        .filter(|(_, _, has)| *has)
        .map(|(id, _, _)| id)
        .collect()
}
