//! `ls` and `logs` with no engine to ask (none runs on the data folder, or another build holds
//! it): read only from the data folder, as it is on disk. Nothing is started, written, created
//! or locked: the conversations' metas are read as they are, a journal from its end with no lock
//! (`alpaa_memory::store::messages_back`). What only a running engine knows (a turn at work, one
//! waiting to ask again) is not there: every conversation rests.

use std::collections::BTreeMap;
use std::path::Path;

use alpaa_memory::Root;

use super::{Logged, TAIL_MAX, tail_of};
use crate::config::Paths;
use crate::conversations::{Meta, Parent};

/// Every conversation's meta on disk, the trash included; one that does not read is left out.
pub fn conversations(paths: &Paths) -> Vec<Meta> {
    let Ok(entries) = std::fs::read_dir(paths.conversations()) else {
        return Vec::new();
    };
    entries
        .flatten()
        .filter_map(|e| {
            let bytes = std::fs::read(e.path().join("meta.json")).ok()?;
            serde_json::from_slice::<Meta>(&bytes).ok()
        })
        // Allocated: the metas read, once per command.
        .collect()
}

/// The last `n` messages of conversation `id` (`TAIL_MAX` at most), each from its first page to
/// its last, the oldest first, as `logs` says them with an engine. None: no such conversation, or
/// it is in the trash.
pub fn tail(paths: &Paths, id: &str, n: u64) -> Option<Vec<Logged>> {
    // An id names a folder of the conversations' folder, never a path elsewhere.
    if Path::new(id).file_name().is_none_or(|f| f != id) {
        return None;
    }
    let dir = paths.conversations().join(id);
    let bytes = std::fs::read(dir.join("meta.json")).ok()?;
    let meta = serde_json::from_slice::<Meta>(&bytes).ok()?;
    if meta.trashed.is_some() {
        return None;
    }
    // Enough pages to say `n` messages from their first page: past the end of the message before
    // them, which says where they start.
    let want = n.clamp(1, TAIL_MAX) + 1;
    // Allocated: the pages read, the last ones only, once per command.
    let (mut pages, mut ends) = (BTreeMap::new(), 0u64);
    // A branch's own pages first, then its past in its parent's journal, and so on up
    // (`chat::past`): each journal below the cut of the one read before it.
    let past = meta.parent.or(meta.forked).map(|p| p.id);
    let (mut at, mut parent, mut below) = (dir, past, u64::MAX);
    loop {
        let cut = alpaa_memory::base_of(&at).ok().flatten();
        let first = cut.unwrap_or(0);
        let read = alpaa_memory::store::messages_back(&at, |i, rec| {
            let i = first + i;
            if i >= below {
                return true;
            }
            if !rec.more {
                ends += 1;
            }
            pages.insert(i, Root::from_record(i, rec));
            ends <= want
        });
        // Nothing is written for it, a log line neither: a journal not made yet reads as empty.
        if let Err(e) = read {
            tracing::debug!("logs: reading conversation {id} with no engine: {e}");
        }
        let (Some(cut), Some(up)) = (cut, parent.take()) else {
            break;
        };
        if ends > want || cut == 0 {
            break;
        }
        at = paths.conversations().join(&up);
        parent = past_parent(&at).map(|p| p.id);
        below = cut;
    }
    let count = pages.keys().next_back().map_or(0, |last| last + 1);
    let lowest = pages.keys().next().copied().unwrap_or(0);
    // Stopped before the journal's start: the lowest page read ends a message whose first pages
    // were not read.
    let stopped = ends > want;
    let said = tail_of(
        count,
        // Copied: one page, as a memory answers it.
        |i| pages.get(&i).cloned(),
        |a, b| {
            // Allocated: one message's text, its pages joined.
            let mut text = String::new();
            for i in a..b {
                match pages.get(&i) {
                    Some(p) => text.push_str(&p.text),
                    None => text.push_str(alpaa_memory::text::LOST),
                }
            }
            text
        },
        n,
    );
    // The messages read in full: never one whose first pages lie before what was read.
    Some(
        said.into_iter()
            .filter(|l| !(stopped && l.id <= lowest))
            .collect(),
    )
}

/// The parent of the journal in `dir`, and where it was cut from it: its meta's, or what a kept
/// journal says of itself.
pub(crate) fn past_parent(dir: &Path) -> Option<Parent> {
    match std::fs::read(dir.join("meta.json")) {
        Ok(bytes) => {
            let meta = serde_json::from_slice::<Meta>(&bytes).ok()?;
            meta.parent.or(meta.forked)
        }
        Err(_) => {
            let bytes = std::fs::read(dir.join(crate::chat::past::PAST)).ok()?;
            serde_json::from_slice::<crate::chat::past::Past>(&bytes)
                .ok()?
                .parent
        }
    }
}
