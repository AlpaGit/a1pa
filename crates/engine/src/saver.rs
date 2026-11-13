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

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use parking_lot::Mutex;
use tokio::runtime::Handle;

/// How long a write that failed waits before it is tried again.
const AGAIN: Duration = Duration::from_secs(2);
/// How long a batch waits for more writes before it goes.
const GATHER: Duration = Duration::from_millis(20);

/// How a shared file's writer keeps what another process wrote meanwhile.
pub(crate) trait Merge: Send + Sync {
    /// What to write: `ours`, with what another process changed since `base` (what this process
    /// last knew on disk) in `disk`. None: `disk` can't be read, `ours` goes as it is.
    fn merge(&self, base: &[u8], ours: &[u8], disk: &[u8]) -> Option<Vec<u8>>;
    /// After the write: the file now holds `written`, made from `ours`.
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
}

impl Saver {
    pub fn new(rt: Handle) -> Arc<Saver> {
        Arc::new(Saver {
            pending: Mutex::new(Pending::default()),
            writing: Mutex::new(()),
            rt: Some(rt),
            lock: Mutex::new(None),
            known: Mutex::new(HashMap::new()),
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
            if let Err(e) = self.write(&path, &entry) {
                tracing::error!("writing {}: {e}; tried again in a moment", path.display());
                failed.push((path, entry));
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
    /// only (`chat::send`).
    pub fn flush_path(&self, path: &Path) {
        let _writing = self.writing.lock();
        let Some(entry) = self.pending.lock().files.remove(path) else {
            return;
        };
        if let Err(e) = self.write(path, &entry) {
            tracing::error!("writing {}: {e}; tried again in a moment", path.display());
            // Owned: the pending map keeps it until the next batch.
            self.keep(path.to_path_buf(), entry);
        }
    }

    /// Whether a write of `path` would read the base given with it: never once this process
    /// knows the file on disk, or while bytes for it wait (they stand on their own base). The
    /// caller then needs not build one.
    pub fn needs_base(&self, path: &Path) -> bool {
        !self.known.lock().contains_key(path) && !self.pending.lock().files.contains_key(path)
    }

    /// One file written; a shared one merged first with what another process wrote meanwhile.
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
        let written = {
            let _turn = self.take_turn();
            let known = self.known.lock().get(path).cloned();
            let base = known.as_ref().unwrap_or(base);
            let disk = std::fs::read(path).ok();
            let out = match disk {
                Some(d) if d != *base && d != entry.bytes => merge
                    .merge(base, &entry.bytes, &d)
                    .unwrap_or_else(|| entry.bytes.clone()),
                _ => entry.bytes.clone(),
            };
            write_atomic(path, &out)?;
            self.known.lock().insert(path.to_path_buf(), out.clone());
            out
        };
        merge.written(&entry.bytes, &written);
        Ok(())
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

    /// No write of this process lands while the guard lives: a file read under it is never
    /// older than what this process knows it wrote (`Inner::reread_meta`).
    pub fn hold(&self) -> parking_lot::MutexGuard<'_, ()> {
        self.writing.lock()
    }
}

/// `bytes` as `path`'s content: written beside it, then moved in place; the copy beside goes when
/// either fails. The name beside it is this process's own: another process writing the same file
/// never moves a half-written copy. Nothing is flushed to the disk itself here: the few writes a
/// machine that stops must find do it after (`sync`). The folder is made only when the copy finds
/// none: asked at each write, it cost a fifth of a small file's write on Windows.
pub(crate) fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    // Allocated: the copy's name beside the file, once per write.
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(format!(".{}.new", std::process::id()));
    let tmp = PathBuf::from(tmp);
    let copied = match std::fs::write(&tmp, bytes) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => match path.parent() {
            Some(dir) => {
                std::fs::create_dir_all(dir)?;
                std::fs::write(&tmp, bytes)
            }
            None => Err(e),
        },
        copied => copied,
    };
    let written = copied.and_then(|()| std::fs::rename(&tmp, path));
    if written.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    written
}

/// Set by tests: `sync` returns at once. What it guards against (a machine that stops) can't
/// happen in a test, and each flush costs milliseconds on Windows, on every message sent.
static NO_SYNC: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Tests only: this process's writes skip the flush to the disk itself (`sync`), the
/// memories' journals and the search index too, and the process is a test's (`tested`).
#[doc(hidden)]
pub fn tests_without_disk_flush() {
    NO_SYNC.store(true, std::sync::atomic::Ordering::Relaxed);
    alpaa_memory::store::tests_without_disk_flush();
}

/// `path`'s content on disk for good, not only in the system's cache: for the rare write a
/// machine that stops must still find (a message on its way, `chat::send`). Windows flushes
/// through a handle that may write; elsewhere the folder holds the move in place, flushed too.
pub(crate) fn sync(path: &Path) -> std::io::Result<()> {
    if !flushes() {
        return Ok(());
    }
    std::fs::OpenOptions::new()
        .write(true)
        .open(path)?
        .sync_all()?;
    #[cfg(unix)]
    if let Some(dir) = path.parent() {
        std::fs::File::open(dir)?.sync_all()?;
    }
    Ok(())
}

/// Whether this process's writes are flushed to the disk itself: never in a test.
pub(crate) fn flushes() -> bool {
    !tested()
}

/// Whether this process runs tests: the engine's own, or those that set
/// `tests_without_disk_flush` (the integration tests, the terminal's dictation); never a1pa
/// itself. A test's search index closes at once, on the caller's thread (`Search::close`), its
/// setup steps end sooner (`copies::setup`), a dictation of its own ends its tasks when dropped
/// (`Dictation`): its temporary folder goes whole, and a stalled step never holds it; and the
/// limits' clock follows its runtime's when that one is paused (`limits::now_ms`).
pub(crate) fn tested() -> bool {
    cfg!(test) || NO_SYNC.load(std::sync::atomic::Ordering::Relaxed)
}

/// Keeps an unreadable file aside (`<name>.bad`, else `<name>.bad.2`…) before anything is
/// written over it: whatever it holds stays for the user, and for a later repair.
pub(crate) fn keep_aside(path: &Path) -> bool {
    let name = |k: u32| {
        let mut s = path.as_os_str().to_owned();
        s.push(if k == 1 {
            ".bad".to_string()
        } else {
            format!(".bad.{k}")
        });
        PathBuf::from(s)
    };
    let Some(free) = (1..1000).map(name).find(|p| !p.exists()) else {
        tracing::error!("{}: no free name to keep it aside", path.display());
        return false;
    };
    match std::fs::copy(path, &free) {
        Ok(_) => {
            tracing::warn!(
                "{} could not be read: kept as {}",
                path.display(),
                free.display()
            );
            true
        }
        Err(e) => {
            tracing::error!("{} could not be read nor kept aside: {e}", path.display());
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn the_last_bytes_win_and_are_written_off_the_caller() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a").join("f.json");
        let saver = Saver::new(Handle::current());
        for k in 0..100 {
            saver.put(path.clone(), format!("{k}").into_bytes());
        }
        let start = std::time::Instant::now();
        while std::fs::read_to_string(&path).ok().as_deref() != Some("99") {
            assert!(start.elapsed() < Duration::from_secs(20), "never written");
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        saver.flush();
        assert!(!saver.pending.lock().running || saver.pending.lock().files.is_empty());
    }

    /// Closed, what waited is on disk at once, and what comes after never is.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_closed_saver_writes_what_waited_then_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let (a, b) = (dir.path().join("a.json"), dir.path().join("b.json"));
        let saver = Saver::new(Handle::current());
        saver.put(a.clone(), b"a".to_vec());
        saver.close();
        assert_eq!(std::fs::read(&a).unwrap(), b"a");
        saver.put(b.clone(), b"b".to_vec());
        saver.flush();
        assert!(!b.exists());
    }

    #[test]
    fn an_unreadable_file_is_kept_aside_under_a_free_name() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        std::fs::write(&path, "broken = [").unwrap();
        keep_aside(&path);
        std::fs::write(&path, "broken again").unwrap();
        keep_aside(&path);
        let bad = |s: &str| std::fs::read_to_string(dir.path().join(s)).unwrap();
        assert_eq!(bad("config.toml.bad"), "broken = [");
        assert_eq!(bad("config.toml.bad.2"), "broken again");
    }
}
