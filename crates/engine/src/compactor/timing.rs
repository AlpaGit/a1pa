//! Summary-call timings also close when a winning rescue drops the original future.

use std::sync::atomic::{AtomicU64, Ordering};

use alpaa_core::{End, Pick};
use alpaa_memory::Attempt;
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;

static NEXT: AtomicU64 = AtomicU64::new(1);
pub(super) const PULSE: std::time::Duration = std::time::Duration::from_secs(5);

pub(super) struct Timing<'a> {
    call: u64,
    started: Instant,
    pick: &'a Pick,
    conversation: &'a str,
    stop: &'a CancellationToken,
    finished: bool,
}

impl<'a> Timing<'a> {
    pub fn id(&self) -> u64 {
        self.call
    }
    pub fn new(
        pick: &'a Pick,
        conversation: &'a str,
        stop: &'a CancellationToken,
        attempt: Attempt,
    ) -> Self {
        let timing = Self {
            call: NEXT.fetch_add(1, Ordering::Relaxed),
            started: Instant::now(),
            pick,
            conversation,
            stop,
            finished: false,
        };
        tracing::debug!(
            summary_call = timing.call, conversation, connector = %pick.connector, model = %pick.model,
            urgent = attempt.urgent, attempt = attempt.failures, "compactor latency: requested"
        );
        timing
    }

    pub fn finish(&mut self, end: &End, takeover: bool) {
        self.finished = true;
        tracing::debug!(
            summary_call = self.call, elapsed_ms = self.started.elapsed().as_millis(),
            ok = end.ok, stop = ?end.stop, takeover, "compactor latency: completed"
        );
    }

    /// A turn came to wait on the call while it was queued; the account's own line tells how
    /// long its queue is (one line per account, not one per call).
    pub fn promoted(&self) {
        tracing::debug!(summary_call = self.call, conversation = self.conversation,
            connector = %self.pick.connector, model = %self.pick.model,
            elapsed_ms = self.started.elapsed().as_millis(), "compactor latency: promoted");
    }
}

impl Drop for Timing<'_> {
    fn drop(&mut self) {
        if !self.finished {
            tracing::debug!(
                summary_call = self.call, conversation = self.conversation,
                connector = %self.pick.connector, model = %self.pick.model,
                elapsed_ms = self.started.elapsed().as_millis(), cancelled = self.stop.is_cancelled(),
                "compactor latency: released before completion"
            );
        }
    }
}
