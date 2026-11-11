//! Context from another conversation, joined to the message being written: what that
//! conversation's memory says of it, read without a model call, as a text file of the draft.
//! Its key points are the highest summaries built, down from its roots (a few KB that cover it
//! whole); its whole view is the view its turns read (64 to 128 KB). The file goes as any text
//! file does: whole in a turn, by its path to a coding agent past the size it reads by path
//! (`attach::BY_PATH`). It is an ordinary message of the user's, logged as it is: the memory of
//! the conversation it goes to does not change its ways (docs/MEMORY.md).

use std::future::Future;
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::Engine;
use crate::conversations::Meta;
use crate::search::fold;

/// Which of a conversation's memory goes. Copied: a plain tag; its name travels to the host.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Shape {
    /// The highest summaries built: a few lines a tree level apart, over the whole conversation.
    Points,
    /// The view its turns read.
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
            "Key points of the conversation \"{title}\", from its memory, oldest first:\n\n"
        ),
        Shape::View => {
            format!("The conversation \"{title}\" as its memory holds it, oldest first:\n\n")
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

/// The file made of `lines`, the memory's lines of conversation `title`; None when they say
/// nothing (nothing summarized yet, or Smart-Compact off, which builds nothing).
pub fn file(shape: Shape, title: &str, lines: &[String]) -> Option<Taken> {
    if lines.is_empty() {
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

impl Engine {
    /// Conversation `from`'s context in `shape`, read on the engine's runtime (the conversation
    /// opened if it is not yet); None: it is gone, or its memory says nothing yet. The answer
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
                (Some(title), Some(chat)) => {
                    file(shape, &title, &chat.mem.lines_for(shape == Shape::Points))
                }
                _ => None,
            };
            let _ = tx.send(taken);
        });
        async move { rx.await.ok().flatten() }
    }
}
