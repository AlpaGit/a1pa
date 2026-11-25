//! What every connector on one account shares, whichever conversation runs it: one config dir
//! is one account, so its single flight of authentication, how many summaries it runs at once,
//! its last sign-in status and its plan windows are kept by that dir, for the whole process.

use std::collections::HashMap;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicUsize;
use std::sync::{Arc, LazyLock, Mutex, Weak};
use std::time::Duration;

use tokio::sync::{OwnedSemaphorePermit, Semaphore};
use tokio::time::Instant;

use super::AccountStatus;
use super::plan::Windows;
use crate::gate::{self, AuthGate, Pass};
use crate::models::CLI_JOBS;

mod timing;

/// How long a status that lets calls run is trusted: as long as a session counts as fresh, so
/// it is read again about when the auth gate makes one call go first again.
const TRUSTED: Duration = gate::FRESH;

/// How long a status that stops calls (signed out, an API key) is trusted: briefly, so a login
/// made outside the app is seen by the next call.
const DOUBTED: Duration = Duration::from_secs(10);

/// How many calls nobody waits on (compactions, titles: `Ask::foreground` false) an account runs
/// at once: fewer than all its summaries, so one a turn waits on always finds room beside them.
const BACKGROUND: usize = CLI_JOBS - 2;

/// Admission only, separate from a summary's rejection and output semantics. Copied into
/// async starters. A summary's admission is shared with the memory task: its later priority,
/// and while it waits for room.
#[derive(Clone)]
pub(super) enum Lane {
    /// The user's own work (a turn, a side question, a commit message, an image): never queued
    /// behind the account's other CLIs, only through its auth gate. A ceiling of ours on it made
    /// a message wait half an hour behind other conversations' turns (AGENTS.md §3).
    Work,
    Background,
    /// A summary a turn waits on: the room kept for it among the summaries.
    Waiting,
    Summary(alpaa_core::Admission),
}

impl Lane {
    pub(super) fn waiting(&self) -> bool {
        match self {
            Self::Work | Self::Waiting => true,
            Self::Summary(admission) => admission.promoted(),
            Self::Background => false,
        }
    }

    pub(super) async fn promoted(&self) {
        match self {
            Self::Work | Self::Waiting => {}
            Self::Summary(admission) => admission.promotion().await,
            Self::Background => std::future::pending().await,
        }
    }

    /// A summary's admission, marked queued while its call waits for room.
    fn admission(&self) -> Option<&alpaa_core::Admission> {
        match self {
            Self::Summary(admission) => Some(admission),
            Self::Work | Self::Waiting | Self::Background => None,
        }
    }

    pub(super) fn of(ask: &alpaa_core::Ask) -> Self {
        if ask.foreground {
            Self::Work
        } else {
            Self::Background
        }
    }
}

/// Native history must keep its writer; a fresh view can run without it. Copied into admission
/// as a small policy value rather than allocating another request wrapper.
#[derive(Clone, Copy)]
pub(super) enum ThreadUse {
    Native,
    Fresh,
    Urgent,
}

static ACCOUNTS: LazyLock<Mutex<HashMap<PathBuf, Arc<Account>>>> = LazyLock::new(Default::default);

pub(crate) struct Account {
    id: u64,
    pub(crate) gate: Arc<AuthGate>,
    /// The account's summaries: each is a process of a few hundred MB, and nobody waits on most.
    all: Arc<Semaphore>,
    background: Arc<Semaphore>,
    /// The user's own calls running now (they hold no place), for the latency lines.
    work: Arc<AtomicUsize>,
    /// The last status read, and when; locked while it is read, so calls starting together
    /// share one check.
    status: tokio::sync::Mutex<Option<(Instant, AccountStatus)>>,
    /// The plan windows, read apart from calls.
    pub(crate) windows: Arc<Windows>,
    /// Codex permits one app-server writer per thread. Weak entries retain no finished call.
    writers: Mutex<HashMap<String, Weak<tokio::sync::Mutex<()>>>>,
    /// Its calls waiting, for its latency line.
    queue: timing::Queue,
}

/// Room for one CLI on its account, held while it runs.
pub(crate) struct Room {
    _all: Option<OwnedSemaphorePermit>,
    _background: Option<OwnedSemaphorePermit>,
    _work: Option<timing::Running>,
    _timing: timing::Admission,
}

/// The plan windows of the account whose CLI config lives in `dir`: its read under way and its
/// last, whoever asks (a Google account's `/usage`, `acp::quota`).
pub(crate) fn windows_of(dir: &Path) -> Arc<Windows> {
    // Shared: the account's own, which outlives this call.
    Arc::clone(&Account::of(dir).windows)
}

impl Account {
    /// The account whose CLI config lives in `dir`.
    pub(crate) fn of(dir: &Path) -> Arc<Account> {
        let mut accounts = ACCOUNTS.lock().unwrap_or_else(|p| p.into_inner());
        accounts
            .entry(gate::account_key(dir))
            .or_insert_with(|| {
                Arc::new(Account {
                    id: timing::account_id(),
                    gate: AuthGate::for_account(dir),
                    all: Arc::new(Semaphore::new(CLI_JOBS)),
                    background: Arc::new(Semaphore::new(BACKGROUND)),
                    // Shared with each running call's room, which outlives a borrow of this.
                    work: Arc::new(AtomicUsize::new(0)),
                    status: tokio::sync::Mutex::new(None),
                    windows: Arc::default(),
                    // Empty until a Codex thread is used; no session copies or persistent files.
                    writers: Mutex::new(HashMap::new()),
                    queue: timing::Queue::default(),
                })
            })
            .clone()
    }

    /// One writer per Codex thread, across connector instances using this account directory.
    pub(crate) fn writer(&self, thread: &str) -> Arc<tokio::sync::Mutex<()>> {
        let mut writers = self.writers.lock().unwrap_or_else(|p| p.into_inner());
        writers.retain(|_, writer| writer.strong_count() > 0);
        if let Some(writer) = writers.get(thread).and_then(Weak::upgrade) {
            return writer;
        }
        // Shared across async calls: an owned guard survives until its app server has exited.
        // A borrowed mutex cannot outlive this short registry lock.
        let writer = Arc::new(tokio::sync::Mutex::new(()));
        // Owned key: the account outlives the caller's temporary thread id. Weak avoids keeping
        // every past conversation's lock alive; expired keys leave on the next lookup.
        writers.insert(thread.to_string(), Arc::downgrade(&writer));
        writer
    }

    /// A fresh view can fall back to an ephemeral thread after the cache single-flight wait.
    /// An urgent summary never waits on its leader: it uses the thread only when already free.
    /// A native history has no equivalent fresh thread, so only cancellation ends its wait.
    pub(crate) async fn write_thread(
        &self,
        thread: &str,
        stop: &tokio_util::sync::CancellationToken,
        usage: ThreadUse,
    ) -> Result<Option<tokio::sync::OwnedMutexGuard<()>>, ()> {
        if stop.is_cancelled() {
            return Err(());
        }
        if matches!(usage, ThreadUse::Urgent) {
            // Its complete view allows an ephemeral thread immediately; preserve cache if free.
            return Ok(self.writer(thread).try_lock_owned().ok());
        }
        tokio::select! {
            biased;
            _ = stop.cancelled() => Err(()),
            writer = self.writer(thread).lock_owned() => Ok(Some(writer)),
            _ = tokio::time::sleep(crate::flight::WAIT), if matches!(usage, ThreadUse::Fresh) => Ok(None),
        }
    }

    /// A summary waits for room on the account (a compaction for its own share too); every call
    /// then goes through its auth gate: what a call holds while its CLI runs.
    pub(super) async fn enter(&self, lane: Lane) -> (Room, Pass) {
        self.enter_traced(lane, None).await
    }

    /// Whether a summary a turn waits on would find room now, beside the account's other ones.
    pub(crate) fn has_room(&self) -> bool {
        self.all.available_permits() > 0
    }

    pub(super) async fn enter_traced(&self, lane: Lane, claude_call: Option<u64>) -> (Room, Pass) {
        let mut timing = timing::Admission::new(self, claude_call, lane.waiting());
        if matches!(lane, Lane::Work) {
            let pass = timing
                .wait(self, timing::Stage::Authentication, self.gate.pass())
                .await;
            let running = timing::Running::new(&self.work);
            timing.running(self, true);
            let room = Room {
                _all: None,
                _background: None,
                _work: Some(running),
                _timing: timing,
            };
            return (room, pass);
        }
        // A summary waiting for room holds no place among those a turn waits on (docs/MEMORY.md
        // §4.1): marked from the first place it lacks to its room, or to its drop. A semaphore
        // hands a freed permit to its oldest waiter, so taking a free one never jumps the queue.
        let mut queued = None;
        // Shared semaphores: owned permits survive these borrows until the CLI exits. The
        // semaphores are never closed, so a permit always comes while admission remains alive.
        let background = if lane.waiting() {
            None
        } else if let Ok(permit) = Arc::clone(&self.background).try_acquire_owned() {
            Some(permit)
        } else {
            queued = lane.admission().map(alpaa_core::Queued::new);
            let admission = timing.id();
            // Shared semaphore: its owned permit survives admission until the process ends.
            let waiting = async {
                tokio::select! {
                  biased;
                  () = lane.promoted() => {
                      timing::promotion(admission, self.id, claude_call);
                      None
                  }
                  permit = Arc::clone(&self.background).acquire_owned() => permit.ok(),
                }
            };
            timing.wait(self, timing::Stage::Background, waiting).await
        };
        // Owned permit survives the admission future and is held until the CLI exits.
        let all = match Arc::clone(&self.all).try_acquire_owned() {
            Ok(permit) => Some(permit),
            Err(_) => {
                if queued.is_none() {
                    queued = lane.admission().map(alpaa_core::Queued::new);
                }
                timing
                    .wait(
                        self,
                        timing::Stage::Slots,
                        Arc::clone(&self.all).acquire_owned(),
                    )
                    .await
                    .ok()
            }
        };
        drop(queued);
        let pass = timing
            .wait(self, timing::Stage::Authentication, self.gate.pass())
            .await;
        timing.running(self, lane.waiting());
        let room = Room {
            _all: all,
            _background: background,
            _work: None,
            _timing: timing,
        };
        (room, pass)
    }

    /// The account's status: the last one read while it is trusted, else read now by `check`.
    pub(crate) async fn status(&self, check: impl Future<Output = AccountStatus>) -> AccountStatus {
        let mut last = self.status.lock().await;
        if let Some((at, status)) = &*last
            && at.elapsed() < trusted(status)
        {
            return status.clone();
        }
        let status = check.await;
        *last = Some((Instant::now(), status.clone()));
        status
    }

    /// The account's status read now, whatever was read before: what calls go by from then on
    /// (after a login, the app asks this way).
    pub(crate) async fn status_now(
        &self,
        check: impl Future<Output = AccountStatus>,
    ) -> AccountStatus {
        let mut last = self.status.lock().await;
        let status = check.await;
        *last = Some((Instant::now(), status.clone()));
        status
    }

    /// The account's session failed: the next call reads its status again.
    pub(crate) async fn forget_status(&self) {
        self.status.lock().await.take();
    }
}

fn trusted(status: &AccountStatus) -> Duration {
    match status {
        AccountStatus::ApiKey | AccountStatus::SignedOut => DOUBTED,
        AccountStatus::SignedIn { .. } | AccountStatus::Missing | AccountStatus::Unknown(_) => {
            TRUSTED
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU32, Ordering};

    #[test]
    fn one_account_per_dir() {
        let a = Account::of(Path::new("acct-room-a"));
        assert!(Arc::ptr_eq(&a, &Account::of(Path::new("acct-room-a"))));
        assert!(!Arc::ptr_eq(&a, &Account::of(Path::new("acct-room-b"))));
        assert!(Arc::ptr_eq(
            &a.gate,
            &AuthGate::for_account(Path::new("acct-room-a"))
        ));
    }

    #[tokio::test(start_paused = true)]
    async fn a_thread_writer_is_exclusive_but_cancellation_and_a_hedge_can_go_on() {
        let account = Account::of(Path::new("acct-thread-writer"));
        let first = account.writer("compactions").lock_owned().await;
        let same = Account::of(Path::new("acct-thread-writer"));
        assert!(same.writer("compactions").try_lock_owned().is_err());
        let other_thread = account.writer("conversation-a").try_lock_owned().unwrap();
        let other_account = Account::of(Path::new("acct-thread-writer-other"));
        let other = other_account
            .writer("compactions")
            .try_lock_owned()
            .unwrap();
        let stop = tokio_util::sync::CancellationToken::new();
        let wait = same.write_thread("compactions", &stop, ThreadUse::Native);
        tokio::pin!(wait);
        std::future::poll_fn(|cx| {
            assert!(std::future::Future::poll(wait.as_mut(), cx).is_pending());
            std::task::Poll::Ready(())
        })
        .await;
        stop.cancel();
        assert!(wait.await.is_err());
        assert!(same.writer("compactions").try_lock_owned().is_err());
        let start = Instant::now();
        let hedge = same
            .write_thread(
                "compactions",
                &tokio_util::sync::CancellationToken::new(),
                ThreadUse::Fresh,
            )
            .await
            .unwrap();
        assert!(hedge.is_none(), "a stuck leader must not hold its backup");
        assert_eq!(start.elapsed(), crate::flight::WAIT);
        let start = Instant::now();
        let urgent = same
            .write_thread(
                "compactions",
                &tokio_util::sync::CancellationToken::new(),
                ThreadUse::Urgent,
            )
            .await
            .unwrap();
        assert!(
            urgent.is_none(),
            "a waited summary must not queue behind a writer"
        );
        assert_eq!(start.elapsed(), Duration::ZERO);
        drop(first);
        let next = same.writer("compactions").try_lock_owned().unwrap();
        drop((next, other_thread, other));
    }

    #[tokio::test(start_paused = true)]
    async fn an_account_runs_so_many_summaries_and_never_queues_a_turn() {
        let account = Account::of(Path::new("acct-room-jobs"));
        // A fresh session: the gate lets every call through at once.
        account.gate.pass().await.begun();
        // Held to the end: the summaries' places below are all still theirs beside it.
        let _working = account.enter(Lane::Work).await;
        let mut held = Vec::new();
        for _ in 0..BACKGROUND {
            held.push(account.enter(Lane::Background).await);
        }
        let more = {
            let account = account.clone();
            tokio::spawn(async move { account.enter(Lane::Background).await.0 })
        };
        tokio::time::sleep(Duration::from_secs(1)).await;
        assert!(!more.is_finished(), "compactions have their share");
        let admission = alpaa_core::Admission::new();
        let promoted = account.enter(Lane::Summary(admission.clone()));
        tokio::pin!(promoted);
        std::future::poll_fn(|cx| {
            assert!(promoted.as_mut().poll(cx).is_pending());
            std::task::Poll::Ready(())
        })
        .await;
        assert!(admission.queued(), "a summary waiting for room says so");
        admission.promote();
        held.push(
            tokio::time::timeout(Duration::from_secs(1), promoted)
                .await
                .unwrap(),
        );
        assert!(!admission.queued(), "given its room, it holds a place");
        assert!(
            !more.is_finished(),
            "the older background call stays queued"
        );
        for _ in BACKGROUND + 1..CLI_JOBS {
            assert!(account.has_room());
            held.push(account.enter(Lane::Waiting).await);
        }
        assert!(!account.has_room(), "every summary of the account runs");
        let urgent = {
            let account = account.clone();
            tokio::spawn(async move { account.enter(Lane::Waiting).await.0 })
        };
        tokio::time::sleep(Duration::from_secs(1)).await;
        assert!(
            !urgent.is_finished(),
            "all summaries of the account share CLI_JOBS"
        );
        let turn = tokio::time::timeout(Duration::from_secs(1), account.enter(Lane::Work)).await;
        assert!(turn.is_ok(), "a turn starts beside them, never queued");
        held.pop();
        assert!(urgent.await.is_ok());
        held.clear();
        assert!(more.await.is_ok());
    }

    #[tokio::test(start_paused = true)]
    async fn the_status_is_read_once_and_trusted_for_a_while() {
        let account = Account::of(Path::new("acct-status"));
        let reads = Arc::new(AtomicU32::new(0));
        let read = |status: AccountStatus| {
            let reads = reads.clone();
            async move {
                reads.fetch_add(1, Ordering::SeqCst);
                status
            }
        };
        let signed_in = AccountStatus::SignedIn { plan: None };
        assert_eq!(account.status(read(signed_in.clone())).await, signed_in);
        assert_eq!(account.status(read(AccountStatus::ApiKey)).await, signed_in);
        assert_eq!(reads.load(Ordering::SeqCst), 1);
        tokio::time::sleep(TRUSTED).await;
        assert_eq!(
            account.status(read(AccountStatus::ApiKey)).await,
            AccountStatus::ApiKey,
            "read again once it is old"
        );
        assert_eq!(
            account.status(read(signed_in.clone())).await,
            AccountStatus::ApiKey
        );
        tokio::time::sleep(DOUBTED).await;
        assert_eq!(
            account.status(read(signed_in.clone())).await,
            signed_in,
            "a status that stops calls is soon read again"
        );
        assert_eq!(
            account.status_now(read(AccountStatus::SignedOut)).await,
            AccountStatus::SignedOut
        );
        account.forget_status().await;
        assert_eq!(account.status(read(signed_in.clone())).await, signed_in);
        assert_eq!(reads.load(Ordering::SeqCst), 5);
    }
}
