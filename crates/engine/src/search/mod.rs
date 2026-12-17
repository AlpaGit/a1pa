//! Search in what was said (AGENTS.md §3: the palette also searches the messages): an index of
//! the user's and the agent's words (and, from imported chats, the other AI's and their notes),
//! derived from the journals and never read by the model (docs/STORAGE.md §3.8).
//!
//! - `db`: the SQLite FTS5 index, without a copy of any text.
//! - `index`: keeping it current in the background; made anew on its own when lost or damaged.
//! - `read`: a conversation's journal, open or not.
//! - `find`: a query's hits, their snippets read from the journals.
//! - `within`: one conversation's messages holding the words typed (the thread's find).
//! - `sent`: the messages the user sent, whole (the composer's history).
//! - `text`: words typed, folding, snippets.
//!
//! Branches: a branch's messages before its cut are its parent's, indexed once, under the
//! parent; a hit there goes to the conversation the user would look in (§`find`).

mod db;
mod find;
mod index;
pub(crate) mod read;
mod sent;
#[cfg(test)]
mod tests;
mod text;
mod within;

use std::ops::Range;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use alpaa_core::Kind;
use parking_lot::Mutex;
use tokio::sync::Notify;

pub(crate) use find::find;
pub(crate) use sent::{Sent, holds, sent};
pub(crate) use text::{excerpt, searchable};
pub use text::{fold, matches};
pub use within::Within;
pub(crate) use within::find_in;

use crate::Inner;

/// A message that holds what was looked for.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Hit {
    pub conversation: String,
    /// The message's first page in the conversation's log.
    pub index: u64,
    pub kind: Kind,
    /// Milliseconds since the Unix epoch.
    pub date: i64,
    /// An excerpt on one line around the first word found, cut with "…".
    pub snippet: String,
    /// Byte ranges of `snippet` holding the words found, to emphasize.
    pub found: Vec<Range<usize>>,
}

/// A search's answer: the best hits first (every word whole before prefixes only, then the most
/// recent).
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Found {
    pub hits: Vec<Hit>,
    /// The index is still catching up with the journals: more messages may match.
    pub partial: bool,
}

pub(crate) struct Search {
    path: PathBuf,
    db: Mutex<Option<db::Db>>,
    /// Conversations that logged messages since their last pass, in order.
    dirty: Mutex<Vec<String>>,
    wake: Notify,
    /// Every conversation was looked at since the index opened.
    caught_up: AtomicBool,
    /// Pages indexed since the last tidy at rest.
    written: AtomicU64,
    /// The index's size on disk when it was last merged whole (or first tidied, this run; 0:
    /// not yet): grown by a quarter since, the next rest merges it whole again, so that its
    /// unmerged pieces stay a small share of it however many rests go by.
    whole_bytes: AtomicU64,
    /// Tidies at rest since the start, and the bytes they gave back (the cleanup report).
    tidies: AtomicU64,
    tidy_freed: AtomicU64,
    /// A search found the index damaged: the indexer makes it anew.
    damaged: AtomicBool,
    closed: AtomicBool,
    /// Journals opened on disk by reads (tests: an unchanged one is not opened at start).
    #[cfg(test)]
    disk_reads: AtomicU64,
    /// Pages read lately for snippets: typing a word further reads nothing again.
    pages: Mutex<find::Pages>,
}

impl Search {
    pub(crate) fn new(data: &std::path::Path) -> Arc<Search> {
        Arc::new(Search {
            path: data.join(db::FILE),
            db: Mutex::new(None),
            dirty: Mutex::new(Vec::new()),
            wake: Notify::new(),
            caught_up: AtomicBool::new(false),
            written: AtomicU64::new(0),
            whole_bytes: AtomicU64::new(0),
            tidies: AtomicU64::new(0),
            tidy_freed: AtomicU64::new(0),
            damaged: AtomicBool::new(false),
            closed: AtomicBool::new(false),
            #[cfg(test)]
            disk_reads: AtomicU64::new(0),
            pages: Mutex::new(find::Pages::default()),
        })
    }

    /// Starts the indexer on the engine's runtime.
    pub(crate) fn start(inner: &Arc<Inner>) {
        // Shared with the indexer's task, which lives as long as the engine.
        let (weak, search) = (Arc::downgrade(inner), Arc::clone(&inner.search));
        inner.rt.spawn(index::run(weak, search));
    }

    /// Messages were logged in a conversation: indexed in a moment.
    pub(crate) fn logged(&self, id: &str, kinds: impl IntoIterator<Item = Kind>) {
        if !kinds.into_iter().any(index::indexed) {
            return;
        }
        {
            let mut dirty = self.dirty.lock();
            if !dirty.iter().any(|d| d == id) {
                dirty.push(id.to_string());
            }
        }
        self.wake.notify_one();
    }

    fn is_closed(&self) -> bool {
        self.closed.load(Ordering::Relaxed)
    }

    /// At quit: the indexer stops; the index closes on a thread of its own, its log emptied into
    /// the file, so that quitting never waits on it (cut short, the log is read at the next
    /// start; what was not indexed yet is too). In a test, at once and unshrunk (`let_go`).
    pub(crate) fn close(self: &Arc<Self>) {
        if crate::saver::tested() {
            self.let_go();
            return;
        }
        self.closed.store(true, Ordering::Relaxed);
        self.wake.notify_one();
        // Shared with the thread that closes it, which outlives this call.
        let search = Arc::clone(self);
        let closing = std::thread::Builder::new()
            // Allocated: the thread's name, once at quit.
            .name("alpaa-search-close".into())
            .spawn(move || {
                if let Some(db) = search.db.lock().take()
                    && let Err(e) = db.shrink()
                {
                    tracing::debug!("search index at quit: {e}");
                }
            });
        if let Err(e) = closing {
            tracing::debug!("search index at quit: {e}");
        }
    }

    /// The indexer stops and the index's file closes now, on the caller's thread, after any
    /// call under way: a test's engine closed or dropped (`close`, `Engine`'s drop). SQLite opens
    /// the file without letting it be deleted: still open when the test's temporary folder went,
    /// the folder stayed in the system's temporary folder (some 70 a pass of the engine's tests).
    pub(crate) fn let_go(&self) {
        self.closed.store(true, Ordering::Relaxed);
        self.wake.notify_one();
        drop(self.db.lock().take());
    }

    /// The index is made anew from the journals at its next step: many conversations were
    /// deleted for good, their rows a large share of it (`purge`).
    pub(crate) fn remake_soon(&self) {
        self.damaged.store(true, Ordering::Relaxed);
        self.wake.notify_one();
    }

    /// The index's bytes on disk (docs/STORAGE.md §6; the diagnostic).
    pub fn disk_bytes(&self) -> u64 {
        db::Db::bytes(&self.path)
    }

    /// Tidies at rest since the start, and the bytes they gave back.
    pub fn tidied(&self) -> (u64, u64) {
        (
            self.tidies.load(Ordering::Relaxed),
            self.tidy_freed.load(Ordering::Relaxed),
        )
    }
}

impl crate::Engine {
    /// Tests only: this engine keeps no search index, for a test that measures something else
    /// over hours of simulated time, where the index's upkeep after each rest is real time on
    /// the disk (seconds over a long chat). Per engine: the other tests of the process keep
    /// theirs.
    #[doc(hidden)]
    pub fn tests_without_search_index(&self) {
        self.inner.search.close();
    }
}
