//! Single flight of authentication per account (docs/CONNECTORS.md §5.1).
//!
//! A CLI refreshes its own session; many calls refreshing at once with rotating refresh tokens
//! invalidate each other and sign the account out. So at startup, after a pause, or after an
//! authentication error, one call goes first; the others wait until its response begins (the
//! session is fresh then) or its call ends, and go in parallel.
//!
//! The wait follows the first call to its real end, not a few seconds as single flight's
//! does: a CLI's cold start, then a token refresh, then a long prompt read can take well over
//! ten seconds, and letting everyone go then is the very race this prevents. `GUARD` only
//! frees the others from a first call that is truly stuck (a CLI silent for minutes).

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex, MutexGuard};
use std::time::Duration;

use tokio::sync::watch;
use tokio::time::Instant;

/// How long a session counts as fresh after a response began.
pub const FRESH: Duration = Duration::from_secs(300);

/// How long the others wait on a first call that neither began nor ended, at most.
pub const GUARD: Duration = Duration::from_secs(120);

static GATES: LazyLock<Mutex<HashMap<PathBuf, Arc<AuthGate>>>> = LazyLock::new(Default::default);

/// One account, however its config dir is spelled (relative or not, `/` or `\`, and on
/// Windows in any case): two spellings sharing nothing would let their calls refresh the same
/// session at once.
pub(crate) fn account_key(dir: &Path) -> PathBuf {
    let dir = std::path::absolute(dir).unwrap_or_else(|_| dir.to_path_buf());
    let text = dir.to_string_lossy();
    let separators: &[char] = if cfg!(windows) { &['/', '\\'] } else { &['/'] };
    let text = text.trim_end_matches(separators);
    if cfg!(windows) {
        PathBuf::from(text.replace('/', "\\").to_lowercase())
    } else {
        PathBuf::from(text)
    }
}

/// One account's gate.
pub struct AuthGate {
    state: Mutex<State>,
    fresh: Duration,
    wait: Duration,
}

#[derive(Default)]
struct State {
    fresh_until: Option<Instant>,
    /// The call that went first, while its response has not begun.
    leader: Option<(u64, watch::Receiver<bool>)>,
    next: u64,
}

/// A call's way through the gate: say when its response began, or that its session failed.
pub struct Pass {
    lead: Option<(Arc<AuthGate>, u64, watch::Sender<bool>)>,
    gate: Arc<AuthGate>,
}

impl Pass {
    /// The account answered: its session is fresh.
    pub fn begun(&mut self) {
        let mut st = self.gate.lock();
        st.fresh_until = Some(Instant::now() + self.gate.fresh);
        drop(st);
        self.release();
    }

    /// The account refused the session: the next call goes alone first.
    pub fn signed_out(&mut self) {
        self.gate.lock().fresh_until = None;
        self.release();
    }

    fn release(&mut self) {
        if let Some((gate, id, tx)) = self.lead.take() {
            let mut st = gate.lock();
            if st.leader.as_ref().is_some_and(|(lid, _)| *lid == id) {
                st.leader = None;
            }
            drop(st);
            tx.send_replace(true);
        }
    }
}

impl Drop for Pass {
    fn drop(&mut self) {
        self.release();
    }
}

impl AuthGate {
    pub fn new(fresh: Duration, wait: Duration) -> Arc<AuthGate> {
        Arc::new(AuthGate {
            state: Mutex::new(State::default()),
            fresh,
            wait,
        })
    }

    /// The gate of the account whose CLI config lives in `dir`: every connector on that account
    /// shares it.
    pub fn for_account(dir: &Path) -> Arc<AuthGate> {
        let mut gates = GATES.lock().unwrap_or_else(|p| p.into_inner());
        gates
            .entry(account_key(dir))
            .or_insert_with(|| AuthGate::new(FRESH, GUARD))
            .clone()
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// The session is known fresh: a pass goes at once and leads nothing.
    pub fn fresh(&self) -> bool {
        self.lock()
            .fresh_until
            .is_some_and(|until| until > Instant::now())
    }

    /// Waits for the call that went first, if any, until its response begins or it ends (`wait`
    /// at most); leads if the session is not known fresh.
    pub async fn pass(self: &Arc<Self>) -> Pass {
        let deadline = Instant::now() + self.wait;
        loop {
            let mut ready = {
                let mut st = self.lock();
                let now = Instant::now();
                if st.fresh_until.is_some_and(|until| until > now) {
                    return Pass {
                        lead: None,
                        gate: self.clone(),
                    };
                }
                match &st.leader {
                    Some((_, ready)) => ready.clone(),
                    None => {
                        st.next += 1;
                        let id = st.next;
                        let (tx, rx) = watch::channel(false);
                        st.leader = Some((id, rx));
                        return Pass {
                            lead: Some((self.clone(), id, tx)),
                            gate: self.clone(),
                        };
                    }
                }
            };
            if tokio::time::timeout_at(deadline, ready.wait_for(|done| *done))
                .await
                .is_err()
            {
                tracing::debug!("auth gate: the first call is late, going anyway");
                return Pass {
                    lead: None,
                    gate: self.clone(),
                };
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test(start_paused = true)]
    async fn one_goes_first_then_all() {
        let gate = AuthGate::new(FRESH, GUARD);
        let mut first = gate.pass().await;
        assert!(first.lead.is_some());
        assert!(!gate.fresh());
        let g = gate.clone();
        let second = tokio::spawn(async move { g.pass().await.lead.is_some() });
        tokio::time::sleep(Duration::from_secs(1)).await;
        assert!(!second.is_finished());
        first.begun();
        assert!(gate.fresh());
        assert!(
            !second.await.unwrap(),
            "fresh: goes at once, leading nothing"
        );
        assert!(gate.pass().await.lead.is_none());
        tokio::time::sleep(FRESH).await;
        assert!(
            gate.pass().await.lead.is_some(),
            "after a pause one goes first again"
        );
    }

    #[tokio::test(start_paused = true)]
    async fn a_slow_first_call_holds_the_others_until_it_begins() {
        let gate = AuthGate::new(FRESH, GUARD);
        let mut first = gate.pass().await;
        let g = gate.clone();
        let second = tokio::spawn(async move { g.pass().await.lead.is_some() });
        // A cold start, a refresh and a long prompt: far past single flight's few seconds.
        tokio::time::sleep(Duration::from_secs(40)).await;
        assert!(
            !second.is_finished(),
            "nobody goes before the session is fresh"
        );
        first.begun();
        assert!(!second.await.unwrap());

        let gate = AuthGate::new(FRESH, GUARD);
        let first = gate.pass().await;
        let g = gate.clone();
        let second = tokio::spawn(async move { g.pass().await.lead.is_some() });
        tokio::time::sleep(Duration::from_secs(30)).await;
        drop(first);
        assert!(
            second.await.unwrap(),
            "a first call that ended without a response hands over"
        );
    }

    #[tokio::test(start_paused = true)]
    async fn a_signed_out_call_hands_over_and_the_wait_is_bounded() {
        let gate = AuthGate::new(FRESH, GUARD);
        let mut first = gate.pass().await;
        let g = gate.clone();
        let second = tokio::spawn(async move { g.pass().await.lead.is_some() });
        tokio::time::sleep(Duration::from_millis(5)).await;
        first.signed_out();
        assert!(
            second.await.unwrap(),
            "the next call goes first in its place"
        );

        let _stuck = gate.pass().await;
        let start = Instant::now();
        let late = gate.pass().await;
        assert!(late.lead.is_none());
        assert_eq!(start.elapsed(), GUARD);
    }

    #[test]
    fn one_account_however_spelled() {
        let a = account_key(Path::new("acct-key/"));
        assert_eq!(a, account_key(Path::new("acct-key")));
        assert!(a.is_absolute());
        if cfg!(windows) {
            assert_eq!(a, account_key(Path::new("ACCT-KEY")));
        }
    }

    #[test]
    fn one_gate_per_account() {
        let a = AuthGate::for_account(Path::new("acct-a"));
        assert!(Arc::ptr_eq(&a, &AuthGate::for_account(Path::new("acct-a"))));
        assert!(!Arc::ptr_eq(
            &a,
            &AuthGate::for_account(Path::new("acct-b"))
        ));
    }
}
