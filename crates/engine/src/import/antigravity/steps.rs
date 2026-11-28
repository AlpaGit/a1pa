//! An Antigravity conversation's steps into messages: which fields of which steps, and what is
//! never read (thinking, the system's messages, a subagent's conversation).

use alpaa_core::Kind;
use rusqlite::Connection;

use super::super::map::{About, Msg, TITLE_MADE, call};
use super::super::pb::{self, Value};
use super::db::blob;

/// Step types (Antigravity's `CortexStepType`).
pub(super) const USER_INPUT: i64 = 14;
pub(super) const PLANNER_RESPONSE: i64 = 15;
pub(super) const GENERIC: i64 = 132;

/// Fields of a step (`CortexStep`): its metadata, then the payload of its type.
const STEP_METADATA: u32 = 5;
const STEP_USER_INPUT: u32 = 19;
const STEP_PLANNER: u32 = 20;
const STEP_GENERIC: u32 = 140;

/// A folder's `file://` address as a path: `file:///d%3A/work` is `D:\work`, `file:///home/me`
/// is `/home/me` (a session of either system, whichever reads it).
fn folder(uri: &str) -> Option<String> {
    let rest = uri.strip_prefix("file://")?;
    // The host an address may name is this machine.
    let rest = rest
        .strip_prefix("localhost")
        .filter(|r| r.starts_with('/'))
        .unwrap_or(rest);
    // Allocated: the path decoded, once per conversation read, then made a Windows one in place.
    let mut raw = Vec::with_capacity(rest.len());
    let mut bytes = rest.bytes();
    while let Some(b) = bytes.next() {
        let hex = |b: Option<u8>| (b? as char).to_digit(16);
        if b == b'%' {
            let (hi, lo) = (hex(bytes.next())?, hex(bytes.next())?);
            raw.push(u8::try_from(hi * 16 + lo).ok()?);
        } else {
            raw.push(b);
        }
    }
    let windows = matches!(raw.as_slice(), [b'/', d, b':', ..] if d.is_ascii_alphabetic());
    if windows {
        raw.remove(0);
        raw[0].make_ascii_uppercase();
        for b in raw.iter_mut().filter(|b| **b == b'/') {
            *b = b'\\';
        }
    }
    let sep = if windows { b'\\' } else { b'/' };
    // A drive's root keeps its separator ("C:\"), as the system's root does ("/").
    let root = if windows { 3 } else { 1 };
    while raw.len() > root && raw.last() == Some(&sep) {
        raw.pop();
    }
    if windows && raw.len() == 2 {
        raw.push(b'\\');
    }
    let path = String::from_utf8(raw).ok()?;
    (!path.is_empty()).then_some(path)
}

/// A text as a message of `kind`, copied out of SQLite's row only when it says something (the
/// message owns its text).
fn said(out: &mut Vec<Msg>, kind: Kind, text: Option<&str>, date: i64) {
    if let Some(t) = text.filter(|t| !t.trim().is_empty()) {
        out.extend(Msg::new(kind, t.to_string(), date));
    }
}

/// A step's creation date (its metadata's `created_at`, a Timestamp), in milliseconds.
fn created(metadata: &[u8]) -> Option<i64> {
    let at = pb::bytes(metadata, 1)?;
    let secs = i64::try_from(pb::int(at, 1)?).ok()?;
    let nanos = i64::try_from(pb::int(at, 2).unwrap_or(0)).ok()?;
    secs.checked_mul(1000)?.checked_add(nanos / 1_000_000)
}

/// What turns a conversation's steps into messages.
pub(crate) struct Steps {
    tools: bool,
    /// The last date seen: a step without one is of it.
    date: i64,
    pub(super) about: About,
}

impl Steps {
    /// `title`: the one Antigravity gave, if it did.
    pub fn new(tools: bool, date: i64, title: Option<&str>) -> Steps {
        let mut about = About::default();
        if let Some(title) = title {
            about.titled(TITLE_MADE, title);
        }
        Steps { tools, date, about }
    }

    pub fn about(&self) -> &About {
        &self.about
    }

    /// Whether a step of this type can hold a message.
    pub(super) fn wanted(&self, kind: i64) -> bool {
        kind == USER_INPUT || kind == PLANNER_RESPONSE || (self.tools && kind == GENERIC)
    }

    /// The conversation's own metadata: a subagent's is not the user's; its first workspace is
    /// its folder. A conversation without any (none written yet) has neither; any other failure
    /// (contention, a read that failed) is the conversation's, which is not read this time: a
    /// subagent's is never taken for the user's.
    pub(super) fn trajectory(&mut self, db: &Connection) -> rusqlite::Result<()> {
        let read = db.query_row(
            "SELECT data FROM trajectory_metadata_blob WHERE id = 'main'",
            [],
            |row| {
                let meta = blob(row.get_ref(0)?);
                for (f, v) in pb::fields(meta) {
                    match (f, v) {
                        // A parent conversation, a subagent's spec, a depth: a subagent's.
                        (5, Value::Bytes(b)) if !b.is_empty() => self.about.foreign = true,
                        (8, Value::Bytes(_)) => self.about.foreign = true,
                        (17, Value::Int(depth)) if depth > 0 => self.about.foreign = true,
                        (1, Value::Bytes(w)) if self.about.cwd.is_none() => {
                            self.about.cwd = pb::text(w, 1).and_then(folder);
                        }
                        _ => {}
                    }
                }
                Ok(())
            },
        );
        match read {
            Err(rusqlite::Error::QueryReturnedNoRows) => Ok(()),
            other => other,
        }
    }

    /// A step's messages, from its type and the payload of that type (its other fields unread).
    pub(super) fn step(&mut self, kind: i64, payload: &[u8], out: &mut Vec<Msg>) {
        let field = match kind {
            USER_INPUT => STEP_USER_INPUT,
            PLANNER_RESPONSE => STEP_PLANNER,
            GENERIC if self.tools => STEP_GENERIC,
            _ => return,
        };
        let mut body = None;
        for (f, v) in pb::fields(payload) {
            match v {
                Value::Bytes(m) if f == STEP_METADATA => {
                    if let Some(at) = created(m) {
                        self.date = at;
                    }
                }
                Value::Bytes(b) if f == field => body = Some(b),
                _ => {}
            }
        }
        let Some(body) = body else { return };
        let start = out.len();
        match kind {
            USER_INPUT => self.user(body, out),
            PLANNER_RESPONSE => self.reply(body, out),
            // The result's text, as the model read it.
            _ => {
                let text = pb::bytes(body, 2).and_then(|r| pb::text(r, 1));
                said(out, Kind::Echo, text, self.date);
            }
        }
        self.about.saw(&out[start..]);
    }

    /// A user input: what the user wrote (`user_response`); once Antigravity cleared the step,
    /// its items' texts are all it keeps. Its images follow, as `[image]`.
    fn user(&mut self, input: &[u8], out: &mut Vec<Msg>) {
        let said = pb::text(input, 2).filter(|t| !t.trim().is_empty());
        // Allocated: the message's text, owned by the message.
        let mut text = match said {
            Some(t) => t.to_string(),
            None => pb::fields(input)
                .filter_map(|(f, v)| match (f, v) {
                    (3, Value::Bytes(item)) => pb::text(item, 1),
                    _ => None,
                })
                .collect(),
        };
        for (f, _) in pb::fields(input) {
            if f == 5 {
                if !text.is_empty() {
                    text.push('\n');
                }
                text.push_str("[image]");
            }
        }
        out.extend(Msg::new(Kind::User, text, self.date));
    }

    /// A planner response: its words as shown (`modified_response`, else `response`), then its
    /// tool calls if asked. Its thinking (fields 3, 16) and their signatures (4, 14) are never
    /// read.
    fn reply(&mut self, response: &[u8], out: &mut Vec<Msg>) {
        let shown = pb::text(response, 8).filter(|t| !t.trim().is_empty());
        said(
            out,
            Kind::Ai,
            shown.or_else(|| pb::text(response, 1)),
            self.date,
        );
        if !self.tools {
            return;
        }
        for (f, v) in pb::fields(response) {
            if let (7, Value::Bytes(c)) = (f, v) {
                let name = pb::text(c, 2).unwrap_or("tool");
                let input = pb::text(c, 3).unwrap_or("");
                // Allocated: the call as the memory keeps it (its name, then its input), owned
                // by its message.
                out.extend(Msg::new(Kind::Tool, call(name, input), self.date));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folders_read_as_paths_of_their_system() {
        assert_eq!(folder("file:///d%3A/fm-ai").as_deref(), Some("D:\\fm-ai"));
        assert_eq!(
            folder("file:///g:/ladybird/").as_deref(),
            Some("G:\\ladybird")
        );
        assert_eq!(folder("file:///c%3A/").as_deref(), Some("C:\\"));
        assert_eq!(
            folder("file:///home/me/my%20site").as_deref(),
            Some("/home/me/my site")
        );
        assert_eq!(folder("https://example.com"), None);
        assert_eq!(
            folder("file://localhost/d%3A/work").as_deref(),
            Some("D:\\work")
        );
    }
}
