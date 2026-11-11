//! What every connector on one account shares, whichever conversation runs it: one config dir
//! is one account, so its single flight of authentication, how many CLIs it runs at once, its
//! last sign-in status and its plan windows are kept by that dir, for the whole process.

use std::collections::HashMap;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::Duration;

use tokio::sync::{OwnedSemaphorePermit, Semaphore};
use tokio::time::Instant;

use super::AccountStatus;
use super::plan::Windows;
use crate::gate::{self, AuthGate, Pass};
use crate::models::CLI_JOBS;

/// How long a status that lets calls run is trusted: as long as a session counts as fresh, so
/// it is read again about when the auth gate makes one call go first again.
const TRUSTED: Duration = gate::FRESH;

/// How long a status that stops calls (signed out, an API key) is trusted: briefly, so a login
/// made outside the app is seen by the next call.
const DOUBTED: Duration = Duration::from_secs(10);

/// How many calls nobody waits on (compactions, titles: `Ask::foreground` false) an account runs
/// at once: fewer than all its calls, so a call the user waits on always finds room beside them.
const BACKGROUND: usize = CLI_JOBS - 2;

static ACCOUNTS: LazyLock<Mutex<HashMap<PathBuf, Arc<Account>>>> = LazyLock::new(Default::default);

pub(crate) struct Account {
    pub(crate) gate: Arc<AuthGate>,
    /// Every CLI of the account: each is a process of a few hundred MB.
    all: Arc<Semaphore>,
    background: Arc<Semaphore>,
    /// The last status read, and when; locked while it is read, so calls starting together
    /// share one check.
    status: tokio::sync::Mutex<Option<(Instant, AccountStatus)>>,
    /// The plan windows, read apart from calls.
    pub(crate) windows: Arc<Windows>,
}

/// Room for one CLI on its account, held while it runs.
pub(crate) struct Room {
    _all: Option<OwnedSemaphorePermit>,
    _background: Option<OwnedSemaphorePermit>,
}

impl Account {
    /// The account whose CLI config lives in `dir`.
    pub(crate) fn of(dir: &Path) -> Arc<Account> {
        let mut accounts = ACCOUNTS.lock().unwrap_or_else(|p| p.into_inner());
        accounts
            .entry(gate::account_key(dir))
            .or_insert_with(|| {
                Arc::new(Account {
                    gate: AuthGate::for_account(dir),
                    all: Arc::new(Semaphore::new(CLI_JOBS)),
                    background: Arc::new(Semaphore::new(BACKGROUND)),
                    status: tokio::sync::Mutex::new(None),
                    windows: Arc::default(),
                })
            })
            .clone()
    }

    /// Waits for room on the account (a compaction for its own share too), then through its
    /// auth gate: what a call holds while its CLI runs.
    pub(crate) async fn enter(&self, background: bool) -> (Room, Pass) {
        // The semaphores are never closed: a permit always comes.
        let background = if background {
            self.background.clone().acquire_owned().await.ok()
        } else {
            None
        };
        let all = self.all.clone().acquire_owned().await.ok();
        let room = Room {
            _all: all,
            _background: background,
        };
        (room, self.gate.pass().await)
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
    async fn an_account_runs_so_many_clis_and_keeps_room_for_turns() {
        let account = Account::of(Path::new("acct-room-jobs"));
        // A fresh session: the gate lets every call through at once.
        account.gate.pass().await.begun();
        let mut held = Vec::new();
        for _ in 0..BACKGROUND {
            held.push(account.enter(true).await);
        }
        let more = {
            let account = account.clone();
            tokio::spawn(async move { account.enter(true).await.0 })
        };
        tokio::time::sleep(Duration::from_secs(1)).await;
        assert!(!more.is_finished(), "compactions have their share");
        for _ in BACKGROUND..CLI_JOBS {
            held.push(account.enter(false).await);
        }
        let turn = {
            let account = account.clone();
            tokio::spawn(async move { account.enter(false).await.0 })
        };
        tokio::time::sleep(Duration::from_secs(1)).await;
        assert!(
            !turn.is_finished(),
            "all calls of the account share CLI_JOBS"
        );
        held.pop();
        assert!(turn.await.is_ok());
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
