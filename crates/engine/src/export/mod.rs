//! A conversation exported (the branch shown: a branch holds its parent's past), as Markdown to
//! read or JSON to process, its tool steps on request; copied or saved by the front end that asks
//! (`Engine::export`). Each message once, its pages joined; a message whose page does not read
//! is said so in its place, never left out. a1pa never keeps a model's thoughts (docs/MEMORY.md
//! §2): an export has none to give.

pub mod all;
pub mod said;
#[cfg(test)]
mod tests;

use std::path::PathBuf;
use std::sync::Arc;

use alpaa_core::Kind;
use serde::{Deserialize, Serialize};

use crate::{Engine, Inner};

/// The JSON's shape, for whoever reads it: raised when a field changes.
const VERSION: u32 = 1;

/// How a conversation is exported.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Format {
    /// To read: a heading per message, its words as written.
    Markdown,
    /// To process: each message's kind, date and text.
    Json,
}

impl Format {
    /// The file's extension.
    pub fn extension(self) -> &'static str {
        match self {
            Format::Markdown => "md",
            Format::Json => "json",
        }
    }
}

/// A message as it is exported: its pages joined.
pub(crate) struct Said {
    pub id: u64,
    pub kind: Kind,
    /// Milliseconds since the Unix epoch.
    pub date: i64,
    /// None: a page of it does not read (the disk refuses it).
    pub text: Option<String>,
    /// Where the pictures it holds are kept on this machine.
    pub images: Vec<PathBuf>,
}

/// A conversation's title as the name of its export's file: what a file system refuses taken
/// out, blanks run together, a name Windows keeps for a device set apart, 120 bytes at most, never
/// empty; then the format's extension.
pub fn file_name(title: &str, format: Format) -> String {
    // Allocated: the name, once per save.
    let mut name = String::new();
    for c in title.chars() {
        let c = match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => ' ',
            c if c.is_control() || c.is_whitespace() => ' ',
            c => c,
        };
        if c == ' ' && (name.is_empty() || name.ends_with(' ')) {
            continue;
        }
        if name.len() + c.len_utf8() > 120 {
            break;
        }
        name.push(c);
    }
    let name = match name.trim_end().trim_end_matches(['.', ' ']) {
        "" => said::export_untitled(),
        n => n,
    };
    // A device's name (`NUL`, `COM1`…) opens no file on Windows, whatever its extension.
    let stem = name.split('.').next().unwrap_or(name).to_ascii_uppercase();
    let device = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || (stem.len() == 4
            && (stem.starts_with("COM") || stem.starts_with("LPT"))
            && stem.as_bytes()[3].is_ascii_digit());
    match device {
        true => format!("a1pa {name}.{}", format.extension()),
        false => format!("{name}.{}", format.extension()),
    }
}

/// Whether a message of `kind` is exported: the tool steps only when they are asked for.
fn kept(kind: Kind, steps: bool) -> bool {
    steps || !matches!(kind, Kind::Tool | Kind::Echo)
}

/// The messages of `mem` to export, each once, its pages joined; `files`: where the pictures
/// are kept.
fn messages(mem: &alpaa_memory::Memory, files: &crate::files::Store, steps: bool) -> Vec<Said> {
    // Allocated: the conversation's messages, once per export.
    let mut out: Vec<Said> = Vec::new();
    let count = mem.count();
    let mut i = 0;
    while i < count {
        let start = i;
        let mut said: Option<Said> = None;
        let mut broken = false;
        // Its pages, up to the one that says no more follow (a page that does not read ends the
        // message there, the next one read anew).
        loop {
            let page = mem.try_message(i);
            i += 1;
            let Ok(Some(page)) = page else {
                broken = true;
                break;
            };
            let more = page.more;
            match said.as_mut() {
                None => {
                    said = Some(Said {
                        id: start,
                        kind: page.kind,
                        date: page.date,
                        text: Some(page.text),
                        images: page.images.iter().map(|id| files.path(&hex(id))).collect(),
                    })
                }
                Some(s) => {
                    if let Some(t) = s.text.as_mut() {
                        t.push_str(&page.text);
                    }
                    // Owned: each picture's path, once.
                    s.images
                        .extend(page.images.iter().map(|id| files.path(&hex(id))));
                }
            }
            if !more || i >= count {
                break;
            }
        }
        let said = match (said, broken) {
            (Some(mut s), true) => {
                s.text = None;
                s
            }
            (Some(s), false) => s,
            // Its first page did not read: what it was is not known, said in its place.
            (None, _) => Said {
                id: start,
                kind: Kind::Note,
                date: 0,
                text: None,
                images: Vec::new(),
            },
        };
        if kept(said.kind, steps) {
            out.push(said);
        }
    }
    out
}

/// An id in hex, as the file store names it.
fn hex(id: &alpaa_memory::store::ImageId) -> String {
    use std::fmt::Write;
    // Allocated: 32 characters, once per picture.
    let mut out = String::with_capacity(32);
    for b in id {
        let _ = write!(out, "{b:02x}");
    }
    out
}

/// A moment, in the user's local time; None: no moment known (a message that does not read). A
/// journal's date is always within chrono's range.
fn when(ms: i64) -> Option<chrono::DateTime<chrono::Local>> {
    (ms != 0)
        .then(|| chrono::DateTime::from_timestamp_millis(ms))?
        .map(|d| d.with_timezone(&chrono::Local))
}

/// A fence that holds `text` whole: longer than any run of backticks in it (a few characters,
/// once per step).
fn fence(text: &str) -> String {
    let longest = text.split(|c| c != '`').map(str::len).max().unwrap_or(0);
    "`".repeat(longest.max(2) + 1)
}

/// The code fence `text` leaves open at its end (a reply stopped inside a code block), read as
/// Markdown reads fences: three or more backticks or tildes, three spaces of indent at most,
/// closed by a run of the same character at least as long. None: none left open.
pub(crate) fn open_fence(text: &str) -> Option<String> {
    let mut open: Option<(char, usize)> = None;
    for line in text.lines() {
        let lead = line.len() - line.trim_start_matches(' ').len();
        if lead > 3 {
            continue;
        }
        let rest = &line[lead..];
        let Some(c) = rest.chars().next().filter(|c| matches!(c, '`' | '~')) else {
            continue;
        };
        let run = rest.len() - rest.trim_start_matches(c).len();
        if run < 3 {
            continue;
        }
        open = match open {
            None => Some((c, run)),
            // Closed by the same character, as long at least, with nothing after it.
            Some((o, n)) if o == c && run >= n && rest[run..].trim().is_empty() => None,
            Some(o) => Some(o),
        };
    }
    // Allocated: the closing run, once for a message left open.
    open.map(|(c, n)| c.to_string().repeat(n))
}

/// The Markdown of conversation `title`'s messages: a heading per message (who, when), its words
/// as written, a code block it left open closed at its end (nothing after it reads as code); a
/// tool step in a code block, which holds it whatever it is.
pub(crate) fn markdown(title: &str, said: &[Said]) -> String {
    use std::fmt::Write;
    // Allocated: the export, once; each piece written into it in place.
    let mut out = String::new();
    let _ = writeln!(out, "# {}", title.trim());
    for m in said {
        let _ = match when(m.date) {
            Some(d) => write!(
                out,
                "\n## {}, {}\n\n",
                said::who(m.kind),
                d.format("%Y-%m-%d %H:%M")
            ),
            None => write!(out, "\n## {}\n\n", said::who(m.kind)),
        };
        let Some(text) = m.text.as_deref() else {
            let _ = writeln!(out, "{}", said::export_unreadable());
            continue;
        };
        match m.kind {
            Kind::Tool | Kind::Echo => {
                let fence = fence(text);
                let _ = writeln!(out, "{fence}\n{}\n{fence}", text.trim_end());
            }
            _ => {
                let _ = writeln!(out, "{}", text.trim_end());
                if let Some(close) = open_fence(text) {
                    let _ = writeln!(out, "{close}");
                }
            }
        }
        for _ in &m.images {
            let _ = write!(out, "\n{}\n", said::export_image());
        }
    }
    out
}

/// One message as the JSON says it, borrowed from the export.
#[derive(Serialize)]
struct JsonMessage<'a> {
    id: u64,
    kind: &'static str,
    /// Local time, RFC 3339; absent when not known.
    #[serde(skip_serializing_if = "Option::is_none")]
    date: Option<String>,
    /// Absent when a page of it does not read.
    #[serde(skip_serializing_if = "Option::is_none")]
    text: Option<&'a str>,
    #[serde(skip_serializing_if = "<[_]>::is_empty")]
    images: &'a [PathBuf],
}

/// The JSON of conversation `id`, titled `title`.
#[derive(Serialize)]
struct Json<'a> {
    version: u32,
    conversation: &'a str,
    title: &'a str,
    messages: Vec<JsonMessage<'a>>,
}

/// The JSON of conversation `id`, titled `title`: its messages, each with its kind (as the
/// journal names it), its date, its text and where its pictures are kept on this machine; None:
/// it does not serialize (a path that is not text).
pub(crate) fn json(id: &str, title: &str, said: &[Said]) -> Option<String> {
    let all = Json {
        version: VERSION,
        conversation: id,
        title,
        // Borrowed texts: one small entry a message, the dates written once each.
        messages: said
            .iter()
            .map(|m| JsonMessage {
                id: m.id,
                kind: m.kind.tag(),
                date: when(m.date).map(|d| d.to_rfc3339()),
                text: m.text.as_deref(),
                images: &m.images,
            })
            .collect(),
    };
    serde_json::to_string_pretty(&all)
        .inspect_err(|e| tracing::warn!("export: {e}"))
        .ok()
}

impl Inner {
    async fn export(self: &Arc<Self>, id: String, format: Format, steps: bool) -> Option<String> {
        // Owned: the title goes with the work off the runtime's threads.
        let title = self.convs.lock().get(&id).map(|m| m.title.clone())?;
        // The conversation shown, open already: a branch reads its parent's past through it.
        let chat = self.chat(&id).await?;
        // Shared: the work off the runtime's threads finds the pictures' paths through it.
        let inner = Arc::clone(self);
        tokio::task::spawn_blocking(move || {
            let said = messages(&chat.mem, &inner.files, steps);
            let title = match title.trim() {
                "" => said::export_untitled(),
                t => t,
            };
            match format {
                Format::Markdown => Some(markdown(title, &said)),
                Format::Json => json(&id, title, &said),
            }
        })
        .await
        .ok()
        .flatten()
    }
}

impl Engine {
    /// Conversation `id` exported in `format`, its tool steps when `steps`; None: no such
    /// conversation, or its journal does not open. Runs on the engine's runtime.
    pub fn export(
        &self,
        id: &str,
        format: Format,
        steps: bool,
    ) -> impl Future<Output = Option<String>> + Send + 'static {
        let (tx, rx) = tokio::sync::oneshot::channel();
        // Shared with the export, and the id copied for it, which outlive this call.
        let (inner, id) = (Arc::clone(&self.inner), id.to_string());
        self.inner.rt.spawn(async move {
            let _ = tx.send(inner.export(id, format, steps).await);
        });
        async move { rx.await.ok().flatten() }
    }
}
