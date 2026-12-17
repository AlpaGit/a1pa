//! Reading a conversation's journal, open or not (O(1) reads through the memory's store).
//!
//! An open conversation is read through its memory. Another one is opened on disk for the time of
//! one read, holding the conversation's opening gate: an opening that comes meanwhile waits a
//! moment, never fails on the lock. A conversation with nothing logged yet (a branch not forked
//! yet) is never opened here: a folder made by a read would look forked. A branch's journal holds
//! its own pages from its cut on (`chat::past`): read on disk, they keep their numbers, and its
//! past is read in its parent's journal only when that parent was deleted for good (the past is
//! indexed with the parent while it lives).

use std::path::{Path, PathBuf};
use std::sync::Arc;

use alpaa_memory::Root;
use alpaa_memory::store::Store;

use crate::Inner;
use crate::chat::Chat;

pub(crate) enum Reader {
    /// An open conversation, and its messages when the read began (on disk for good if the read
    /// asked for it).
    Open { chat: Arc<Chat>, count: u64 },
    Disk {
        store: Box<Store>,
        dir: PathBuf,
        /// The branch's cut: its store's page 0 is page `cut` (0 for a journal of its own).
        cut: u64,
        /// Where its pages before the cut are read, when it is read there (a kept journal).
        past: Option<alpaa_memory::Memory>,
    },
}

impl Reader {
    /// Messages logged whole: pages after the last whole message (a crash cut it) are not yet.
    pub fn count(&self) -> u64 {
        match self {
            Reader::Open { count, .. } => *count,
            Reader::Disk { store, cut, .. } => {
                let mut k = store.logged();
                while k > 0 && matches!(store.message(k - 1), Ok(Some(r)) if r.more) {
                    k -= 1;
                }
                cut + k
            }
        }
    }

    /// Page `i`; None past the end; an error if it is damaged on disk.
    pub fn page(&self, i: u64) -> std::io::Result<Option<Root>> {
        match self {
            Reader::Open { chat, .. } => chat.mem.try_message(i),
            Reader::Disk {
                store, cut, past, ..
            } => match (i.checked_sub(*cut), past) {
                (Some(own), _) => Ok(store.message(own)?.map(|r| Root::from_record(i, r))),
                (None, Some(past)) => past.try_message(i),
                (None, None) => Err(std::io::Error::new(
                    std::io::ErrorKind::InvalidData,
                    "a branch's past is read in its parent's journal",
                )),
            },
        }
    }

    /// The first page of the message holding page `i`.
    pub fn first(&self, i: u64) -> u64 {
        let mut k = i;
        while k > 0 && matches!(self.page(k - 1), Ok(Some(r)) if r.more) {
            k -= 1;
        }
        k
    }

    /// The journal's files as they are (0 for an open conversation: they change as it goes).
    pub fn print(&self) -> i64 {
        match self {
            Reader::Open { .. } => 0,
            Reader::Disk { dir, .. } => print(dir),
        }
    }
}

/// Runs `f` on a conversation's journal, off the runtime's threads. `durable`: an open
/// conversation counts only the messages on disk for good (it waits for its group commit, half a
/// second at most), so that a crash never takes back one that was read. None: nothing logged yet,
/// or it can't be opened now (another process has it, the disk refuses).
pub(crate) async fn with<T: Send + 'static>(
    inner: &Arc<Inner>,
    id: &str,
    durable: bool,
    f: impl FnOnce(&Reader) -> T + Send + 'static,
) -> Option<T> {
    // Bound first: the lock on the list is never held across a wait.
    let open = inner.chats.lock().get(id).cloned();
    if let Some(chat) = open {
        return with_open(chat, durable, f).await;
    }
    let gate = inner
        .opening
        .lock()
        .entry(id.to_string())
        .or_default()
        .clone();
    let turn = gate.lock().await;
    let open = inner.chats.lock().get(id).cloned();
    if let Some(chat) = open {
        drop(turn);
        return with_open(chat, durable, f).await;
    }
    let dir = inner.paths.conversations().join(id);
    // A branch whose parent was deleted for good reads its past in the journal kept for it.
    let gone = {
        let convs = inner.convs.lock();
        let meta = convs.get(id);
        // Copied: a short id, out of the list's lock.
        let up = meta.and_then(|m| {
            m.parent
                .as_ref()
                .or(m.forked.as_ref())
                .map(|p| p.id.clone())
        });
        up.filter(|p| convs.get(p).is_none())
    };
    let past = match gone {
        Some(p) => {
            inner
                .past_memory(&p, crate::chat::OpenPriority::Background)
                .await
        }
        None => None,
    };
    #[cfg(test)]
    let search = inner.search.clone();
    tokio::task::spawn_blocking(move || {
        if !dir.join("main").is_dir() {
            return None;
        }
        let cut = match alpaa_memory::base_of(&dir) {
            Ok(cut) => cut.unwrap_or(0),
            Err(e) => {
                tracing::debug!("search: {} not read now: {e}", dir.display());
                return None;
            }
        };
        match Store::open(&dir) {
            Ok((store, _, opening)) => {
                let m = &opening.main;
                if m.damaged + m.cut + m.headers > 0 || !m.dropped.is_empty() || opening.reindexed {
                    tracing::info!("search: {} repaired on open: {opening:?}", dir.display());
                }
                #[cfg(test)]
                search
                    .disk_reads
                    .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                Some(f(&Reader::Disk {
                    store: Box::new(store),
                    dir,
                    cut,
                    past,
                }))
            }
            Err(e) => {
                tracing::debug!("search: {} not read now: {e}", dir.display());
                None
            }
        }
    })
    .await
    .ok()
    .flatten()
}

async fn with_open<T: Send + 'static>(
    chat: Arc<Chat>,
    durable: bool,
    f: impl FnOnce(&Reader) -> T + Send + 'static,
) -> Option<T> {
    let count = chat.mem.count();
    if durable {
        chat.mem.flushed().await;
    }
    tokio::task::spawn_blocking(move || f(&Reader::Open { chat, count }))
        .await
        .ok()
}

/// A fingerprint of a journal's files (names and sizes, and its index's): its records only grow,
/// and sealing renames, so an unchanged print means nothing new was logged.
pub(crate) fn print(dir: &Path) -> i64 {
    let Ok(entries) = std::fs::read_dir(dir.join("main")) else {
        return 0;
    };
    // The file's own size, not the directory's copy (late for a file being written).
    let len = |p: &Path| std::fs::metadata(p).map_or(0, |m| m.len());
    let mut files: Vec<(String, u64)> = entries
        .flatten()
        .map(|e| (e.file_name().to_string_lossy().into_owned(), len(&e.path())))
        .collect();
    files.sort();
    files.push(("main.idx".into(), len(&dir.join("main.idx"))));
    // FNV-1a: stable across builds, unlike the standard hasher.
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    let mut eat = |bytes: &[u8]| {
        for &b in bytes {
            h ^= u64::from(b);
            h = h.wrapping_mul(0x0100_0000_01b3);
        }
    };
    for (name, len) in &files {
        eat(name.as_bytes());
        eat(&[0]);
        eat(&len.to_le_bytes());
    }
    // 0 means unknown.
    if h == 0 { 1 } else { h as i64 }
}
