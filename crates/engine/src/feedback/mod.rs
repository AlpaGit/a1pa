//! Review comments on a diff, sent to an agent: in the git panel's lines of a changed file, the
//! user comments a line or a range of lines; the comments wait as a draft of the conversation
//! whose panel shows the file, kept beside it (`feedback.json`, absent while there is none) so a
//! crash loses none (AGENTS.md §3); "Send to the agent" sends them all in one message to the
//! conversation of the folder, or to the one chosen when several work there, as a text file the
//! model reads: each comment's file, lines and words, and the passage of the diff it is on.
//! Sent, they leave the draft; a send that fails keeps them.
//!
//! The message is an ordinary message of the user's, logged as it is (docs/MEMORY.md): it waits
//! in the queue behind a turn at work, and the recipient's own draft is never touched.

mod passage;
#[cfg(test)]
mod tests;

use std::fmt::Write;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde::{Deserialize, Serialize};

pub use passage::{Side, Target, target};

use crate::Engine;
use crate::conversations::{Meta, Out};
use crate::files::Attachment;

/// Other conversations offered to send to, at most: those at work in the same repository, then
/// the most recent there.
const RECIPIENTS: usize = 8;
/// How recent a conversation's last message must be for it to count as working there.
const RECENT_MS: i64 = 24 * 3_600_000;

/// A comment of the draft: its number there (given by the front end, never reused while it
/// runs), the top of the repository its file is in, the file from that top, the part of the
/// diff it is in when the file has a staged one and one that is not (`Target::part`), the lines
/// it is on (`Target`), and the user's words. Written as `[n, root, path, part, side, from, to,
/// body, passage]`.
// Clone: the window keeps the draft it hands the engine to keep and to send.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "Written", into = "Written")]
pub struct Comment {
    pub n: u32,
    pub root: PathBuf,
    pub path: String,
    pub part: Option<bool>,
    pub side: Side,
    pub from: u32,
    pub to: u32,
    pub body: String,
    pub passage: String,
}

type Written = (
    u32,
    PathBuf,
    String,
    Option<bool>,
    Side,
    u32,
    u32,
    String,
    String,
);

impl From<Written> for Comment {
    fn from((n, root, path, part, side, from, to, body, passage): Written) -> Comment {
        Comment {
            n,
            root,
            path,
            part,
            side,
            from,
            to,
            body,
            passage,
        }
    }
}

impl From<Comment> for Written {
    fn from(c: Comment) -> Written {
        (
            c.n, c.root, c.path, c.part, c.side, c.from, c.to, c.body, c.passage,
        )
    }
}

impl Comment {
    /// Whether it is on lines of `path` of repository `root`: that file, or a file of that new
    /// folder (a path that ends in `/`).
    pub fn on(&self, root: &Path, path: &str) -> bool {
        self.root == root
            && (self.path == path || (path.ends_with('/') && self.path.starts_with(path)))
    }
}

/// Why comments were not sent: they stay in the draft. Copy: a plain tag, read by value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unsent {
    /// The conversation chosen is gone, or in the trash.
    Gone,
    /// The file of the comments could not be kept (the disk).
    Unkept,
    /// Nothing to send.
    Empty,
}

/// The other conversations the comments of repositories `roots` may go to, besides `here` (the
/// conversation whose panel shows them, which they go to by default): those that work in one of
/// them now (a folder in it), at work (`at_work`) or written in within a day, neither settled,
/// snoozed nor only imported; at work first, then the most recent. Never the trash.
pub fn recipients<'a>(
    list: impl IntoIterator<Item = &'a Meta>,
    here: &str,
    roots: &[&Path],
    now_ms: i64,
    at_work: impl Fn(&str) -> bool,
) -> Vec<&'a Meta> {
    let there = |m: &Meta| {
        m.folders
            .iter()
            .any(|f| roots.iter().any(|r| f.starts_with(r)))
    };
    let lately = |m: &Meta| {
        now_ms - m.updated < RECENT_MS
            && !m.settled
            && m.snoozed.is_none_or(|until| until <= now_ms)
            && m.src.is_none()
    };
    // Borrowed: the list's metas, a few hundred at most, sorted once per call.
    let mut found: Vec<&Meta> = list
        .into_iter()
        .filter(|m| m.trashed.is_none() && m.id != here && there(m))
        .filter(|m| at_work(&m.id) || lately(m))
        .collect();
    found.sort_by_key(|m| (!at_work(&m.id), std::cmp::Reverse(m.updated)));
    found.truncate(RECIPIENTS);
    found
}

/// The words of the file the comments go as, for the model (prompts are in English, AGENTS.md
/// §9): a head, then each comment under its file and lines, the passage in a fence. Files in
/// their order, each one's comments by their lines.
pub fn text(comments: &[Comment]) -> String {
    // Borrowed, sorted once per send.
    let mut sorted: Vec<&Comment> = comments.iter().collect();
    sorted.sort_by(|a, b| {
        (&a.root, &a.path, a.part, a.from, a.n).cmp(&(&b.root, &b.path, b.part, b.from, b.n))
    });
    let one_root = sorted.windows(2).all(|w| w[0].root == w[1].root);
    // Allocated: the file's words, once per send.
    let mut out = String::from("Review comments from the user on the changes");
    if let (true, Some(c)) = (one_root, sorted.first()) {
        let _ = write!(out, " in {}", c.root.display());
    }
    out.push_str(
        ". Each one names a file and its lines, then gives the user's words and the passage of \
         the diff it is about: the lines marked \">\" are those commented, with their numbers \
         before and after the change. Address each comment in the code, then say what you \
         changed.\n",
    );
    for c in sorted {
        let _ = write!(out, "\n## {}, ", c.path);
        let _ = match (c.from == c.to, c.side) {
            (true, Side::New) => write!(out, "line {}", c.from),
            (false, Side::New) => write!(out, "lines {} to {}", c.from, c.to),
            (true, Side::Old) => write!(out, "removed line {}", c.from),
            (false, Side::Old) => write!(out, "removed lines {} to {}", c.from, c.to),
        };
        if c.side == Side::Old {
            out.push_str(" (numbered before the change)");
        }
        match c.part {
            Some(true) => out.push_str(", in the staged changes (numbered as HEAD and the index)"),
            Some(false) => {
                out.push_str(", in the changes not staged (numbered as the index and the file)")
            }
            None => {}
        }
        if !one_root {
            let _ = write!(out, " (in {})", c.root.display());
        }
        // Allocated: the passage's fence, longer than any run of backticks in it.
        let fence = "`".repeat(longest_run(&c.passage).max(2) + 1);
        let _ = write!(
            out,
            "\n\n{}\n\n{fence}diff\n{}{fence}\n",
            c.body.trim(),
            c.passage
        );
    }
    out
}

/// The longest run of backticks in `s`: a fence longer than it holds the passage whole.
fn longest_run(s: &str) -> usize {
    s.split(|c| c != '`').map(str::len).max().unwrap_or(0)
}

fn path(inner: &crate::Inner, id: &str) -> PathBuf {
    inner.paths.conversations().join(id).join("feedback.json")
}

impl Engine {
    /// The comments of conversation `id`'s draft, read from beside it (none: an empty list; a
    /// file that does not read is said in the logs and read as empty). The answer comes through
    /// the future, which any executor may wait on.
    pub fn feedback(&self, id: &str) -> impl Future<Output = Vec<Comment>> + Send + 'static {
        // Owned: the task reads the file after this borrow.
        let file = path(&self.inner, id);
        let id = id.to_string();
        let read = self.inner.rt.spawn(async move {
            match tokio::fs::read(&file).await {
                Ok(bytes) => match serde_json::from_slice(&bytes) {
                    Ok(list) => list,
                    Err(e) => {
                        // Set aside, never written over: what the user typed may be read there.
                        let aside = file.with_file_name("feedback.bad.json");
                        tracing::warn!(
                            "conversation {id}: its review comments do not read ({e}); set \
                             aside as feedback.bad.json"
                        );
                        if let Err(e) = tokio::fs::rename(&file, &aside).await {
                            tracing::warn!("conversation {id}: not set aside either ({e})");
                        }
                        Vec::new()
                    }
                },
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => Vec::new(),
                Err(e) => {
                    tracing::warn!("conversation {id}: its review comments are not read ({e})");
                    Vec::new()
                }
            }
        });
        async move {
            read.await.unwrap_or_else(|e| {
                tracing::warn!("review comments: their read stopped ({e})");
                Vec::new()
            })
        }
    }

    /// Keeps conversation `id`'s comments beside it with the next batch of small files (none:
    /// its file goes).
    pub fn keep_feedback(&self, id: &str, comments: &[Comment]) {
        Engine::keep(&self.inner, id, comments);
    }

    fn keep(inner: &crate::Inner, id: &str, comments: &[Comment]) {
        let file = path(inner, id);
        if comments.is_empty() {
            inner.saver.remove(file);
            return;
        }
        match serde_json::to_vec(comments) {
            Ok(bytes) => inner.saver.put(file, bytes),
            Err(e) => tracing::warn!("conversation {id}: its review comments do not write ({e})"),
        }
    }

    /// Sends `comments` of conversation `from`'s draft to conversation `to` as one message of
    /// the user's: a text file named `name` (the front end's language), its words those of
    /// `text`. Sent, `from`'s draft is kept as `rest` in the same step (what it holds without
    /// them), so a crash between the two never sends them twice. `to`'s own draft is untouched;
    /// the message waits in its queue behind a turn at work. The answer comes through the future,
    /// with the comments given back (the window tells which left).
    pub fn send_feedback(
        &self,
        from: &str,
        to: &str,
        comments: Vec<Comment>,
        rest: Vec<Comment>,
        name: String,
    ) -> impl Future<Output = (Vec<Comment>, Result<(), Unsent>)> + Send + 'static {
        // Shared with the task; the ids copied for it.
        let (inner, from, to) = (Arc::clone(&self.inner), from.to_string(), to.to_string());
        let sent = self.inner.rt.spawn(async move {
            if comments.is_empty() {
                return (comments, Err(Unsent::Empty));
            }
            let live = inner
                .convs
                .lock()
                .get(&to)
                .is_some_and(|m| m.trashed.is_none());
            if !live {
                return (comments, Err(Unsent::Gone));
            }
            let words = text(&comments);
            // Shared: the store is a folder's path; the file is written off the runtime's
            // threads.
            let store = inner.files.clone();
            let kept = tokio::task::spawn_blocking(move || store.put(words.as_bytes())).await;
            let id = match kept {
                Ok(Ok(id)) => id,
                Ok(Err(e)) => {
                    tracing::warn!("review comments for {to}: not kept ({e})");
                    return (comments, Err(Unsent::Unkept));
                }
                Err(e) => {
                    tracing::warn!("review comments for {to}: not kept ({e})");
                    return (comments, Err(Unsent::Unkept));
                }
            };
            inner.subchats.unhold(&to);
            inner.run_taken(&to);
            let out = Out {
                text: String::new(),
                // The message's one file.
                files: vec![Attachment { id, name }],
            };
            inner.send_or_queue(&to, out, None, Vec::new(), Vec::new());
            Engine::keep(&inner, &from, &rest);
            (comments, Ok(()))
        });
        async move {
            sent.await.unwrap_or_else(|e| {
                tracing::warn!("review comments: their send stopped ({e})");
                (Vec::new(), Err(Unsent::Unkept))
            })
        }
    }
}
