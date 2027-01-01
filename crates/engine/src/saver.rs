//! Small files written off the caller's thread (AGENTS.md §8: no blocking IO on the UI thread).
//!
//! The engine's methods change their state in RAM at once and hand the bytes here: each file is
//! written whole, atomically (beside it, then moved in place), on the runtime's blocking pool.
//! Writes are grouped: while one batch is on its way, newer bytes for a file replace older ones,
//! so a burst of changes (a draft typed, usage after each call) costs one write per file. A write
//! that fails is kept and tried again a moment later, unless newer bytes came meanwhile.
//!
//! A file another a1pa process may write too (the window and the terminal share one data folder:
//! the settings, the usage, a conversation's meta) is written shared (`put_shared`): just before
//! the write, what is on disk is read again, and if another process changed it since this one
//! last knew it, the two are merged (`Merge`), never overwritten. The processes take turns on a
//! lock file for that read and write, and each writes beside the file under a name of its own.
//! Its copy reaches the disk itself before it moves in place (`write_flushed`): a machine that
//! stops never leaves one of these files full of zeros.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use parking_lot::Mutex;
use tokio::runtime::Handle;

mod disk;
pub use disk::tests_without_disk_flush;
pub(crate) use disk::{flushes, keep_aside, read_tried, sync, tested, write_atomic, write_flushed};

/// How long a write that failed waits before it is tried again.
const AGAIN: Duration = Duration::from_secs(2);
/// How long a batch waits for more writes before it goes.
const GATHER: Duration = Duration::from_millis(20);

/// How a shared file's writer keeps what another process wrote meanwhile.
pub(crate) trait Merge: Send + Sync {
    /// What to write: `ours`, with what another process changed since `base` (what this process
    /// last knew on disk) in `disk`. None: `disk` can't be read, `ours` goes as it is.
    fn merge(&self, base: &[u8], ours: &[u8], disk: &[u8]) -> Option<Vec<u8>>;
    /// After the write, or once the disk is found holding it already: the file now holds
    /// `written`, made from `ours` (the same bytes when nothing came from another process).
    /// When they differ, the writer takes what came in into RAM and saves again from there:
    /// bytes queued from the RAM before it came in (while this write was on its way) stand on
    /// this write's result, merge no more, and would write over what came in.
    fn written(&self, ours: &[u8], written: &[u8]);
}

/// A file's next content; for a shared file, also the oldest content this process knew on disk
/// before it (the base of every change still pending), and how to merge.
struct Entry {
    bytes: Vec<u8>,
    shared: Option<(Vec<u8>, Arc<dyn Merge>)>,
    /// The file goes instead: nothing left to keep in it.
    remove: bool,
}

#[derive(Default)]
struct Pending {
    files: HashMap<PathBuf, Entry>,
    /// A task is writing, or about to: it takes what comes meanwhile.
    running: bool,
    /// Nothing more is written (`close`): what comes, or fails, from then on is dropped.
    closed: bool,
}

pub(crate) struct Saver {
    pending: Mutex<Pending>,
    /// Held while a batch is written: a batch taken later is never written before an earlier one.
    writing: Mutex<()>,
    /// None: written at once, on the caller's thread (unit tests).
    rt: Option<Handle>,
    /// The lock file the processes sharing a data folder take turns on for shared writes.
    lock: Mutex<Option<PathBuf>>,
    /// Each shared file as this process last knows it on disk: what it wrote there last, or
    /// read there since (`knew`). A write merges against this, never against a base taken when
    /// it was queued: one of its own writes landing meanwhile is not another process's change.
    known: Mutex<HashMap<PathBuf, Vec<u8>>>,
    /// The files whose last write failed (a shared one that can't be read is never written over,
    /// and tried every few seconds, maybe for long): said once at the error level, then
    /// quietly, until a write goes.
    failing: Mutex<std::collections::HashSet<PathBuf>>,
}

impl Saver {
    pub fn new(rt: Handle) -> Arc<Saver> {
        Arc::new(Saver {
            pending: Mutex::new(Pending::default()),
            writing: Mutex::new(()),
            rt: Some(rt),
            lock: Mutex::new(None),
            known: Mutex::new(HashMap::new()),
            failing: Mutex::new(std::collections::HashSet::new()),
        })
    }

    /// Shared writes take turns with the other processes on `path`.
    pub fn share_lock(&self, path: PathBuf) {
        *self.lock.lock() = Some(path);
    }

    /// Writes on the caller's thread (tests of the parts that save).
    #[cfg(test)]
    pub fn inline() -> Arc<Saver> {
        Arc::new(Saver {
            pending: Mutex::new(Pending::default()),
            writing: Mutex::new(()),
            rt: None,
            lock: Mutex::new(None),
            known: Mutex::new(HashMap::new()),
            failing: Mutex::new(std::collections::HashSet::new()),
        })
    }

    /// `bytes` will be `path`'s whole content.
    pub fn put(self: &Arc<Self>, path: PathBuf, bytes: Vec<u8>) {
        self.queue(
            path,
            Entry {
                bytes,
                shared: None,
                remove: false,
            },
        );
    }

    /// `path` goes: a file with nothing left to keep costs no byte (a newer `put` brings it back).
    pub fn remove(self: &Arc<Self>, path: PathBuf) {
        self.queue(
            path,
            Entry {
                bytes: Vec::new(),
                shared: None,
                remove: true,
            },
        );
    }

    /// `ours` will be `path`'s content, merged with what another process wrote there since
    /// `base` (what this process last knew on disk).
    pub fn put_shared(
        self: &Arc<Self>,
        path: PathBuf,
        base: Vec<u8>,
        ours: Vec<u8>,
        merge: Arc<dyn Merge>,
    ) {
        self.queue(
            path,
            Entry {
                bytes: ours,
                shared: Some((base, merge)),
                remove: false,
            },
        );
    }

    fn queue(self: &Arc<Self>, path: PathBuf, mut entry: Entry) {
        let Some(rt) = &self.rt else {
            if let Err(e) = self.write(&path, &entry) {
                tracing::error!("writing {}: {e}", path.display());
            }
            return;
        };
        let start = {
            let mut p = self.pending.lock();
            if p.closed {
                return;
            }
            // Changes not written yet all stand on the oldest base.
            if let (Some(old), Some((base, _))) = (p.files.get_mut(&path), entry.shared.as_mut())
                && let Some((old_base, _)) = old.shared.take()
            {
                *base = old_base;
            }
            p.files.insert(path, entry);
            !std::mem::replace(&mut p.running, true)
        };
        if start {
            // Shared with the task that writes, which outlives this call.
            let me = Arc::clone(self);
            rt.spawn(async move { me.run().await });
        }
    }

    async fn run(self: Arc<Self>) {
        loop {
            // What comes in the next moment joins this batch: a message changes its
            // conversation's meta several times at once, and is written once.
            tokio::time::sleep(GATHER).await;
            // Shared with the blocking task that writes, which outlives this borrow.
            let me = Arc::clone(&self);
            let failed = tokio::task::spawn_blocking(move || me.drain())
                .await
                .unwrap_or(true);
            {
                let mut p = self.pending.lock();
                if p.files.is_empty() {
                    p.running = false;
                    return;
                }
            }
            if failed {
                tokio::time::sleep(AGAIN).await;
            }
        }
    }

    /// Writes what is pending; answers whether a write failed (it is pending again then).
    fn drain(&self) -> bool {
        let _writing = self.writing.lock();
        let batch = std::mem::take(&mut self.pending.lock().files);
        let mut failed = Vec::new();
        for (path, entry) in batch {
            match self.write(&path, &entry) {
                Ok(()) => self.went(&path),
                Err(e) => {
                    self.said(&path, &e);
                    failed.push((path, entry));
                }
            }
        }
        let any = !failed.is_empty();
        for (path, entry) in failed {
            self.keep(path, entry);
        }
        any
    }

    /// A write that failed, pending again, unless newer bytes came meanwhile: those go, on its
    /// older base.
    fn keep(&self, path: PathBuf, mut entry: Entry) {
        let mut p = self.pending.lock();
        match p.files.get_mut(&path) {
            Some(newer) => {
                if let (Some((base, _)), Some((newer_base, _))) =
                    (entry.shared.take(), newer.shared.as_mut())
                {
                    *newer_base = base;
                }
            }
            None => {
                p.files.insert(path, entry);
            }
        }
    }

    /// Writes what is pending for `path` now, on the caller's thread, after any batch on its
    /// way; the other files wait for the next batch. A message's receipt waits for its own file
    /// only (`chat::send`). The error, said here already: the disk does not hold it, for what must
    /// not go on without it.
    pub fn flush_path(&self, path: &Path) -> std::io::Result<()> {
        let _writing = self.writing.lock();
        let entry = {
            let mut p = self.pending.lock();
            match p.files.remove(path) {
                Some(entry) => entry,
                // What came since was dropped.
                None if p.closed => return Err(std::io::Error::other("a1pa is closing")),
                None => return Ok(()),
            }
        };
        match self.write(path, &entry) {
            Ok(()) => {
                self.went(path);
                Ok(())
            }
            Err(e) => {
                self.said(path, &e);
                // Owned: the pending map keeps it until the next batch.
                self.keep(path.to_path_buf(), entry);
                Err(e)
            }
        }
    }

    /// A write that failed: said at the error level the first time for its file, then quietly
    /// until one goes (`failing`).
    fn said(&self, path: &Path, e: &std::io::Error) {
        let first = {
            let mut failing = self.failing.lock();
            // Owned: the set keeps the path until a write of it goes.
            !failing.contains(path) && failing.insert(path.to_path_buf())
        };
        if first {
            tracing::error!("writing {}: {e}; tried again in a moment", path.display());
        } else {
            tracing::debug!("writing {}: {e}; tried again in a moment", path.display());
        }
    }

    /// A write that went: its file's failures, if any, are over.
    fn went(&self, path: &Path) {
        let mut failing = self.failing.lock();
        if !failing.is_empty() {
            failing.remove(path);
        }
    }

    /// Whether nothing of `path` waits to be written, or could not be: the disk holds it.
    pub fn settled(&self, path: &Path) -> bool {
        !self.pending.lock().files.contains_key(path) && !self.failing.lock().contains(path)
    }

    /// Whether a write of `path` would read the base given with it: never once this process
    /// knows the file on disk, or while bytes for it wait (they stand on their own base). The
    /// caller then needs not build one.
    pub fn needs_base(&self, path: &Path) -> bool {
        !self.known.lock().contains_key(path) && !self.pending.lock().files.contains_key(path)
    }

    /// One file written; a shared one merged first with what another process wrote meanwhile,
    /// and left as it is when the disk already holds what it would be (the usage after a call
    /// that cost nothing, a meta changed back): the read that merges says so, and a write that
    /// changes nothing would only cost a new file beside it and its move in place. A shared
    /// file that can't be read is not written over: the write fails, and is tried again.
    fn write(&self, path: &Path, entry: &Entry) -> std::io::Result<()> {
        if entry.remove {
            return match std::fs::remove_file(path) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
                _ => Ok(()),
            };
        }
        let Some((base, merge)) = &entry.shared else {
            return write_atomic(path, &entry.bytes);
        };
        let turn = self.take_turn();
        let disk = match read_tried(path) {
            Ok(d) => Some(d),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
            // Never written over unseen: what another process wrote there, or the user's own
            // file a read could not reach, would be lost. Tried again until it reads (`keep`).
            Err(e) => return Err(e),
        };
        // Merged only when another process changed the file since this one last knew it.
        let merged = match &disk {
            Some(d) if *d != entry.bytes => {
                // Copied out of the book, and only then: the merge runs without its lock (the
                // writers ask it whether to build a base).
                let other = {
                    let known = self.known.lock();
                    let base = known.get(path).unwrap_or(base);
                    (d != base).then(|| base.clone())
                };
                match other {
                    None => None,
                    Some(base) => match merge.merge(&base, &entry.bytes, d) {
                        Some(merged) => Some(merged),
                        // What another process or the user wrote there, not readable as one, on
                        // a file this process never read (no base): nothing of it is in RAM,
                        // never written over. Tried again (`keep`).
                        None if base.is_empty() => {
                            return Err(std::io::Error::new(
                                std::io::ErrorKind::InvalidData,
                                "not readable as this version reads it, and never read before",
                            ));
                        }
                        // On a file read before: kept aside, then written over. Zeros (a
                        // machine that stopped right after a write) hold nothing to keep.
                        None => {
                            if d.iter().any(|&b| b != 0) {
                                keep_aside(path);
                            } else {
                                tracing::warn!("{} held only zeros: written over", path.display());
                            }
                            None
                        }
                    },
                }
            }
            _ => None,
        };
        let out = merged.as_deref().unwrap_or(&entry.bytes);
        let now = match disk {
            Some(d) if d == out => d,
            _ => {
                write_flushed(path, out)?;
                // A copy as this process now knows the file; `out` goes on to `written`.
                out.to_vec()
            }
        };
        {
            let mut known = self.known.lock();
            match known.get_mut(path) {
                Some(known) => *known = now,
                None => {
                    // Owned by the book, the first write of this file only.
                    known.insert(path.to_path_buf(), now);
                }
            }
        }
        drop(turn);
        merge.written(&entry.bytes, out);
        Ok(())
    }

    /// Whether this process knows shared file `path` as it is on disk (read, or written).
    pub fn knows(&self, path: &Path) -> bool {
        self.known.lock().contains_key(path)
    }

    /// `bytes` is what this process just read in shared file `path`, and took in: the next
    /// write merges from there. Called with the writes held (`hold`).
    pub fn knew(&self, path: PathBuf, bytes: Vec<u8>) {
        self.known.lock().insert(path, bytes);
    }

    /// The lock the processes take turns on for shared writes, held until dropped; none if it
    /// can't be had (the write goes all the same).
    fn take_turn(&self) -> Option<std::fs::File> {
        let path = self.lock.lock().clone()?;
        let file = std::fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(&path)
            .inspect_err(|e| tracing::debug!("{}: {e}", path.display()))
            .ok()?;
        file.lock()
            .inspect_err(|e| tracing::debug!("{}: {e}", path.display()))
            .ok()?;
        Some(file)
    }

    /// What is queued for the files under folder `dir` is dropped, never written: the folder is
    /// deleted for good (`purge`), and a write landing after would make it again.
    pub fn forget_under(&self, dir: &Path) {
        self.pending
            .lock()
            .files
            .retain(|path, _| !path.starts_with(dir));
        self.known.lock().retain(|path, _| !path.starts_with(dir));
        self.failing.lock().retain(|path| !path.starts_with(dir));
    }

    /// Writes what is pending now, on the caller's thread: at quit, so nothing typed is lost.
    pub fn flush(&self) {
        self.drain();
    }

    /// Writes what is pending now, on the caller's thread, after any batch on its way, then
    /// nothing more: what comes later, or fails now, is dropped (a test's engine let go,
    /// `Inner::let_go`). Closed under the queue's lock: a write queued meanwhile is either in
    /// this last batch or refused.
    pub fn close(&self) {
        let _writing = self.writing.lock();
        let batch = {
            let mut p = self.pending.lock();
            p.closed = true;
            std::mem::take(&mut p.files)
        };
        for (path, entry) in batch {
            if let Err(e) = self.write(&path, &entry) {
                tracing::debug!("writing {} at the close: {e}", path.display());
            }
        }
    }

    /// Whether `path` currently has an unwritten update queued (tests).
    #[cfg(test)]
    pub fn has_pending(&self, path: &Path) -> bool {
        self.pending.lock().files.contains_key(path)
    }

    /// No write of this process lands while the guard lives: a file read under it is never
    /// older than what this process knows it wrote (`Inner::reread_meta`).
    pub fn hold(&self) -> parking_lot::MutexGuard<'_, ()> {
        self.writing.lock()
    }
}

#[cfg(test)]
mod tests;
