//! A conversation read for an agent outside a1pa: its journal word for word, a page at a time
//! (`CAP` characters, whole messages), as the recall tool reads it with Smart-Compact off. By
//! default its latest messages, the ones an agent asks about first; from a message on, the pages
//! after it.

use std::future::Future;
use std::sync::Arc;

use alpaa_memory::Memory;
use alpaa_memory::text::CAP;
use serde::{Deserialize, Serialize};

use crate::Engine;
use crate::chat::native::recall::{line, pages};

/// What a read found of a conversation that exists (none: no such conversation, or in the trash).
#[derive(Debug, Serialize, Deserialize)]
pub enum Read {
    Page(String),
    /// It could not be opened now (the engine hands over to a window, another process holds it,
    /// it is unreadable): asked again later, it may be.
    NotNow,
}

/// Conversation `title` (`id`) as an outside agent reads it: from message `from` on, else its
/// latest messages that fit a page; then where to go on.
pub(crate) fn page(mem: &Memory, title: &str, id: &str, from: Option<u64>) -> String {
    let count = mem.count();
    let title = match title.trim() {
        "" => "(untitled)",
        t => t,
    };
    if count == 0 {
        // Allocated: the tool's short answer.
        return format!("The conversation \"{title}\" ({id}) holds no message yet.");
    }
    let (start, lines, next) = match from {
        Some(k) if k >= count => {
            // Allocated: the tool's short answer.
            return format!(
                "No message {k}: the conversation \"{title}\" ({id}) holds messages 0 to {}.",
                count - 1
            );
        }
        Some(k) => {
            let (lines, next) = pages(mem, k);
            (k, lines, next)
        }
        None => {
            let (start, lines) = latest(mem, count);
            (start, lines, count)
        }
    };
    let last = next - 1;
    // Allocated: where to go on, a few dozen bytes.
    let before = match start {
        0 => String::new(),
        _ => format!("; the page before: from = {}", back(mem, start).0),
    };
    let tail = if next < count {
        format!("[messages {start} to {last} of {count}; go on with from = {next}{before}]")
    } else if start > 0 {
        format!("[messages {start} to {last} of {count}, its latest{before}]")
    } else {
        format!("[messages 0 to {last}: the whole conversation]")
    };
    // Allocated: the page, its head and its end, once per call.
    format!("Conversation \"{title}\" ({id}):\n{lines}{tail}")
}

/// The latest messages that fit a page (the last one at least): the first of them, and their
/// lines.
fn latest(mem: &Memory, count: u64) -> (u64, String) {
    let (start, mut taken) = back(mem, count);
    taken.reverse();
    (start, taken.concat())
}

/// The messages before `end` that fit a page (one at least), read from the end: the first of
/// them, and their lines, the last first.
fn back(mem: &Memory, end: u64) -> (u64, Vec<String>) {
    // Allocated: the lines read from the end, a page at most.
    let mut taken: Vec<String> = Vec::new();
    let mut chars = 0;
    let mut start = end;
    while start > 0 {
        let line = line(mem, start - 1);
        let n = line.chars().count();
        if start < end && chars + n > CAP {
            break;
        }
        chars += n;
        taken.push(line);
        start -= 1;
    }
    (start, taken)
}

impl Engine {
    /// Conversation `id` read for an agent outside a1pa (`page`), on the engine's runtime (the
    /// conversation opened if it is not yet); None: no such conversation, or one in the trash,
    /// which is never opened for it. The answer comes through the future, which any executor may
    /// wait on.
    pub fn read_conversation(
        &self,
        id: &str,
        from: Option<u64>,
    ) -> impl Future<Output = Option<Read>> + Send + 'static {
        let (tx, rx) = tokio::sync::oneshot::channel();
        // Shared with the task; the id copied for it.
        let (inner, id) = (Arc::clone(&self.inner), id.to_string());
        self.inner.rt.spawn(async move {
            // Copied: the title outlives the list's lock.
            let title = inner
                .convs
                .lock()
                .get(&id)
                .filter(|m| m.trashed.is_none())
                .map(|m| m.title.clone());
            let read = match title {
                None => None,
                Some(title) => Some(match inner.chat(&id).await {
                    Some(chat) => Read::Page(page(&chat.mem, &title, &id, from)),
                    None => Read::NotNow,
                }),
            };
            let _ = tx.send(read);
        });
        async move { rx.await.ok().flatten() }
    }
}
