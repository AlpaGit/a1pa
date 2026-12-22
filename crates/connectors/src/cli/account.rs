//! What every connector on one account shares, whichever conversation runs it: one config dir
//! is one account, so its single flight of authentication, the count of background calls,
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

mod timing;

/// How long a status that lets calls run is trusted: as long as a session counts as fresh, so
/// it is read again about when the auth gate makes one call go first again.
const TRUSTED: Duration = gate::FRESH;

/// How long a status that stops calls (signed out, an API key) is trusted: briefly, so a login
/// made outside the app is seen by the next call.
const DOUBTED: Duration = Duration::from_secs(10);

/// Background calls such as titles each launch a CLI. Keep the existing per-account limit.
const BACKGROUND: usize = 10;

/// A small value carried through account checks before a CLI starts.
#[derive(Clone, Copy)]
pub(super) enum Lane {
    Work,
    Background,
}

impl Lane {
    pub(super) fn waiting(self) -> bool {
        matches!(self, Self::Work)
    }

    pub(super) fn of(ask: &alpaa_core::Ask) -> Self {
        if ask.foreground {
            Self::Work
        } else {
            Self::Background
        }
    }
}

static ACCOUNTS: LazyLock<Mutex<HashMap<PathBuf, Arc<Account>>>> = LazyLock::new(Default::default);

pub(crate) struct Account {
    id: u64,
    pub(crate) gate: Arc<AuthGate>,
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
                    // Shared with owned permits held until the background CLI exits.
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

    /// Native history has one writer. Only cancellation ends its wait.
    pub(crate) async fn write_thread(
        &self,
        thread: &str,
        stop: &tokio_util::sync::CancellationToken,
    ) -> Result<tokio::sync::OwnedMutexGuard<()>, ()> {
        tokio::select! {
            biased;
            _ = stop.cancelled() => Err(()),
            writer = self.writer(thread).lock_owned() => Ok(writer),
        }
    }

    pub(super) async fn enter(&self, lane: Lane) -> (Room, Pass) {
        self.enter_traced(lane, None).await
    }

    pub(super) async fn enter_traced(&self, lane: Lane, claude_call: Option<u64>) -> (Room, Pass) {
        let mut timing = timing::Admission::new(self, claude_call, lane.waiting());
        // Owned permits survive admission until the CLI exits. This semaphore is never closed.
        let background = match lane {
            Lane::Work => None,
            Lane::Background => timing
                .wait(
                    self,
                    timing::Stage::Background,
                    Arc::clone(&self.background).acquire_owned(),
                )
                .await
                .ok(),
        };
        let pass = timing
            .wait(self, timing::Stage::Authentication, self.gate.pass())
            .await;
        timing.running(self, lane.waiting());
        let room = Room {
            _background: background,
            _work: lane.waiting().then(|| timing::Running::new(&self.work)),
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

    /// Whether no turn of a1pa's runs a CLI on the account now, in the foreground or in the
    /// background. Its other uses (a read of the windows, a deletion, a reset, a login) are not
    /// counted.
    pub(crate) fn idle(&self) -> bool {
        self.work.load(std::sync::atomic::Ordering::Relaxed) == 0
            && self.background.available_permits() == BACKGROUND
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
    async fn a_thread_writer_is_exclusive_and_cancellable() {
        let account = Account::of(Path::new("acct-thread-writer"));
        let first = account.writer("conversation-b").lock_owned().await;
        let same = Account::of(Path::new("acct-thread-writer"));
        assert!(same.writer("conversation-b").try_lock_owned().is_err());
        let other_thread = account.writer("conversation-a").try_lock_owned().unwrap();
        let other_account = Account::of(Path::new("acct-thread-writer-other"));
        let other = other_account
            .writer("conversation-b")
            .try_lock_owned()
            .unwrap();
        let stop = tokio_util::sync::CancellationToken::new();
        let wait = same.write_thread("conversation-b", &stop);
        tokio::pin!(wait);
        std::future::poll_fn(|cx| {
            assert!(std::future::Future::poll(wait.as_mut(), cx).is_pending());
            std::task::Poll::Ready(())
        })
        .await;
        stop.cancel();
        assert!(wait.await.is_err());
        assert!(same.writer("conversation-b").try_lock_owned().is_err());
        drop(first);
        let next = same.writer("conversation-b").try_lock_owned().unwrap();
        drop((next, other_thread, other));
    }

    #[tokio::test(start_paused = true)]
    async fn an_account_limits_background_calls_and_never_queues_a_turn() {
        let account = Account::of(Path::new("acct-room-jobs"));
        // A fresh session: the gate lets every call through at once.
        account.gate.pass().await.begun();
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
        assert!(!more.is_finished(), "background calls have their share");
        let turn = tokio::time::timeout(Duration::from_secs(1), account.enter(Lane::Work)).await;
        assert!(turn.is_ok(), "a turn starts beside them, never queued");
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
