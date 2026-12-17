//! Keeping the index current, in the background on the engine's runtime: at start, every
//! conversation whose journal changed since its last pass; then each one as messages are logged.
//! A pass indexes only what follows the conversation's mark, in short chunks off the runtime's
//! threads: it never holds up a turn, an opening or the UI. A missing or damaged index is made
//! anew and filled again on its own (AGENTS.md §3: every blocker repairs itself).

use std::sync::atomic::Ordering;
use std::sync::{Arc, Weak};
use std::time::{Duration, Instant};

use alpaa_core::Kind;

use super::Search;
use super::db::{self, Conv, Db, DbError};
use super::read::{self, Reader};
use super::text::plain;
use crate::Inner;
use crate::conversations::Parent;

/// Pages read at most in one chunk, and for how long: an opening that waits on it waits no more.
const CHUNK: usize = 512;
const BUDGET: Duration = Duration::from_millis(20);
/// After the disk refused, before trying again.
const RETRY: Duration = Duration::from_secs(30);
/// How long the index stays unwritten before it is tidied (merged, shrunk).
const REST: Duration = Duration::from_secs(30);
/// Merge steps at most in one tidy: the next one goes on.
const MERGES: usize = 1000;
/// Pages indexed since the last tidy from which it merges the whole index into one: a catch-up,
/// an import, an index made anew. Fewer (a turn or two) merge only what piled up.
pub(super) const WHOLE_AFTER: u64 = 2_048;

/// The messages indexed: the user's words and the agent's replies; from an imported chat, the
/// other AI's replies and the note saying where it comes from.
pub(super) fn indexed(kind: Kind) -> bool {
    matches!(kind, Kind::User | Kind::Agent | Kind::Ai | Kind::Note)
}

pub(super) enum Fail {
    /// The index can't be trusted: made anew from the journals.
    Rebuild(String),
    /// The disk refused, or the index is closed: tried again later.
    Later(String),
}

impl From<DbError> for Fail {
    fn from(e: DbError) -> Fail {
        if e.broken() {
            Fail::Rebuild(e.to_string())
        } else {
            Fail::Later(e.to_string())
        }
    }
}

/// Runs `f` on the index, off the runtime's threads.
pub(super) async fn call<T: Send + 'static>(
    search: &Arc<Search>,
    f: impl FnOnce(&mut Db) -> db::Result<T> + Send + 'static,
) -> Result<T, Fail> {
    // Shared with the blocking task, which outlives the borrow.
    let search = Arc::clone(search);
    tokio::task::spawn_blocking(move || {
        let mut guard = search.db.lock();
        let db = guard
            .as_mut()
            .ok_or_else(|| Fail::Later("the index is closed".into()))?;
        f(db).map_err(Fail::from)
    })
    .await
    .unwrap_or_else(|e| Err(Fail::Later(e.to_string())))
}

/// The indexer, for as long as the engine lives.
pub(super) async fn run(weak: Weak<Inner>, search: Arc<Search>) {
    loop {
        if search.is_closed() || weak.strong_count() == 0 {
            return;
        }
        if !open(&search).await {
            // Closed meanwhile: nothing to try again.
            if search.is_closed() {
                return;
            }
            tokio::time::sleep(RETRY).await;
            continue;
        }
        match work(&weak, &search).await {
            Ok(()) => return,
            Err(Fail::Rebuild(why)) => {
                tracing::warn!("search index: {why}; made anew from the journals");
                remake(&search).await;
            }
            Err(Fail::Later(why)) => {
                if search.is_closed() {
                    return;
                }
                tracing::warn!("search index: {why}; tried again in {}s", RETRY.as_secs());
                tokio::time::sleep(RETRY).await;
            }
        }
    }
}

/// Opens the index if it is not; false if it can't be now.
async fn open(search: &Arc<Search>) -> bool {
    // Shared with the blocking task, which outlives the borrow.
    let s = Arc::clone(search);
    tokio::task::spawn_blocking(move || {
        let mut db = s.db.lock();
        if db.is_none() && !s.is_closed() {
            match Db::open(&s.path) {
                Ok(d) => *db = Some(d),
                Err(e) => tracing::warn!("search index {}: {e}", s.path.display()),
            }
        }
        db.is_some()
    })
    .await
    .unwrap_or(false)
}

/// The index made anew, empty: the next catch-up fills it.
async fn remake(search: &Arc<Search>) {
    search.caught_up.store(false, Ordering::Relaxed);
    search.damaged.store(false, Ordering::Relaxed);
    search.pages.lock().clear();
    // Shared with the blocking task, which outlives the borrow.
    let s = Arc::clone(search);
    let _ = tokio::task::spawn_blocking(move || {
        let mut db = s.db.lock();
        // Closed first: its files can't go while they are open.
        *db = None;
        db::remove(&s.path);
    })
    .await;
}

/// Catches up every conversation, then follows what gets logged; returns once the engine is
/// gone.
async fn work(weak: &Weak<Inner>, search: &Arc<Search>) -> Result<(), Fail> {
    // The least recently used first: rowids follow the order pages are indexed, and recency
    // ranks hits.
    let ids: Vec<String> = match weak.upgrade() {
        Some(inner) => inner
            .convs
            .lock()
            .list()
            .into_iter()
            .rev()
            .map(|m| m.id)
            .collect(),
        None => return Ok(()),
    };
    for id in ids {
        // What is being written goes first: it is what the user may look for next.
        logged(weak, search).await?;
        let Some(inner) = weak.upgrade() else {
            return Ok(());
        };
        pass(&inner, search, &id, true).await?;
    }
    search.caught_up.store(true, Ordering::Relaxed);
    loop {
        let wake = search.wake.notified();
        if search.dirty.lock().is_empty() {
            let rested = tokio::time::timeout(REST, wake).await.is_err();
            if search.is_closed() || weak.strong_count() == 0 {
                return Ok(());
            }
            if rested {
                tidy(search).await?;
                continue;
            }
        }
        if search.damaged.load(Ordering::Relaxed) {
            return Err(Fail::Rebuild("a search found it damaged".into()));
        }
        logged(weak, search).await?;
    }
}

/// The conversations where messages were logged since their last pass.
async fn logged(weak: &Weak<Inner>, search: &Arc<Search>) -> Result<(), Fail> {
    let ids = std::mem::take(&mut *search.dirty.lock());
    for (k, id) in ids.iter().enumerate() {
        let Some(inner) = weak.upgrade() else {
            return Ok(());
        };
        if let Err(e) = pass(&inner, search, id, false).await {
            // Their pass comes again once the index works.
            let mut dirty = search.dirty.lock();
            for id in &ids[k..] {
                if !dirty.contains(id) {
                    dirty.push(id.clone());
                }
            }
            return Err(e);
        }
    }
    Ok(())
}

/// Indexes what a conversation logged since its mark. At start (`startup`), a conversation not
/// open whose journal did not change since its last pass is not even opened.
async fn pass(
    inner: &Arc<Inner>,
    search: &Arc<Search>,
    id: &str,
    startup: bool,
) -> Result<(), Fail> {
    let Some(meta) = inner.convs.lock().get(id).cloned() else {
        return Ok(());
    };
    let dir = inner.paths.conversations().join(id);
    let row = {
        let id = id.to_string();
        call(search, move |db| db.conv(&id)).await?
    };
    let open = inner.chats.lock().contains_key(id);
    let mut row = match row {
        Some(r) => {
            if startup && !open && r.print != 0 {
                let print = tokio::task::spawn_blocking(move || read::print(&dir))
                    .await
                    .unwrap_or(0);
                if print == r.print {
                    return Ok(());
                }
            }
            r
        }
        None => {
            let logs = tokio::task::spawn_blocking(move || dir.join("main").is_dir())
                .await
                .unwrap_or(false);
            if !logs {
                return Ok(());
            }
            // A parent deleted for good left its branch's past to the branch: indexed here. A
            // fork's past is its original's, as a branch's (indexed once, there).
            let parent = meta
                .parent
                .as_ref()
                .or(meta.forked.as_ref())
                .filter(|p| p.id != id && inner.convs.lock().get(&p.id).is_some());
            let base = match parent {
                Some(p) => cut(inner, p).await,
                None => 0,
            };
            let id = id.to_string();
            call(search, move |db| db.add_conv(&id, base)).await?
        }
    };
    loop {
        // Only what is on disk for good is indexed: a crash never takes back a message the index
        // holds. The index is written once the conversation is let go: an opening never waits on
        // it.
        let got = match read::with(inner, id, true, move |reader| chunk(row, reader)).await {
            Some(Ok(Some(got))) => got,
            Some(Ok(None)) | None => return Ok(()),
            Some(Err(e)) => return Err(e),
        };
        let (done, print, whole, n) = (got.done, got.print, got.whole, got.pages.len());
        call(search, move |db| db.index(&row, &got.pages, done, print)).await?;
        search.written.fetch_add(n as u64, Ordering::Relaxed);
        if whole {
            return Ok(());
        }
        row = Conv { done, print, ..row };
        tokio::task::yield_now().await;
    }
}

/// Where a branch's own messages start: its parent's cut, at a message's first page (as the fork
/// moved it). The messages before are its parent's, indexed once, there.
async fn cut(inner: &Arc<Inner>, p: &Parent) -> u64 {
    let at = p.at;
    read::with(inner, &p.id, false, move |r| r.first(at.min(r.count())))
        .await
        .unwrap_or(at)
}

/// What one read of a journal gave: the pages to index, and how far it looked.
struct Chunk {
    pages: Vec<(u64, String)>,
    done: u64,
    print: i64,
    /// It looked up to the journal's end.
    whole: bool,
}

/// One chunk of a pass, read with the conversation held: pages from the mark on, for a short
/// while. None: nothing new.
fn chunk(row: Conv, reader: &Reader) -> Result<Option<Chunk>, Fail> {
    let print = reader.print();
    let count = reader.count();
    if count < row.done {
        if row.done > row.base {
            // The journal lost messages the index holds: their rows would stand for others.
            return Err(Fail::Rebuild(format!(
                "a journal holds {count} messages, {} were indexed",
                row.done
            )));
        }
        return Ok(None);
    }
    let start = Instant::now();
    let mut i = row.done;
    let mut pages = Vec::new();
    while i < count && pages.len() < CHUNK && start.elapsed() < BUDGET {
        match reader.page(i) {
            // A resumed turn's note is shown as a line of the interface, never its words.
            Ok(Some(r))
                if indexed(r.kind)
                    && !r.text.trim().is_empty()
                    && !crate::resume::is_note(r.kind, &r.text) =>
            {
                pages.push((i, plain(&r.text).into_owned()))
            }
            Ok(_) => {}
            Err(e) => tracing::warn!("search: message {i} unreadable, not indexed: {e}"),
        }
        i += 1;
    }
    let whole = i == count;
    let print = if whole { print } else { 0 };
    if i == row.done && print == row.print {
        return Ok(None);
    }
    Ok(Some(Chunk {
        pages,
        done: i,
        print,
        whole,
    }))
}

/// Maintenance at rest (docs/STORAGE.md §3.8, §5): the index's segments merged a step at a time
/// (a search waits one step at most), all into one after many pages, else only those that piled
/// up; then its free pages given back. The pages counted stay counted until the merge is done:
/// one cut short (the steps' cap, a close, a disk that refused) goes on at the next rest, which
/// comes every `REST` while the index is idle.
pub(super) async fn tidy(search: &Arc<Search>) -> Result<(), Fail> {
    let written = search.written.load(Ordering::Relaxed);
    if written == 0 {
        return Ok(());
    }
    let before = search.disk_bytes();
    // A catch-up, an import, a new index; or an index grown by a quarter since its last whole
    // merge: merged whole, so that its pieces never pile up over months of rests.
    let base = match search.whole_bytes.load(Ordering::Relaxed) {
        0 => {
            search.whole_bytes.store(before, Ordering::Relaxed);
            before
        }
        b => b,
    };
    let whole = written >= WHOLE_AFTER || before >= base + base / 4;
    let mut done = false;
    for _ in 0..MERGES {
        if search.is_closed() {
            break;
        }
        if !call(search, move |db| db.merge_step(whole)).await? {
            done = true;
            break;
        }
    }
    call(search, |db| db.shrink()).await?;
    if done {
        // Only what this rest took: pages indexed meanwhile wait for the next one.
        search.written.fetch_sub(written, Ordering::Relaxed);
        if whole {
            search
                .whole_bytes
                .store(search.disk_bytes(), Ordering::Relaxed);
        }
    }
    search.tidies.fetch_add(1, Ordering::Relaxed);
    let freed = before.saturating_sub(search.disk_bytes());
    search.tidy_freed.fetch_add(freed, Ordering::Relaxed);
    Ok(())
}
