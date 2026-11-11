//! Durability by group commit (docs/MEMORY.md §2.4, docs/STORAGE.md §3.9).
//!
//! Writes go to the OS cache at once, so nothing waits on the disk. One thread flushes, one batch
//! at a time, every file written since the last batch; each batch makes durable every write marked
//! before it began. Batches start at most every `BATCH`: a process crash loses nothing, a machine
//! crash loses at most the writes of the last `BATCH` and of the batch under way.
//!
//! Files are flushed through handles of their own: on Windows, flushing through the handle a
//! writer appends with makes each append wait for the flush (measured: appends p99 107 ms during
//! flushes on the same handle, 13 µs with a separate one).

use std::fs::File;
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::time::{Duration, Instant};

use tokio::sync::watch;

/// The shortest time between two batches.
pub const BATCH: Duration = Duration::from_millis(500);

struct State {
    dirty: Vec<Arc<File>>,
    /// Writes marked so far.
    marked: u64,
}

pub struct Flusher {
    state: Mutex<State>,
    work: Condvar,
    /// Writes made durable so far.
    flushed: watch::Sender<u64>,
}

static FLUSHER: OnceLock<Arc<Flusher>> = OnceLock::new();

/// Set by tests (`tests_without_disk_flush`): a batch goes at once and only marks its writes
/// durable. What a flush guards against (a machine that stops) can't happen in a test, and each
/// one costs milliseconds; a message's receipt waits for its batch (the engine's `chat::send`).
static NO_SYNC: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Tests only: this process's batches skip the flush to the disk itself and the wait between
/// two of them.
#[doc(hidden)]
pub fn tests_without_disk_flush() {
    NO_SYNC.store(true, std::sync::atomic::Ordering::Relaxed);
}

/// Whether this process flushes its writes to the disk itself: always, but in a test that set
/// `tests_without_disk_flush` (a sealed segment's flush is skipped there too).
pub(crate) fn syncs() -> bool {
    !NO_SYNC.load(std::sync::atomic::Ordering::Relaxed)
}

/// The process's flusher (one for every conversation: one batch syncs them all).
pub fn flusher() -> &'static Arc<Flusher> {
    FLUSHER.get_or_init(|| {
        let f = Arc::new(Flusher {
            state: Mutex::new(State {
                dirty: Vec::new(),
                marked: 0,
            }),
            work: Condvar::new(),
            flushed: watch::channel(0).0,
        });
        let worker = f.clone();
        std::thread::Builder::new()
            .name("alpaa-flush".into())
            .spawn(move || worker.run())
            .map(|_| ())
            .unwrap_or_else(|e| tracing::error!("flusher thread failed to start: {e}"));
        f
    })
}

impl Flusher {
    /// A write to `file` (a handle kept for flushing) to make durable; answers its ticket.
    pub fn mark(&self, file: &Arc<File>) -> u64 {
        let mut s = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if !s.dirty.iter().any(|f| Arc::ptr_eq(f, file)) {
            s.dirty.push(file.clone());
        }
        s.marked += 1;
        self.work.notify_one();
        s.marked
    }

    /// The ticket of every write marked so far.
    pub fn ticket(&self) -> u64 {
        self.state.lock().unwrap_or_else(|e| e.into_inner()).marked
    }

    /// Resolves once the writes up to `ticket` are durable.
    pub fn durable(&self, ticket: u64) -> impl Future<Output = ()> + Send + 'static {
        let mut rx = self.flushed.subscribe();
        async move {
            let _ = rx.wait_for(|&f| f >= ticket).await;
        }
    }

    /// Blocks until every write marked so far is durable (tools, tests).
    pub fn sync(&self) {
        let ticket = self.ticket();
        let mut rx = self.flushed.subscribe();
        while *rx.borrow_and_update() < ticket {
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn run(&self) {
        let mut last: Option<Instant> = None;
        loop {
            {
                let mut s = self.state.lock().unwrap_or_else(|e| e.into_inner());
                while s.dirty.is_empty() {
                    s = self.work.wait(s).unwrap_or_else(|e| e.into_inner());
                }
            }
            let sync = !NO_SYNC.load(std::sync::atomic::Ordering::Relaxed);
            // Coalesce: what is written meanwhile goes in the same batch.
            if let Some(wait) = last
                .filter(|_| sync)
                .and_then(|t| BATCH.checked_sub(t.elapsed()))
            {
                std::thread::sleep(wait);
            }
            let (batch, target) = {
                let mut s = self.state.lock().unwrap_or_else(|e| e.into_inner());
                (std::mem::take(&mut s.dirty), s.marked)
            };
            last = Some(Instant::now());
            for file in batch.iter().filter(|_| sync) {
                if let Err(e) = file.sync_data() {
                    tracing::warn!("flush failed: {e}");
                }
            }
            drop(batch);
            self.flushed.send_modify(|f| *f = (*f).max(target));
        }
    }
}
