//! Local latency milestones, without recording prompts, replies, account paths or credentials.

use std::sync::atomic::{AtomicU64, Ordering};

use alpaa_core::{Ask, End};
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;

static NEXT: AtomicU64 = AtomicU64::new(1);

pub(super) struct Timing<'a> {
    id: u64,
    model: &'a str,
    started: Instant,
    last: Instant,
    phase: &'static str,
    finished: bool,
    stop: &'a CancellationToken,
}

impl<'a> Timing<'a> {
    pub fn id(&self) -> u64 {
        self.id
    }
    pub fn new(ask: &'a Ask, stop: &'a CancellationToken, waited: bool) -> Self {
        let now = Instant::now();
        let timing = Self {
            id: NEXT.fetch_add(1, Ordering::Relaxed),
            model: &ask.pick.model,
            started: now,
            last: now,
            phase: "checking_account",
            finished: false,
            stop,
        };
        tracing::debug!(
            call = timing.id,
            summary_call = ?crate::latency::summary_id(),
            model = timing.model,
            side = ask.tools.is_none(),
            waited,
            "claude latency: requested"
        );
        timing
    }

    pub fn mark(&mut self, phase: &'static str) {
        let now = Instant::now();
        tracing::debug!(
            call = self.id,
            model = self.model,
            phase,
            previous = self.phase,
            elapsed_ms = now.duration_since(self.started).as_millis(),
            phase_ms = now.duration_since(self.last).as_millis(),
            "claude latency: milestone"
        );
        self.last = now;
        self.phase = phase;
    }

    pub fn finish(&mut self, end: &End) {
        self.mark("finished");
        self.finished = true;
        tracing::debug!(
            call = self.id, model = self.model, ok = end.ok, stop = ?end.stop,
            "claude latency: outcome"
        );
    }
}

impl Drop for Timing<'_> {
    fn drop(&mut self) {
        if !self.finished {
            tracing::debug!(
                call = self.id,
                model = self.model,
                phase = self.phase,
                elapsed_ms = self.started.elapsed().as_millis(),
                phase_ms = self.last.elapsed().as_millis(),
                cancelled = self.stop.is_cancelled(),
                "claude latency: released before completion"
            );
        }
    }
}
