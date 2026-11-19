//! Where one summary's call stands in its connector's admission (docs/MEMORY.md §4.1, §4.4).

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use tokio::sync::Notify;
use tokio::sync::futures::Notified;
use tokio_util::sync::CancellationToken;

/// One summary call's admission, seen by the memory that runs it, the compactor that routes it
/// and the connector that admits it. The memory promotes it as soon as a turn waits on its node;
/// the connector says while the call waits for room on its account, a wait during which it holds
/// no place among the summaries a turn waits on.
///
/// Cloned to share: every clone is the same admission (one `Arc` inside), as a
/// `CancellationToken` is.
#[derive(Clone, Default)]
pub struct Admission(Arc<State>);

#[derive(Default)]
struct State {
    priority: CancellationToken,
    queued: AtomicBool,
    changed: Notify,
}

impl Admission {
    /// A call nobody waits on yet.
    pub fn new() -> Admission {
        Admission::default()
    }

    /// A call a turn already waits on.
    pub fn waited() -> Admission {
        let admission = Admission::default();
        admission.promote();
        admission
    }

    /// A turn now waits on the call: it may take the room kept for calls someone waits on. It
    /// stays so until the call ends.
    pub fn promote(&self) {
        self.0.priority.cancel();
    }

    pub fn promoted(&self) -> bool {
        self.0.priority.is_cancelled()
    }

    /// Ends once the call is promoted.
    pub async fn promotion(&self) {
        self.0.priority.cancelled().await;
    }

    /// Whether the call waits for room on its account now.
    pub fn queued(&self) -> bool {
        self.0.queued.load(Ordering::SeqCst)
    }

    /// The connector waits for room (`true`) or no longer does; those that watch are woken
    /// at each change.
    pub fn set_queued(&self, queued: bool) {
        if self.0.queued.swap(queued, Ordering::SeqCst) != queued {
            self.0.changed.notify_waiters();
        }
    }

    /// Ends at the next change of `queued`. Enable it before reading the state, so a change in
    /// between is not missed.
    pub fn changed(&self) -> Notified<'_> {
        self.0.changed.notified()
    }
}

/// Marks an admission queued while it lives: the connector holds one while its call waits for
/// room, and its end (the room given, or the call dropped) clears the mark.
pub struct Queued<'a>(&'a Admission);

impl<'a> Queued<'a> {
    pub fn new(admission: &'a Admission) -> Queued<'a> {
        admission.set_queued(true);
        Queued(admission)
    }
}

impl Drop for Queued<'_> {
    fn drop(&mut self) {
        self.0.set_queued(false);
    }
}
