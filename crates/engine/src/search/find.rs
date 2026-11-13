//! A query's hits: the index says which pages hold every word typed; each goes to the
//! conversation the user would look in (a branch shares its parent's past, the trash is left
//! out); the best ones are read from the journals for their snippets.

use std::cmp::Reverse;
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::Arc;
use std::sync::atomic::Ordering;

use alpaa_core::Kind;

use super::index::{Fail, call};
use super::text::{Query, plain, searchable, snippet};
use super::{Found, Hit, read};
use crate::Inner;
use crate::conversations::Meta;

/// Rows taken at most from the index for one query: the last ones indexed.
pub(super) const CAP: usize = 20_000;
/// Hits read beyond those asked for: two pages of one message show once.
const SLACK: usize = 8;
/// Bytes of text kept from the pages read for snippets.
const KEEP: usize = 4 << 20;

pub(super) struct Page {
    pub kind: Kind,
    pub date: i64,
    /// The first page of its message.
    pub first: u64,
    /// More pages of its message follow.
    pub more: bool,
    pub text: String,
}

/// Pages read lately, by conversation and index (they never change: the journals only grow).
#[derive(Default)]
pub(super) struct Pages {
    /// By conversation, then index: a lookup borrows the conversation's id.
    map: HashMap<String, HashMap<u64, Arc<Page>>>,
    order: VecDeque<(String, u64)>,
    bytes: usize,
}

impl Pages {
    pub(super) fn get(&self, id: &str, i: u64) -> Option<Arc<Page>> {
        // Shared: the page outlives the cache's lock.
        self.map.get(id)?.get(&i).map(Arc::clone)
    }

    pub(super) fn put(&mut self, id: &str, i: u64, page: Page) {
        self.bytes += page.text.len();
        // Owned: the cache keeps the id once per conversation, and once per page in its order.
        let pages = self.map.entry(id.to_string()).or_default();
        // Shared: handed to each look that reads it.
        if let Some(old) = pages.insert(i, Arc::new(page)) {
            self.bytes -= old.text.len();
        } else {
            self.order.push_back((id.to_string(), i));
        }
        while self.bytes > KEEP
            && let Some((c, k)) = self.order.pop_front()
        {
            let Some(pages) = self.map.get_mut(&c) else {
                continue;
            };
            if let Some(p) = pages.remove(&k) {
                self.bytes -= p.text.len();
            }
            if pages.is_empty() {
                self.map.remove(&c);
            }
        }
    }

    pub(super) fn clear(&mut self) {
        *self = Pages::default();
    }
}

/// Which conversations hold a message: its own, and the branches cut after it (theirs too). Only
/// conversations with a journal in the index count, each branch at its real cut.
pub(super) struct Owners<'a> {
    metas: HashMap<&'a str, &'a Meta>,
    branches: HashMap<&'a str, Vec<(&'a str, u64)>>,
}

impl<'a> Owners<'a> {
    /// `bases`: each indexed conversation's first own message.
    pub(super) fn new(list: &'a [Meta], bases: &HashMap<&str, u64>) -> Owners<'a> {
        let mut branches: HashMap<&str, Vec<(&str, u64)>> = HashMap::new();
        for m in list {
            if let Some(p) = m.parent.as_ref().filter(|p| p.id != m.id)
                && let Some(&base) = bases.get(m.id.as_str())
            {
                branches
                    .entry(p.id.as_str())
                    .or_default()
                    .push((m.id.as_str(), base));
            }
        }
        Owners {
            metas: list
                .iter()
                .filter(|m| bases.contains_key(m.id.as_str()))
                .map(|m| (m.id.as_str(), m))
                .collect(),
            branches,
        }
    }

    /// Where to show message `i` of conversation `id`: of the conversations holding it and not
    /// in the trash, the one used last. None: all are in the trash, or gone.
    pub(super) fn owner(&self, id: &'a str, i: u64) -> Option<&'a str> {
        let mut best: Option<(&str, i64)> = None;
        let mut seen = HashSet::new();
        let mut stack = vec![id];
        while let Some(c) = stack.pop() {
            if !seen.insert(c) {
                continue;
            }
            if let Some(m) = self.metas.get(c)
                && m.trashed.is_none()
                && best.is_none_or(|(_, u)| m.updated > u)
            {
                best = Some((c, m.updated));
            }
            for &(b, base) in self.branches.get(c).into_iter().flatten() {
                if i < base {
                    stack.push(b);
                }
            }
        }
        best.map(|(c, _)| c)
    }
}

/// Pages `wanted` (an index, a conversation) not in the search's cache, read from their journals
/// into it, one conversation at a time.
pub(super) async fn read_pages<'a>(
    inner: &Arc<Inner>,
    wanted: impl IntoIterator<Item = (u64, &'a str)>,
) {
    let search = &inner.search;
    // Allocated: the pages missing, by conversation, as many as asked at most.
    let mut missing: HashMap<&str, Vec<u64>> = HashMap::new();
    {
        let pages = search.pages.lock();
        for (i, id) in wanted {
            if pages.get(id, i).is_none() {
                missing.entry(id).or_default().push(i);
            }
        }
    }
    for (id, wanted) in missing {
        let read = read::with(inner, id, false, move |r| {
            wanted
                .into_iter()
                .filter_map(|i| {
                    let root = r.page(i).ok()??;
                    let page = Page {
                        kind: root.kind,
                        date: root.date,
                        first: r.first(i),
                        more: root.more,
                        text: root.text,
                    };
                    Some((i, page))
                })
                // Allocated: the pages read, handed back to the runtime's thread.
                .collect::<Vec<_>>()
        })
        .await
        .unwrap_or_default();
        let mut pages = search.pages.lock();
        for (i, page) in read {
            pages.put(id, i, page);
        }
    }
}

/// The messages holding every word typed, `limit` at most, the best first: every word found
/// whole before words found as prefixes only, then the most recent.
pub(crate) async fn find(inner: &Arc<Inner>, typed: &str, limit: usize) -> Found {
    let search = inner.search.clone();
    let partial = !search.caught_up.load(Ordering::Relaxed);
    let none = Found {
        hits: Vec::new(),
        partial,
    };
    if !searchable(typed) || limit == 0 {
        return none;
    }
    let typed = plain(typed).into_owned();
    let rows = call(&search, move |db| {
        let query = Query::new(db.words(&typed)?);
        if query.is_empty() {
            return Ok(None);
        }
        let all = db.matches(&query.expr(true), CAP)?;
        let whole: HashSet<i64> = if query.has_prefixes() {
            db.matches(&query.expr(false), CAP)?.into_iter().collect()
        } else {
            all.iter().copied().collect()
        };
        // Newest first; every word whole first.
        let mut located: Vec<(bool, i64, u64)> = all
            .iter()
            .filter_map(|&r| {
                let (no, i) = db.locate(r)?;
                Some((!whole.contains(&r), no, i))
            })
            .collect();
        located.sort_by_key(|&(loose, _, _)| loose);
        Ok(Some((query, located, db.convs()?)))
    })
    .await;
    let (query, located, convs) = match rows {
        Ok(Some(rows)) => rows,
        Ok(None) => return none,
        Err(Fail::Rebuild(why)) => {
            tracing::warn!("search index: {why}");
            search.damaged.store(true, Ordering::Relaxed);
            search.wake.notify_one();
            return none;
        }
        Err(Fail::Later(why)) => {
            tracing::debug!("search: {why}");
            return none;
        }
    };

    let list = inner.convs.lock().list();
    let ids: HashMap<i64, &str> = convs.iter().map(|(no, id, _)| (*no, id.as_str())).collect();
    let bases: HashMap<&str, u64> = convs.iter().map(|(_, id, b)| (id.as_str(), *b)).collect();
    let owners = Owners::new(&list, &bases);
    let picked: Vec<(bool, u64, &str)> = located
        .iter()
        .filter_map(|&(loose, no, i)| Some((loose, i, owners.owner(ids.get(&no)?, i)?)))
        .take(limit + SLACK)
        .collect();

    // Their pages, from the journals, one conversation at a time.
    read_pages(inner, picked.iter().map(|&(_, i, id)| (i, id))).await;

    let mut hits: Vec<(bool, Hit)> = Vec::with_capacity(limit);
    let mut shown = HashSet::new();
    for (loose, i, id) in picked {
        let Some(page) = search.pages.lock().get(id, i) else {
            continue;
        };
        // Two pages of one message: shown once.
        if !shown.insert((id, page.first)) {
            continue;
        }
        let (snippet, found) = snippet(&page.text, &query);
        hits.push((
            loose,
            Hit {
                conversation: id.to_string(),
                index: page.first,
                kind: page.kind,
                date: page.date,
                snippet,
                found,
            },
        ));
        if hits.len() == limit {
            break;
        }
    }
    hits.sort_by_key(|(loose, h)| (*loose, Reverse(h.date)));
    Found {
        hits: hits.into_iter().map(|(_, h)| h).collect(),
        partial,
    }
}
