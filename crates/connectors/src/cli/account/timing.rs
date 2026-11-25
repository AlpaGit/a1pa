//! Admission stages and occupied permits, with no account path or conversation content.
//!
//! A call tells its own start, its admission and its end, and a stage only once it waited. The
//! account tells its queue in one line every five seconds while calls wait, whatever their
//! number: a line per waiting call filled the latency file in minutes.

use super::*;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};

static NEXT: AtomicU64 = AtomicU64::new(1);
static ACCOUNTS: AtomicU64 = AtomicU64::new(1);

/// How often the account tells its queue while calls wait.
const PULSE: Duration = Duration::from_secs(5);

/// A stage a call may wait at.
#[derive(Clone, Copy)]
pub(super) enum Stage {
    /// The places of calls nobody waits on.
    Background = 0,
    /// The places of all the account's summaries.
    Slots = 1,
    Authentication = 2,
}

impl Stage {
    fn name(self) -> &'static str {
        match self {
            Stage::Background => "background_slots",
            Stage::Slots => "account_slots",
            Stage::Authentication => "authentication",
        }
    }
}

pub(super) fn account_id() -> u64 {
    ACCOUNTS.fetch_add(1, Ordering::Relaxed)
}

/// The account's calls waiting, by stage, and when its next line is due.
#[derive(Default)]
pub(super) struct Queue {
    waiting: [AtomicUsize; 3],
    due: Mutex<Option<Instant>>,
}

impl Queue {
    /// Tells the queue, unless another waiting call told it less than `PULSE` ago.
    fn tell(&self, account: &Account) {
        let now = Instant::now();
        {
            let mut due = self.due.lock().unwrap_or_else(|p| p.into_inner());
            if due.is_some_and(|at| at > now) {
                return;
            }
            *due = Some(now + PULSE);
        }
        let [background, slots, authentication] =
            [0, 1, 2].map(|i| self.waiting[i].load(Ordering::Relaxed));
        tracing::debug!(
            account = account.id,
            waiting_background = background,
            waiting_slots = slots,
            waiting_authentication = authentication,
            occupied = CLI_JOBS.saturating_sub(account.all.available_permits()),
            background_occupied = BACKGROUND.saturating_sub(account.background.available_permits()),
            work_running = account.work.load(Ordering::Relaxed),
            "account latency: queue"
        );
    }
}

/// One call of the user's own work counted while its CLI runs: it holds no place, so no permit
/// says it runs. Shared with the account's count: the room outlives the borrow of its account.
pub(super) struct Running(Arc<AtomicUsize>);

impl Running {
    pub(super) fn new(count: &Arc<AtomicUsize>) -> Running {
        count.fetch_add(1, Ordering::Relaxed);
        Running(Arc::clone(count))
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::Relaxed);
    }
}

/// One call counted at a stage while it waits there.
struct Waiting<'a>(&'a AtomicUsize);

impl<'a> Waiting<'a> {
    fn new(count: &'a AtomicUsize) -> Waiting<'a> {
        count.fetch_add(1, Ordering::Relaxed);
        Waiting(count)
    }
}

impl Drop for Waiting<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::Relaxed);
    }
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
        timing.log(account, "requested", false);
        timing
    }

    pub(super) fn id(&self) -> u64 {
        self.id
    }

    fn log(&self, account: &Account, state: &'static str, priority: bool) {
        tracing::debug!(admission = self.id, claude_call = ?self.claude,
            summary_call = ?crate::latency::summary_id(),
            account = self.account, phase = self.phase, state, initial_waited = self.initial_waited,
            priority, elapsed_ms = self.start.elapsed().as_millis(),
            phase_ms = self.phase_started.elapsed().as_millis(),
            occupied = CLI_JOBS.saturating_sub(account.all.available_permits()),
            background_occupied = BACKGROUND.saturating_sub(account.background.available_permits()),
            work_running = account.work.load(Ordering::Relaxed),
            auth_fresh = account.gate.fresh(), "account latency: admission");
    }

    /// Waits at `stage`; its line comes at its end, and only if it waited.
    pub(super) async fn wait<F: Future>(
        &mut self,
        account: &Account,
        stage: Stage,
        future: F,
    ) -> F::Output {
        self.phase = stage.name();
        self.phase_started = Instant::now();
        let _waiting = Waiting::new(&account.queue.waiting[stage as usize]);
        let mut pulse = tokio::time::interval_at(Instant::now() + PULSE, PULSE);
        pulse.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        tokio::pin!(future);
        loop {
            tokio::select! {
                value = &mut future => {
                    if self.phase_started.elapsed() >= Duration::from_millis(1) {
                        self.log(account, "waited", false);
                    }
                    return value;
                }
                _ = pulse.tick() => account.queue.tell(account),
            }
        }
    }

    pub(super) fn running(&mut self, account: &Account, waited: bool) {
        self.phase = "running";
        self.phase_started = Instant::now();
        self.log(account, "granted", waited);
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
