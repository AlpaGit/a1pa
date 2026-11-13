//! Going to a message: the messages the user sent in one conversation (the branch shown: a branch
//! holds its parent's past, before its cut), the newest first, for a list that opens the thread
//! on the one chosen, copies it or edits it (a branch once sent). With nothing typed, the latest,
//! read from the conversation's end; with words, every message of the conversation holding them,
//! found by the search index (`search::find_in`), the conversation's whole past included. A row
//! carries what it shows, never the message's text: copying or editing one reads it then
//! (`Engine::sent_text`).

pub mod said;
#[cfg(test)]
mod tests;

use std::ops::Range;
use std::sync::Arc;

use alpaa_core::Kind;
use alpaa_memory::Root;
use serde::{Deserialize, Serialize};

use crate::search::read::Reader;
use crate::{Engine, Inner};

/// What one look shows at most.
pub const LIMIT: usize = 100;

/// Pages read at most for one look: a coding agent's turns hold many steps between two of the
/// user's messages, and an older message is found by its words (the index holds it).
const LOOK: u64 = 8000;

/// A message the user sent in the conversation, as its row shows it. Cloned: an answer travels
/// to the front end that asked (serialized to a client of the host, copied to the window's
/// thread).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Sent {
    /// Its first page: where the thread opens.
    pub first: u64,
    /// Milliseconds since the Unix epoch.
    pub date: i64,
    /// An excerpt on one line of its own words (its files left out) around the first word found,
    /// cut with "…", and the byte ranges of the words found in it; empty for a message of files
    /// or pictures alone (`said::row` words those).
    pub snippet: String,
    pub found: Vec<Range<usize>>,
    /// The names of the files it ends with, as it was sent.
    pub files: Vec<String>,
    /// The pictures it holds.
    pub images: u32,
}

/// One look's answer: the newest first. Cloned as `Sent` is.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Sents {
    pub items: Vec<Sent>,
    /// The index is still catching up with the journals: more messages may come.
    pub partial: bool,
    /// Older messages may hold what was looked for: the look stopped before the conversation's
    /// start (nothing typed), or before its oldest match (`LIMIT` or `LOOK` reached).
    pub older: bool,
}

/// Whether words typed are looked for (two letters or digits at least); fewer show the latest
/// messages, as nothing typed does.
pub fn looks_for(typed: &str) -> bool {
    crate::search::searchable(typed)
}

/// A message's row for words `typed`, from its pages' text joined and its pictures: its own words
/// holding every word typed (as the index found its whole text holding them, `search::holds`;
/// never by its files alone); with nothing typed, its files' names or its pictures when it has no
/// words. None for a message a1pa wrote for a gesture (the answers to the agent's questions, the
/// plan carried out): the user never typed it.
fn row(first: u64, date: i64, text: &str, images: u32, typed: &str) -> Option<Sent> {
    if crate::history::by_a1pa(text) {
        return None;
    }
    let own = crate::history::words(text);
    let searched = looks_for(typed);
    if searched && (own.is_empty() || !crate::search::holds(own, text, typed)) {
        return None;
    }
    let (snippet, found) = match own.is_empty() {
        true => (String::new(), Vec::new()),
        false => crate::search::excerpt(own, typed).or_else(|| crate::search::excerpt(own, ""))?,
    };
    let files = crate::sent_files::split(text).map_or_else(Vec::new, |s| {
        // Owned: the names travel with the row (a few short names).
        s.files
            .iter()
            .map(|f| text[f.name.clone()].to_string())
            .collect()
    });
    if snippet.is_empty() && files.is_empty() && images == 0 {
        return None;
    }
    Some(Sent {
        first,
        date,
        snippet,
        found,
        files,
        images,
    })
}

/// The rest of a message whose first page is `page`, read on from page `at`: its text joined,
/// its pictures counted, and the pages read; None if a page does not read.
fn rest(r: &Reader, page: Root, at: u64, count: u64) -> Option<(String, u32, u64)> {
    let mut images = page.images.len() as u32;
    let mut text = page.text;
    let (mut more, mut k) = (page.more, at);
    while more && k < count {
        let next = r.page(k).ok()??;
        // Grown in place: a message over one page is rare.
        text.push_str(&next.text);
        images += next.images.len() as u32;
        more = next.more;
        k += 1;
    }
    Some((text, images, k - at))
}

/// The user's messages read from the conversation's end, `limit` at most, `LOOK` pages at most:
/// each page read once, the text of a message joined only when it is the user's.
fn latest(r: &Reader, limit: usize) -> Sents {
    let count = r.count();
    // Allocated: the rows shown, `limit` at most.
    let mut items = Vec::new();
    let (mut k, mut looked) = (count, 0u64);
    // A page read while looking for where the message after it starts: the next one's last.
    let mut carried: Option<(u64, Root)> = None;
    while k > 0 && items.len() < limit && looked < LOOK {
        let last = k - 1;
        let page = match carried.take() {
            Some((i, p)) if i == last => p,
            _ => {
                looked += 1;
                match r.page(last) {
                    Ok(Some(p)) => p,
                    _ => {
                        k = last;
                        continue;
                    }
                }
            }
        };
        let user = page.kind == Kind::User;
        // Its pages, newest last: kept only for the user's message.
        // Allocated: a page or two, for a message of the user's only.
        let mut pages: Vec<Root> = Vec::new();
        let mut first = last;
        let mut end = page;
        // The whole message, however many pages it has: a row never starts mid-message.
        while first > 0 {
            looked += 1;
            match r.page(first - 1) {
                Ok(Some(prev)) if prev.more => {
                    if user {
                        pages.push(std::mem::replace(&mut end, prev));
                    } else {
                        end = prev;
                    }
                    first -= 1;
                }
                Ok(Some(prev)) => {
                    carried = Some((first - 1, prev));
                    break;
                }
                _ => break,
            }
        }
        k = first;
        if !user {
            continue;
        }
        let date = end.date;
        let mut images = end.images.len() as u32;
        let mut text = end.text;
        for p in pages.into_iter().rev() {
            // Grown in place: a message over one page is rare.
            text.push_str(&p.text);
            images += p.images.len() as u32;
        }
        items.extend(row(first, date, &text, images, ""));
    }
    Sents {
        items,
        partial: false,
        older: k > 0,
    }
}

/// The user's messages among `firsts` (messages holding `typed`, in order), the newest first,
/// `limit` at most, `LOOK` pages read at most (the text of a message joined only when it is the
/// user's); and whether older ones were left unread.
fn matching(r: &Reader, firsts: &[u64], typed: &str, limit: usize) -> (Vec<Sent>, bool) {
    let count = r.count();
    // Allocated: the rows shown, `limit` at most.
    let mut items = Vec::new();
    let mut looked = 0u64;
    for &first in firsts.iter().rev() {
        if items.len() >= limit || looked >= LOOK {
            return (items, true);
        }
        looked += 1;
        let Ok(Some(page)) = r.page(first) else {
            continue;
        };
        if page.kind != Kind::User {
            continue;
        }
        let date = page.date;
        let Some((text, images, read)) = rest(r, page, first + 1, count) else {
            continue;
        };
        looked += read;
        items.extend(row(first, date, &text, images, typed));
    }
    (items, false)
}

impl Inner {
    async fn sent_in(self: &Arc<Self>, id: String, typed: String, limit: usize) -> Sents {
        // The conversation shown, opened as showing it opens it (a branch not forked yet forks
        // now: it holds its parent's past through its memory).
        if limit == 0 || self.chat(&id).await.is_none() {
            return Sents::default();
        }
        if !looks_for(&typed) {
            return crate::search::read::with(self, &id, false, move |r| latest(r, limit))
                .await
                .unwrap_or_default();
        }
        let within = crate::search::find_in(self, &id, &typed).await;
        let partial = within.partial;
        let firsts = within.messages;
        let (items, older) = crate::search::read::with(self, &id, false, move |r| {
            matching(r, &firsts, &typed, limit)
        })
        .await
        .unwrap_or_default();
        Sents {
            items,
            partial,
            older,
        }
    }

    async fn sent_text(self: &Arc<Self>, id: String, first: u64) -> Option<String> {
        self.chat(&id).await?;
        crate::search::read::with(self, &id, false, move |r| {
            if r.first(first) != first {
                return None;
            }
            let page = r.page(first).ok()??;
            if page.kind != Kind::User {
                return None;
            }
            rest(r, page, first + 1, r.count()).map(|(text, _, _)| text)
        })
        .await
        .flatten()
    }
}

impl Engine {
    /// The messages the user sent in conversation `id` (its branch's past included), holding
    /// every word of `typed` (nothing to look for: the latest), `limit` at most, the newest first.
    /// Runs on the engine's runtime; the answer comes through the future.
    pub fn sent_in(
        &self,
        id: &str,
        typed: &str,
        limit: usize,
    ) -> impl Future<Output = Sents> + Send + 'static {
        let (tx, rx) = tokio::sync::oneshot::channel();
        // Shared with the look, and the id and the words copied for it, which outlive this call.
        let (inner, id, typed) = (Arc::clone(&self.inner), id.to_string(), typed.to_string());
        self.inner.rt.spawn(async move {
            let _ = tx.send(inner.sent_in(id, typed, limit).await);
        });
        async move { rx.await.unwrap_or_default() }
    }

    /// The text, as it was logged, of the user's message whose first page is `first` in
    /// conversation `id` (to copy it or edit it); None: no such message of the user's, or it does
    /// not read.
    pub fn sent_text(
        &self,
        id: &str,
        first: u64,
    ) -> impl Future<Output = Option<String>> + Send + 'static {
        let (tx, rx) = tokio::sync::oneshot::channel();
        // Shared with the read, and the id copied for it, which outlive this call.
        let (inner, id) = (Arc::clone(&self.inner), id.to_string());
        self.inner.rt.spawn(async move {
            let _ = tx.send(inner.sent_text(id, first).await);
        });
        async move { rx.await.ok().flatten() }
    }
}
