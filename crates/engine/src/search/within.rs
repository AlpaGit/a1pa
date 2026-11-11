//! One conversation's messages holding the words typed (the thread's find, Cmd/Ctrl+F): the whole
//! conversation, loaded or not, from the index, in the conversation's order. A branch's past is
//! its parent's, indexed there: it is looked up there, before the cut (and so on up).

use std::collections::{BTreeSet, HashMap};
use std::sync::Arc;
use std::sync::atomic::Ordering;

use super::index::{Fail, call};
use super::read;
use super::text::{Query, plain, searchable};
use crate::Inner;

/// The messages found in a conversation, by their first page, in order.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Within {
    pub messages: Vec<u64>,
    /// The index is still catching up with the journals: more messages may match.
    pub partial: bool,
}

/// The conversations whose pages `id` holds, each with the page it holds them below: its own
/// (all), its parent's before its cut, and so on up.
fn lineage(inner: &Inner, id: &str) -> Vec<(String, Option<u64>)> {
    let convs = inner.convs.lock();
    let mut out = vec![(id.to_string(), None)];
    let mut below: Option<u64> = None;
    let mut at = id.to_string();
    while let Some(p) = convs.get(&at).and_then(|m| m.parent.clone()) {
        if p.id == at || out.iter().any(|(c, _)| *c == p.id) {
            break;
        }
        below = Some(below.map_or(p.at, |b| b.min(p.at)));
        out.push((p.id.clone(), below));
        at = p.id;
    }
    out
}

pub(crate) async fn find_in(inner: &Arc<Inner>, id: &str, typed: &str) -> Within {
    let search = inner.search.clone();
    let partial = !search.caught_up.load(Ordering::Relaxed);
    if !searchable(typed) {
        return Within::default();
    }
    let typed = plain(typed).into_owned();
    let lineage = lineage(inner, id);
    let pages = call(&search, move |db| {
        let query = Query::new(db.words(&typed)?);
        if query.is_empty() {
            return Ok(Vec::new());
        }
        let numbers: HashMap<String, i64> = db
            .convs()?
            .into_iter()
            .map(|(no, id, _)| (id, no))
            .collect();
        let mut ranges = Vec::new();
        for (c, below) in &lineage {
            if let Some(&no) = numbers.get(c) {
                ranges.extend(db.ranges(no, *below));
            }
        }
        let rows = db.matches_in(&query.expr(true), &ranges)?;
        Ok(rows
            .into_iter()
            .filter_map(|r| db.locate(r).map(|(_, i)| i))
            .collect::<Vec<u64>>())
    })
    .await;
    let pages = match pages {
        Ok(pages) => pages,
        // Not answered (the index is made anew, or busy): said partial, so it is asked again.
        Err(Fail::Rebuild(why)) => {
            tracing::warn!("search index: {why}");
            search.damaged.store(true, Ordering::Relaxed);
            search.wake.notify_one();
            return Within {
                messages: Vec::new(),
                partial: true,
            };
        }
        Err(Fail::Later(why)) => {
            tracing::debug!("search: {why}");
            return Within {
                messages: Vec::new(),
                partial: true,
            };
        }
    };
    if pages.is_empty() {
        return Within {
            messages: Vec::new(),
            partial,
        };
    }
    // Two pages of one message: found once, at its first page.
    let messages = read::with(inner, id, false, move |r| {
        pages
            .into_iter()
            .map(|i| r.first(i))
            .collect::<BTreeSet<u64>>()
    })
    .await
    .unwrap_or_default();
    Within {
        messages: messages.into_iter().collect(),
        partial,
    }
}
