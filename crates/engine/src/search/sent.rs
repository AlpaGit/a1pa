//! The messages the user sent, whole, for the composer's history (`history`): with words typed,
//! the pages the index finds holding every one of them; with none, every page it holds. The index
//! knows pages, not who wrote them: the journals say which pages are the user's, read through the
//! cache of pages the search keeps. Conversations are read from the one used last, each from its
//! end, until the newest `limit` messages are known (a conversation last used before the
//! `limit`-th newest message found holds none newer), `LOOK` pages at most.

use std::cmp::Reverse;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::sync::atomic::Ordering;

use alpaa_core::Kind;

use super::find::{CAP, Owners, Page, read_pages};
use super::index::{Fail, call};
use super::read;
use super::text::{Query, plain, searchable};
use crate::Inner;

/// Pages looked at most for one look: the user's are a share of all of them.
const LOOK: usize = 4000;
/// Pages read from the journals at a time.
const ROUND: usize = 64;

/// Runs of page indexes, each from its first to its last.
type Runs = Vec<(u64, u64)>;

/// A message the user sent, whole.
pub(crate) struct Sent {
    pub conversation: String,
    pub date: i64,
    pub text: String,
}

/// The date of the `limit`-th newest message found; None: fewer found.
fn floor(found: &[Sent], limit: usize) -> Option<i64> {
    if found.len() < limit {
        return None;
    }
    // Allocated: the dates, a few dozen, once per message found.
    let mut dates: Vec<i64> = found.iter().map(|s| s.date).collect();
    dates.sort_unstable_by_key(|d| Reverse(*d));
    Some(dates[limit - 1])
}

/// The messages the user sent holding every word `typed` (nothing to look for: all of them), the
/// newest `limit` at most, the newest first; each text once (its newest), never one a1pa wrote for
/// a gesture, nor one whose own words do not hold what was typed (found by its files alone). And
/// whether more may come: the index is still catching up with the journals.
pub(crate) async fn sent(inner: &Arc<Inner>, typed: &str, limit: usize) -> (Vec<Sent>, bool) {
    let search = Arc::clone(&inner.search);
    let partial = !search.caught_up.load(Ordering::Relaxed);
    if limit == 0 {
        return (Vec::new(), partial);
    }
    // Owned: the words go to the index's thread.
    let words = plain(typed).into_owned();
    let rows = call(&search, move |db| {
        let convs = db.convs()?;
        // Each indexed conversation's pages to look at, as runs of page indexes.
        // Allocated: a few runs a conversation, once per look.
        let mut runs: HashMap<i64, Runs> = HashMap::new();
        if searchable(&words) {
            let query = Query::new(db.words(&words)?);
            if query.is_empty() {
                return Ok((runs, convs));
            }
            for r in db.matches(&query.expr(true), CAP)? {
                if let Some((no, i)) = db.locate(r) {
                    runs.entry(no).or_default().push((i, i));
                }
            }
        } else {
            for (no, _, _) in &convs {
                let pages = db
                    .ranges(*no, None)
                    .into_iter()
                    .filter_map(|(a, b)| Some((db.locate(a)?.1, db.locate(b)?.1)));
                runs.entry(*no).or_default().extend(pages);
            }
        }
        Ok((runs, convs))
    })
    .await;
    let (runs, convs) = match rows {
        Ok(rows) => rows,
        // Not answered (the index is made anew, or busy): said partial, so it is asked again.
        Err(Fail::Rebuild(why)) => {
            tracing::warn!("search index: {why}");
            search.damaged.store(true, Ordering::Relaxed);
            search.wake.notify_one();
            return (Vec::new(), true);
        }
        Err(Fail::Later(why)) => {
            tracing::debug!("search: {why}");
            return (Vec::new(), true);
        }
    };
    // Copied out of the list's lock: the journals are read after.
    let list = inner.convs.lock().list();
    // Borrowed views of the list and the index's conversations, built once per look.
    let ids: HashMap<i64, &str> = convs.iter().map(|(no, id, _)| (*no, id.as_str())).collect();
    let bases: HashMap<&str, u64> = convs.iter().map(|(_, id, b)| (id.as_str(), *b)).collect();
    let used: HashMap<&str, i64> = list.iter().map(|m| (m.id.as_str(), m.updated)).collect();
    let owners = Owners::new(&list, &bases);
    // The conversation used last first, each run in order.
    // Allocated: one entry an indexed conversation, once per look.
    let mut order: Vec<(i64, &str, Runs)> = runs
        .into_iter()
        .filter_map(|(no, mut pages)| {
            let id = *ids.get(&no)?;
            pages.sort_unstable();
            Some((*used.get(id)?, id, pages))
        })
        .collect();
    order.sort_by_key(|(at, _, _)| Reverse(*at));

    // Allocated: the messages found, a few dozen; each text's words once, by where it is.
    let mut found: Vec<Sent> = Vec::new();
    let mut texts: HashMap<String, usize> = HashMap::new();
    let mut shown = HashSet::new();
    let mut looked = 0;
    'convs: for (at, id, pages) in &order {
        let mut low = floor(&found, limit);
        if low.is_some_and(|low| *at < low) || looked >= LOOK {
            break;
        }
        let mut newest_first = pages.iter().rev().flat_map(|&(a, b)| (a..=b).rev());
        loop {
            // Allocated: a round's page indexes.
            let round: Vec<u64> = newest_first
                .by_ref()
                .take(ROUND.min(LOOK - looked))
                .collect();
            if round.is_empty() {
                break;
            }
            looked += round.len();
            read_pages(inner, round.iter().map(|&i| (i, *id))).await;
            for &i in &round {
                let Some(page) = search.pages.lock().get(id, i) else {
                    continue;
                };
                // Dates only fall from here on in this conversation: nothing newer in it.
                if low.is_some_and(|low| page.date < low) {
                    continue 'convs;
                }
                // The user's words, each message once (two of its pages may hold the words).
                if page.kind != Kind::User || !shown.insert((*id, page.first)) {
                    continue;
                }
                let Some(owner) = owners.owner(id, i) else {
                    continue;
                };
                let Some(text) = whole(inner, id, &page, i).await else {
                    continue;
                };
                let own = crate::history::words(&text);
                if own.is_empty() || crate::history::by_a1pa(own) || !holds(own, &text, typed) {
                    continue;
                }
                if let Some(&k) = texts.get(own) {
                    if found[k].date < page.date {
                        found[k].date = page.date;
                        // Owned: the answer names the conversation.
                        found[k].conversation = owner.to_string();
                    }
                    continue;
                }
                // Owned: the key outlives the text, moved into the answer just after.
                texts.insert(own.to_string(), found.len());
                found.push(Sent {
                    // Owned: the answer names the conversation.
                    conversation: owner.to_string(),
                    date: page.date,
                    text,
                });
                low = floor(&found, limit);
            }
            if looked >= LOOK {
                break 'convs;
            }
        }
    }
    found.sort_by_key(|s| Reverse(s.date));
    found.truncate(limit);
    (found, partial)
}

/// Whether a message's own words `own` hold `typed`, as the index found its whole text `text`
/// holding it: a message found by its files alone is not; one the index found while the words
/// folded here say no (two ways of folding a letter) is.
pub(crate) fn holds(own: &str, text: &str, typed: &str) -> bool {
    super::excerpt(own, typed).is_some() || super::excerpt(text, typed).is_none()
}

/// The whole text of the message whose page `i` of conversation `id` is `page`: that page's when
/// it is the message's only one, else all its pages, read from the journal.
async fn whole(inner: &Arc<Inner>, id: &str, page: &Page, i: u64) -> Option<String> {
    if page.first == i && !page.more {
        // Copied: the cache keeps its page.
        return Some(page.text.clone());
    }
    let first = page.first;
    read::with(inner, id, false, move |r| {
        // Allocated: the message's pages joined, once (a message over one page is rare).
        let mut text = String::new();
        let mut k = first;
        loop {
            let root = r.page(k).ok()??;
            text.push_str(&root.text);
            if !root.more {
                return Some(text);
            }
            k += 1;
        }
    })
    .await
    .flatten()
}
