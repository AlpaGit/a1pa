//! The composer's history (Ctrl+R): the messages the user sent, from any conversation, found by
//! the search index (`search::sent`), and the texts cleared from a field, kept so they come back
//! the same way (AGENTS.md §3: what was typed is never lost). What is recalled goes back into the
//! field after what it holds, never over it; a sent message comes back as its words, its files
//! left with it.

mod cleared;
pub mod said;
#[cfg(test)]
mod tests;

use std::ops::Range;
use std::sync::Arc;

use serde::{Deserialize, Serialize};

pub(crate) use cleared::Cleared;

use crate::{Engine, Inner};

/// What one look shows at most.
pub const LIMIT: usize = 30;

/// Characters a text cleared from a field holds at least to be kept: a word or two typed and
/// taken back is not worth recalling.
pub const CLEARED_MIN: usize = 20;

/// A text that comes back to a field.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Recalled {
    /// The words as they come back: a sent message's own, its files left out.
    pub text: String,
    /// When it was sent, or cleared; milliseconds since the Unix epoch.
    pub date: i64,
    /// The conversation it was sent in; None: cleared from a field.
    pub from: Option<String>,
    /// An excerpt on one line around the first word found, cut with "…", and the byte ranges of
    /// the words found in it.
    pub snippet: String,
    pub found: Vec<Range<usize>>,
}

/// One look's answer: the newest first.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Recall {
    pub items: Vec<Recalled>,
    /// The index is still catching up with the journals: more messages may come.
    pub partial: bool,
}

/// A sent message's own words, as the field held them: its files (joined after its words,
/// `sent_files`) left out, and the blanks sending takes away (`conversations::as_sent`: the
/// first line's indent stays).
pub(crate) fn words(text: &str) -> &str {
    let own = crate::sent_files::split(text).map_or(text, |s| &text[..s.words]);
    crate::conversations::as_sent(own)
}

/// Whether a1pa wrote a user's message for a gesture (the answers to the agent's questions, the
/// plan carried out): the user never typed it, it is not theirs to recall.
pub(crate) fn by_a1pa(text: &str) -> bool {
    if crate::questions::said::read(alpaa_core::Kind::User, text).is_some() {
        return true;
    }
    // The plan carried out, in either language: its words around the message's number.
    crate::plus::said::WORDS
        .iter()
        .filter(|(name, _, _)| *name == "plan_run_message")
        .flat_map(|(_, fr, en)| [fr, en])
        .any(|said| {
            let Some((head, tail)) = said.split_once("{id}") else {
                return false;
            };
            text.strip_prefix(head)
                .and_then(|rest| rest.strip_suffix(tail))
                .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
        })
}

/// What goes between what a field holds and a text that comes back after it (a draft put aside,
/// one recalled): nothing in an empty field, a blank line otherwise. The same in every interface.
pub fn joiner(field: &str) -> &'static str {
    match field.trim().is_empty() {
        true => "",
        false => "\n\n",
    }
}

/// A text that comes back to a field holding `field`: after it, never over it (`joiner`).
pub fn joined(field: &str, back: &str) -> String {
    match joiner(field) {
        // Owned: the field's new text.
        "" => back.to_string(),
        between => format!("{field}{between}{back}"),
    }
}

/// The texts cleared `cleared` (newest last) and the messages `sent` (each holding what was
/// typed, `search::sent`), as one look shows them for `typed`: each text once (its newest), the
/// newest first, as a shell's history finds them; `limit` at most. A cleared text holds every
/// word typed; a sent message the index found is shown even when the words folded here do not
/// find it (its start, nothing marked).
fn merged(
    sent: Vec<crate::search::Sent>,
    cleared: Vec<(i64, Arc<str>)>,
    typed: &str,
    limit: usize,
) -> Vec<Recalled> {
    // Allocated: the texts shown, `limit` and the cleared ones at most.
    let mut out: Vec<Recalled> = Vec::new();
    // Borrowed, sent and cleared alike: only what is shown is copied, below.
    let sent = sent
        .iter()
        .map(|s| (s.date, s.text.as_str(), Some(s.conversation.as_str())));
    let cleared = cleared.iter().rev().map(|(at, text)| (*at, &**text, None));
    for (date, text, from) in sent.chain(cleared) {
        let own = words(text);
        if own.is_empty() {
            continue;
        }
        let excerpt = crate::search::excerpt(own, typed).or_else(|| {
            from.is_some()
                .then(|| crate::search::excerpt(own, ""))
                .flatten()
        });
        let Some((snippet, found)) = excerpt else {
            continue;
        };
        if let Some(k) = out.iter().position(|r| r.text == own) {
            if out[k].date >= date {
                continue;
            }
            out.remove(k);
        }
        out.push(Recalled {
            // Owned: the answer carries the words; most messages are one page.
            text: own.to_string(),
            date,
            // Owned: the answer names the conversation.
            from: from.map(str::to_string),
            snippet,
            found,
        });
    }
    out.sort_by_key(|r| std::cmp::Reverse(r.date));
    out.truncate(limit);
    out
}

impl Inner {
    async fn recall(self: &Arc<Self>, typed: &str, limit: usize) -> Recall {
        let (sent, partial) = crate::search::sent(self, typed, limit).await;
        let items = merged(sent, self.cleared.texts(), typed, limit);
        Recall { items, partial }
    }
}

impl Engine {
    /// The messages the user sent, from any conversation, and the texts cleared from a field,
    /// holding every word of `typed` (nothing to look for: the latest), `limit` at most, the
    /// newest first. Runs on the engine's runtime; the answer comes through the future.
    pub fn recall(
        &self,
        typed: &str,
        limit: usize,
    ) -> impl Future<Output = Recall> + Send + 'static {
        let (tx, rx) = tokio::sync::oneshot::channel();
        // Shared with the look, and the words copied for it, which outlive this call.
        let (inner, typed) = (Arc::clone(&self.inner), typed.to_string());
        self.inner.rt.spawn(async move {
            let _ = tx.send(inner.recall(&typed, limit).await);
        });
        async move { rx.await.unwrap_or_default() }
    }

    /// A text the user cleared from a field: kept for the history when it holds `CLEARED_MIN`
    /// characters or more (fewer: nothing to keep), off the caller's thread.
    pub fn keep_cleared(&self, text: String) {
        // Shared with the blocking pool, which writes the list past this call.
        let inner = Arc::clone(&self.inner);
        self.inner
            .rt
            .spawn_blocking(move || inner.cleared.keep(text));
    }
}
