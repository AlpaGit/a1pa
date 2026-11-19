//! The chat that never ends: its log, its tree, its views (docs/MEMORY.md).

mod build;
mod fork;
mod maintain;
mod open;
mod read;
mod root;
mod state;
mod summaries;

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use alpaa_core::{Block, BoxFuture, End, Kind, Part};
use parking_lot::Mutex;
use tokio::sync::{Notify, oneshot};
use tokio_util::sync::CancellationToken;

pub use maintain::Maintenance;
pub use read::Sent;
pub use root::Root;
pub use summaries::Summaries;

use crate::store::{ImageId, MsgRecord, StoreError, flusher};
use crate::text::pages;
use state::State;

/// Summaries building at once, per side (docs/MEMORY.md §4.1).
pub const JOBS: usize = 64;
/// Lines asked at most for one node.
pub const TRIES: usize = 5;
/// The chat's view merges past this, down to half: 64 to 128 KB.
pub const HIGH: u64 = 128_000;
/// The compactions' view: 16 to 32 KB.
pub const SEEN: u64 = 32_000;
/// Images in one request at most.
pub const PICS: usize = 20;
/// How long a summary waits to be asked again after an outage.
pub const AGAIN: Duration = Duration::from_secs(60);
/// Why an imported conversation's imports wait: nothing written in it since (docs/MEMORY.md §9).
const UNWRITTEN: &str = "imported, nothing written since";

/// One try at a summary, as the host sees it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Attempt {
    /// A turn waits on this node: the host may use its fallback compactor.
    pub urgent: bool,
    /// Tries of this node that failed so far (a fallback racing a call in flight counts it too).
    pub failures: u32,
}

/// What the memory needs from the app: the compactor.
pub trait CompactorHost: Send + Sync + 'static {
    /// One try at a summary: the blocks to send after the system prompt, no tools. Answers the
    /// reply's text; a failure says whose doing it was (`End::stop`). `stop` is cancelled when
    /// the try is no longer wanted; the memory drops the future then, whatever it does.
    fn compact(
        &self,
        blocks: Vec<Block>,
        attempt: Attempt,
        stop: CancellationToken,
    ) -> BoxFuture<'static, End>;

    /// The same try can acquire urgency after starting, without restarting its provider
    /// (`admission`, promoted by the memory), and says while it waits for room in a queue of its
    /// connector (marked queued by the host). Hosts with no admission queue need only the
    /// initial priority in `attempt`.
    fn compact_promotable(
        &self,
        blocks: Vec<Block>,
        attempt: Attempt,
        stop: CancellationToken,
        _admission: alpaa_core::Admission,
    ) -> BoxFuture<'static, End> {
        self.compact(blocks, attempt, stop)
    }

    /// How many summaries may build at once (JOBS, capped by the compactor's provider; 0 is
    /// taken as 1).
    fn jobs(&self) -> usize {
        JOBS
    }

    /// How long a summary waits to be asked again after an outage.
    fn again(&self) -> Duration {
        AGAIN
    }

    /// A node was built (for views of the memory).
    fn made(&self, _part: Part) {}
}

/// A message to log.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewMsg {
    pub kind: Kind,
    pub text: String,
    /// None: now.
    pub date: Option<i64>,
    pub images: Vec<ImageId>,
    pub imported: bool,
    /// Its node's source, if it was logged with one (imports).
    pub line: Option<String>,
}

impl NewMsg {
    pub fn new(kind: Kind, text: impl Into<String>) -> NewMsg {
        NewMsg {
            kind,
            text: text.into(),
            date: None,
            images: Vec::new(),
            imported: false,
            line: None,
        }
    }
}

/// Sizes of the views, for tuning and tests.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    pub high: u64,
    pub seen: u64,
}

impl Default for Limits {
    fn default() -> Limits {
        Limits {
            high: HIGH,
            seen: SEEN,
        }
    }
}

/// A view line, for the memory inspector.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    pub part: Part,
    pub text: Option<String>,
}

/// What the memory looks like now (memory inspector, tests).
#[derive(Clone, Debug, Default)]
pub struct Snapshot {
    pub count: u64,
    pub view: Vec<Line>,
    pub view_bytes: u64,
    pub seen_lines: usize,
    pub seen_bytes: u64,
    pub building: usize,
    pub waiting: usize,
    /// Node texts held in RAM.
    pub held: usize,
    /// Nodes built whose record could not be written yet (a disk error): logged again later.
    pub unsaved: usize,
}

/// A turn's missing summaries and the work occupying this conversation's slots.
/// Copied as three counters for diagnostics, without cloning the memory's views or texts.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Pending {
    pub leaves: usize,
    pub building_leaves: usize,
    pub building_merges: usize,
}

/// Numeric live state only: reading it neither opens messages nor changes the memory.
/// Copied as plain counters and one optional boundary, with no owned text or collection.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Status {
    pub count: u64,
    pub waiting_before: Option<u64>,
    pub pending: Pending,
    pub queued_nodes: usize,
    pub view_bytes: u64,
    pub seen_bytes: u64,
}

pub(crate) struct Shared {
    pub(crate) state: Mutex<State>,
    pub(crate) host: Arc<dyn CompactorHost>,
    pub(crate) rt: tokio::runtime::Handle,
    pub(crate) stop: CancellationToken,
    /// Wakes summaries in flight when a turn starts waiting on them (they race a fallback).
    pub(crate) urgent: Notify,
    pub(crate) limits: Limits,
    /// Jobs running; `quiet` is told when none is left.
    alive: AtomicUsize,
    quiet: Notify,
}

/// The owner of a memory: when the last `Memory` goes, its summaries stop and its jobs let the
/// state (and the conversation's lock) go.
struct Owner(Arc<Shared>);

impl Drop for Owner {
    fn drop(&mut self) {
        self.0.halt();
    }
}

/// A conversation's memory. Cheap to clone.
#[derive(Clone)]
pub struct Memory {
    owner: Arc<Owner>,
}

impl Memory {
    pub(crate) fn shared(&self) -> &Arc<Shared> {
        &self.owner.0
    }

    /// Messages logged whole.
    pub fn count(&self) -> u64 {
        self.shared().state.lock().count
    }

    /// Logs messages (each in pages), then starts their summaries. Answers the pages logged; on
    /// a disk error, nothing is logged and the error says why.
    pub fn push(&self, msgs: Vec<NewMsg>) -> Result<Vec<Root>, StoreError> {
        let recs: Vec<MsgRecord> = msgs.into_iter().flat_map(paged).collect();
        let roots = {
            let mut st = self.shared().state.lock();
            let base = st.count + st.open;
            let done = recs.iter().rposition(|r| !r.more).map_or(0, |k| k + 1);
            let whole = if done == 0 { 0 } else { st.open + done as u64 };
            st.store
                .append_messages(&recs)
                .map_err(|e| match e.kind() {
                    std::io::ErrorKind::NotConnected => StoreError::Closed,
                    _ => StoreError::Io(e),
                })?;
            let first = st.count;
            st.open += recs.len() as u64 - whole;
            st.count += whole;
            for i in first..st.count {
                // A message of this push says its side itself: never read back from the disk.
                if i >= base.max(st.behind) {
                    let side = usize::from(recs[(i - base) as usize].imported);
                    st.sides.insert(i, side);
                }
                st.ready(Part::leaf(i), true);
            }
            // The chat's first message since an import: the import's summaries start now.
            if st.hold[1].as_deref() == Some(UNWRITTEN) && recs.iter().any(|r| !r.imported) {
                st.hold[1] = None;
            }
            st.fit(true);
            recs.into_iter()
                .enumerate()
                .map(|(k, r)| Root::from_record(base + k as u64, r))
                .collect()
        };
        self.shared().pump();
        Ok(roots)
    }

    /// Resolves once everything logged so far is on disk (group commit: within a batch).
    pub fn flushed(&self) -> impl Future<Output = ()> + Send + 'static {
        let f = flusher();
        f.durable(f.ticket())
    }

    /// Waits until the chat's messages before `end` are summarized, so a turn's view is whole.
    /// While it waits, the summaries it needs get the fallback compactor (docs/MEMORY.md §4.4).
    pub async fn settle(&self, end: u64) -> Result<(), String> {
        let rx = {
            let mut st = self.shared().state.lock();
            if st.done {
                return Err("Stopped.".into());
            }
            // Smart-Compact off: no summary comes, and no turn waits for one.
            if st.off || st.first(0, 0) >= end {
                return Ok(());
            }
            let (tx, rx) = oneshot::channel();
            st.waiters.push((end, tx));
            rx
        };
        // Calls in flight race a fallback; nodes waiting after a failure start again now.
        self.shared().urgent.notify_waiters();
        self.shared().pump();
        rx.await.unwrap_or_else(|_| Err("Stopped.".into()))
    }

    /// Holds the imports (side 1, docs/MEMORY.md §4.4): their nodes wait without any call, those
    /// in flight are cut. The chat's side is never held.
    pub fn pause_imports(&self) {
        let mut st = self.shared().state.lock();
        st.hold[1] = Some("paused".into());
        for job in st.busy.values().filter(|j| j.side == 1) {
            job.token.cancel();
        }
        st.fit(false);
    }

    pub fn resume_imports(&self) {
        {
            let mut st = self.shared().state.lock();
            st.hold[1] = None;
            st.fit(false);
        }
        self.shared().pump();
    }

    /// The conversation's own state, saved with the views.
    pub fn state_blob(&self) -> Vec<u8> {
        self.shared().state.lock().blob.clone()
    }

    pub fn set_state_blob(&self, blob: Vec<u8>) {
        let mut st = self.shared().state.lock();
        st.blob = blob;
        st.save();
    }

    /// Whether nothing builds and no turn waits (maintenance may run).
    pub fn idle(&self) -> bool {
        let shared = self.shared();
        let st = shared.state.lock();
        // A job counts until its end has started the next ones: between its slot let go and
        // that start, `busy` alone would say idle while nodes still wait to build.
        st.busy.is_empty() && st.waiters.is_empty() && shared.alive.load(Ordering::SeqCst) == 0
    }

    pub fn disk_bytes(&self) -> std::io::Result<crate::store::DiskBytes> {
        self.shared().state.lock().store.disk_bytes()
    }

    /// Stops it: no summary starts again, those running are cut, waiting turns are told.
    pub fn stop(&self) {
        self.shared().halt();
    }

    /// Stops it, waits until no job runs, then lets the conversation go (files closed, lock
    /// freed): its folder can be opened again at once. Every later write fails (`Closed`).
    pub fn close(&self) -> impl Future<Output = ()> + Send + 'static {
        let shared = self.shared().clone();
        shared.halt();
        async move {
            loop {
                let quiet = shared.quiet.notified();
                tokio::pin!(quiet);
                quiet.as_mut().enable();
                if shared.alive.load(Ordering::SeqCst) == 0 {
                    break;
                }
                quiet.await;
            }
            shared.state.lock().store.close();
        }
    }

    /// Stops it and lets its files go now, without waiting for the jobs under way (their writes
    /// through it fail, `Closed`; a seal under way writes beside its segment, never a folder):
    /// a test's engine let go before the test's folder is removed.
    pub fn let_go(&self) {
        let shared = self.shared();
        shared.halt();
        shared.state.lock().store.close();
    }
}

impl Shared {
    fn halt(&self) {
        let mut st = self.state.lock();
        st.done = true;
        self.stop.cancel();
        st.check_waiters();
    }
}

/// A message's pages: its text in pages of `CAP` characters, its images on the last pages
/// (`PICS` a page), its line on the first, `more` on all but the last.
fn paged(msg: NewMsg) -> Vec<MsgRecord> {
    let date = msg
        .date
        .unwrap_or_else(|| chrono::Utc::now().timestamp_millis());
    let texts = pages(&msg.text);
    let n = texts.len().max(msg.images.len().div_ceil(PICS));
    (0..n)
        .map(|k| {
            let end = msg.images.len().saturating_sub((n - 1 - k) * PICS);
            let images = msg.images[end.saturating_sub(PICS)..end].to_vec();
            let text = (k + texts.len())
                .checked_sub(n)
                .and_then(|t| texts.get(t))
                .map_or("", |s| s)
                .to_string();
            MsgRecord {
                kind: msg.kind,
                date,
                text,
                line: if k == 0 { msg.line.clone() } else { None },
                images,
                imported: msg.imported,
                more: k + 1 < n,
            }
        })
        .collect()
}
