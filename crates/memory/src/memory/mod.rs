//! The append-only journal shared by a conversation's readers and writer.

mod fork;
mod maintain;
mod open;
mod read;
mod root;

use std::sync::Arc;

use alpaa_core::Kind;
use parking_lot::Mutex;

pub use fork::{BASE, base_of};
pub use maintain::Maintenance;
pub use read::Sent;
pub use root::Root;

use crate::store::{ImageId, MsgRecord, Store, StoreError, flusher};
use crate::text::{CAP, pages};

/// Bytes available for recent messages in one request.
pub const HIGH: u64 = 128_000;
/// Images in one request and on one journal page at most.
pub const PICS: usize = 20;

/// An outgoing message can also be retained by the sender for delivery or recovery.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewMsg {
    pub kind: Kind,
    pub text: String,
    /// None means the time of writing.
    pub date: Option<i64>,
    pub images: Vec<ImageId>,
    pub imported: bool,
}

impl NewMsg {
    pub fn new(kind: Kind, text: impl Into<String>) -> NewMsg {
        NewMsg {
            kind,
            // The journal can take the sender's buffer or own a copy of borrowed text.
            text: text.into(),
            date: None,
            images: Vec::new(),
            imported: false,
        }
    }

    /// Keep a short message's buffers. Long messages put images on the last pages.
    fn append_to(self, records: &mut Vec<MsgRecord>) {
        let date = self
            .date
            .unwrap_or_else(|| chrono::Utc::now().timestamp_millis());
        if self.text.len() <= CAP && self.images.len() <= PICS {
            records.push(MsgRecord {
                kind: self.kind,
                date,
                text: self.text,
                images: self.images,
                imported: self.imported,
                more: false,
            });
            return;
        }
        let texts = pages(&self.text);
        let n = texts.len().max(self.images.len().div_ceil(PICS));
        records.reserve(n);
        for k in 0..n {
            let end = self.images.len().saturating_sub((n - 1 - k) * PICS);
            // Pages travel independently after the original message is dropped.
            let images = self.images[end.saturating_sub(PICS)..end].to_vec();
            let text = k
                .checked_sub(n - texts.len())
                .map_or("", |t| texts[t])
                .to_owned();
            records.push(MsgRecord {
                kind: self.kind,
                date,
                text,
                images,
                imported: self.imported,
                more: k + 1 < n,
            });
        }
    }
}

struct State {
    store: Store,
    blob: Vec<u8>,
}

impl State {
    fn save(&self) {
        if let Err(e) = self.store.save(&self.blob) {
            tracing::error!("saving journal state: {e}");
        }
    }
}

/// Clones share a single writer and folder lock across engine threads.
#[derive(Clone)]
pub struct Memory {
    state: Arc<Mutex<State>>,
    /// A branch's past, read in its parent's journal (`fork`); None: a journal of its own.
    base: Option<Arc<Base>>,
}

/// Where a branch's pages before its cut are read. Shared by the branch's clones.
struct Base {
    parent: Memory,
    /// The branch's first own page: its store's page 0.
    cut: u64,
}

impl Memory {
    /// The first page this journal holds itself (0 but for a branch).
    fn cut(&self) -> u64 {
        self.base.as_ref().map_or(0, |b| b.cut)
    }

    /// Number of complete pages. All pushes end on a message boundary.
    pub fn count(&self) -> u64 {
        self.cut() + self.state.lock().store.logged()
    }

    /// Logs complete messages in one write and returns their pages in order.
    pub fn push(&self, msgs: Vec<NewMsg>) -> Result<Vec<Root>, StoreError> {
        // One contiguous batch for the atomic append. Most messages fit on one page.
        let mut records = Vec::with_capacity(msgs.len());
        for msg in msgs {
            msg.append_to(&mut records);
        }
        let first = {
            let mut st = self.state.lock();
            let first = self.cut() + st.store.logged();
            st.store
                .append_messages(&records)
                .map_err(|e| match e.kind() {
                    std::io::ErrorKind::NotConnected => StoreError::Closed,
                    _ => StoreError::Io(e),
                })?;
            first
        };
        // Move each page's buffers into the result after releasing the lock.
        Ok(records
            .into_iter()
            .zip(first..)
            .map(|(r, i)| Root::from_record(i, r))
            .collect())
    }

    /// Resolves once everything logged so far is on disk (group commit).
    pub fn flushed(&self) -> impl Future<Output = ()> + Send + 'static {
        let f = flusher();
        f.durable(f.ticket())
    }

    /// The bytes of this journal's own files (a branch's past is counted with its parent).
    pub fn disk_bytes(&self) -> std::io::Result<crate::store::DiskBytes> {
        self.state.lock().store.disk_bytes()
    }

    /// Release the folder lock for all handles. Later writes fail with `Closed`. A branch's
    /// parent stays open: it is its own conversation.
    pub fn close(&self) {
        self.state.lock().store.close();
    }
}
