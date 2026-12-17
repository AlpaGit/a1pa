//! A selection of whole messages from another conversation, read from the journal.
//! The short excerpt uses up to 16 KB and the long one up to 64 KB.
//! Journal excerpts travel as an ordinary text file, whole or by path for large files
//! (`attach::BY_PATH`). It is an ordinary message of the user's, logged as it is: the memory of
//! the conversation it goes to does not change its ways (docs/MEMORY.md).

use std::future::Future;
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::Engine;
use crate::conversations::Meta;
use crate::search::fold;

/// Excerpt size. The host and phone use the original wire names for compatibility.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Shape {
    /// A short selection of messages.
    Points,
    /// A larger selection.
    View,
}

/// A conversation's context, ready to join as a text file: its name (the chip's), its words.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Taken {
    pub name: String,
    pub text: String,
}

/// What the file says first, for the model that reads it (prompts are in English, AGENTS.md §9).
fn head(shape: Shape, title: &str) -> String {
    match shape {
        Shape::Points => format!(
            "Short excerpt from the conversation \"{title}\", selected whole messages, oldest first:\n\n"
        ),
        Shape::View => {
            format!(
                "Long excerpt from the conversation \"{title}\", selected whole messages, oldest first:\n\n"
            )
        }
    }
}

/// The other conversations to take context from, found by every word of `typed` in their title
/// (case and accents aside), the most recent first, `rows` at most: never the trash, the
/// conversation `here`, or one not named yet. One rule for the "+" menu's list and for `@`
/// (`mention`), in every interface.
pub fn others<'a>(
    list: impl IntoIterator<Item = &'a Meta>,
    here: Option<&str>,
    typed: &str,
    rows: usize,
) -> Vec<&'a Meta> {
    // Allocated: the words typed, folded once per call (a keystroke, never a frame).
    let words = crate::picks::filter_words(typed);
    // Borrowed: the list's metas, a few hundred at most, sorted once a call.
    let mut found: Vec<&Meta> = list
        .into_iter()
        .filter(|m| eligible(m, here))
        .filter(|m| {
            // Allocated: each title folded to be matched, once per call.
            let title = fold(&m.title);
            words.iter().all(|w| title.contains(w.as_str()))
        })
        .collect();
    found.sort_by_key(|m| std::cmp::Reverse(m.updated));
    found.truncate(rows);
    found
}

/// Whether conversation `m` may be offered to conversation `here`: never the trash, `here`, or one
/// not named yet.
pub(super) fn eligible(m: &Meta, here: Option<&str>) -> bool {
    m.trashed.is_none() && Some(m.id.as_str()) != here && !m.title.trim().is_empty()
}

/// The title as the file names it: a title made of spaces is untitled.
fn titled(title: &str) -> &str {
    match title.trim() {
        "" => super::context_untitled(),
        t => t,
    }
}

/// The name of conversation `title`'s context in `shape`, as its chip shows it.
pub(super) fn name(shape: Shape, title: &str) -> String {
    let name = match shape {
        Shape::Points => super::context_points_name(),
        Shape::View => super::context_view_name(),
    };
    // A title may hold what a file name cannot: only the chip shows this name.
    name.replace("{title}", &titled(title).replace(['/', '\\'], " "))
}

pub fn file(shape: Shape, title: &str, lines: &[String]) -> Option<Taken> {
    if lines.iter().all(String::is_empty) {
        return None;
    }
    // Allocated: the file's words, once, handed to the store.
    let mut text = head(shape, titled(title));
    for line in lines {
        text.push_str(line);
        text.push('\n');
    }
    Some(Taken {
        name: name(shape, title),
        text,
    })
}

/// Both attachment sizes share the provider handoff's whole-message selection.
pub(crate) fn from_journal(mem: &alpaa_memory::Memory, shape: Shape, title: &str) -> Option<Taken> {
    use crate::chat::native::{HANDOFF, HANDOFF_MAX, Reader, handoff};
    let budget = match shape {
        Shape::Points => HANDOFF,
        Shape::View => HANDOFF_MAX,
    };
    let text = handoff(mem, 0, mem.count(), budget, Reader::Aside);
    file(shape, title, &[text])
}

impl Engine {
    /// Conversation `from`'s context in `shape`, read on the engine's runtime (the conversation
    /// opened if it is not yet); None: it is gone, or no whole message fits. The answer
    /// comes through the future, which any executor may wait on.
    pub fn context(
        &self,
        from: &str,
        shape: Shape,
    ) -> impl Future<Output = Option<Taken>> + Send + 'static {
        let (tx, rx) = tokio::sync::oneshot::channel();
        // Shared with the task; the id copied for it.
        let (inner, from) = (Arc::clone(&self.inner), from.to_string());
        self.inner.rt.spawn(async move {
            // Copied: the title outlives the list's lock.
            let title = inner.convs.lock().get(&from).map(|m| m.title.clone());
            let taken = match (title, inner.chat(&from).await) {
                (Some(title), Some(chat)) => from_journal(&chat.mem, shape, &title),
                _ => None,
            };
            let _ = tx.send(taken);
        });
        async move { rx.await.ok().flatten() }
    }
}
