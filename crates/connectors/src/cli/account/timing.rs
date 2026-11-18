//! Admission stages and occupied permits, with no account path or conversation content.

use super::*;
use std::sync::atomic::{AtomicU64, Ordering};

static NEXT: AtomicU64 = AtomicU64::new(1);
static ACCOUNTS: AtomicU64 = AtomicU64::new(1);

pub(super) fn account_id() -> u64 {
    ACCOUNTS.fetch_add(1, Ordering::Relaxed)
}

pub(super) struct Admission {
    id: u64,
    claude: Option<u64>,
    start: Instant,
    phase: &'static str,
    phase_started: Instant,
    account: u64,
    initial_waited: bool,
}

pub(super) fn promotion(admission: u64, account: u64, claude_call: Option<u64>) {
    tracing::debug!(
        admission,
        account,
        ?claude_call,
        "account latency: priority promoted while queued"
    );
}

impl Admission {
    pub(super) fn new(account: &Account, claude: Option<u64>, waited: bool) -> Self {
        let now = Instant::now();
        let timing = Self {
            id: NEXT.fetch_add(1, Ordering::Relaxed),
            claude,
            start: now,
            phase: "requested",
            phase_started: now,
            account: account.id,
            initial_waited: waited,
        };
        timing.log(account, "requested");
        timing
    }

    pub(super) fn id(&self) -> u64 {
        self.id
    }

    fn log(&self, account: &Account, state: &'static str) {
        tracing::debug!(admission = self.id, claude_call = ?self.claude,
            summary_call = ?crate::latency::summary_id(),
            account = self.account, phase = self.phase, state, initial_waited = self.initial_waited, elapsed_ms = self.start.elapsed().as_millis(),
            phase_ms = self.phase_started.elapsed().as_millis(),
            occupied = CLI_JOBS.saturating_sub(account.all.available_permits()),
            background_occupied = BACKGROUND.saturating_sub(account.background.available_permits()),
            auth_fresh = account.gate.fresh(), "account latency: admission");
    }

    pub(super) async fn wait<F: Future>(
        &mut self,
        account: &Account,
        phase: &'static str,
        future: F,
    ) -> F::Output {
        self.phase = phase;
        self.phase_started = Instant::now();
        self.log(account, "waiting");
        let mut pulse = tokio::time::interval_at(
            Instant::now() + Duration::from_secs(5),
            Duration::from_secs(5),
        );
        pulse.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        tokio::pin!(future);
        loop {
            tokio::select! {
                value = &mut future => { self.log(account, "completed"); return value; }
                _ = pulse.tick() => self.log(account, "still_waiting"),
            }
        }
    }

    pub(super) fn running(&mut self, account: &Account, waited: bool) {
        self.phase = "running";
        self.phase_started = Instant::now();
        self.log(account, "granted");
        tracing::debug!(
            admission = self.id,
            account = self.account,
            waited,
            "account latency: admitted priority"
        );
    }
}

impl Drop for Admission {
    fn drop(&mut self) {
        tracing::debug!(admission = self.id, account = self.account, claude_call = ?self.claude, phase = self.phase,
            elapsed_ms = self.start.elapsed().as_millis(),
            phase_ms = self.phase_started.elapsed().as_millis(),
            completed_admission = self.phase == "running", "account latency: released");
    }
}
