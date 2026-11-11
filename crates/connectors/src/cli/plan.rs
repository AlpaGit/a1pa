//! An account's plan windows (docs/CONNECTORS.md §3), as its CLI reads them without a model
//! call: Codex's app server, Claude Code's control protocol. One read at a time per account,
//! whoever asks; a read under way is joined, never doubled.
//!
//! A call tells the windows it read on its own connection (`told`). At rest (`read`), the engine
//! asks at most so often itself. A read may refresh the account's session like a call, so it
//! goes through the account's auth gate (§5.1).

use std::future::Future;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use alpaa_core::Event;
use tokio::sync::watch;
use tokio::time::Instant;

use super::offer::Offer;
use crate::gate::AuthGate;

/// An account's plan and its windows, as its CLI reads them.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PlanLimits {
    /// The subscription (`max`, `pro`, `plus`…), when the CLI tells it.
    pub plan: Option<String>,
    /// `Event::Window`s: `five_hour`, `seven_day`, or the window's length in minutes.
    pub windows: Vec<Event>,
    /// What the account offers (who it is, its models, its CLI's commands), when the read
    /// tells it.
    pub offer: Option<Offer>,
    /// A ChatGPT account's banked resets (Codex's `rateLimitResetCredits.availableCount`), when
    /// the read tells them.
    pub resets: Option<u32>,
}

/// An account's plan windows: the last read, and the read under way.
#[derive(Default)]
pub(crate) struct Windows {
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    /// The windows last read, and when.
    last: Option<(Instant, PlanLimits)>,
    /// Why the last read failed, if it did.
    failed: Option<String>,
    /// When the last read began.
    began: Option<Instant>,
    /// The read under way: `true` once it is done.
    reading: Option<watch::Receiver<bool>>,
}

impl Windows {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// Windows a call read itself, on its own connection: the last read, as if one had just
    /// been made (no read starts again at rest within the engine's pace). A
    /// window it does not name keeps what was read of it before.
    pub(crate) fn told(&self, mut limits: PlanLimits) {
        if let Some(before) = self.last() {
            let named = |w: &Event| match w {
                Event::Window { name, .. } => Some(name.clone()),
                _ => None,
            };
            let new: Vec<Option<String>> = limits.windows.iter().map(named).collect();
            limits.windows.extend(
                before
                    .windows
                    .into_iter()
                    .filter(|w| !new.contains(&named(w))),
            );
            limits.plan = limits.plan.or(before.plan);
            limits.offer = limits.offer.or(before.offer);
            limits.resets = limits.resets.or(before.resets);
        }
        let mut st = self.lock();
        let now = Instant::now();
        st.last = Some((now, limits));
        st.failed = None;
        st.began = Some(now);
    }

    /// The windows read now, or by the read under way, waited for; None: a read began within
    /// `every`, and what it read was told already.
    pub(crate) async fn read(
        self: &Arc<Self>,
        read: impl Future<Output = Result<PlanLimits, String>> + Send + 'static,
        every: Duration,
    ) -> Option<Result<PlanLimits, String>> {
        let mut done = self.start(read, every)?;
        let _ = done.wait_for(|done| *done).await;
        let failed = self.lock().failed.clone();
        Some(match failed {
            Some(why) => Err(why),
            None => self
                .last()
                .ok_or_else(|| "no plan windows read".to_string()),
        })
    }

    /// Starts a read unless one is under way (then: it) or one began within `gap` (None); what
    /// tells when the read is done.
    fn start(
        self: &Arc<Self>,
        read: impl Future<Output = Result<PlanLimits, String>> + Send + 'static,
        gap: Duration,
    ) -> Option<watch::Receiver<bool>> {
        let mut st = self.lock();
        if let Some(done) = &st.reading {
            return Some(done.clone());
        }
        if st.began.is_some_and(|at| at.elapsed() < gap) {
            return None;
        }
        let (tx, rx) = watch::channel(false);
        st.reading = Some(rx.clone());
        st.began = Some(Instant::now());
        drop(st);
        let me = self.clone();
        // Spawned: it lands whoever waits for it, for the next call.
        tokio::spawn(async move {
            let got = read.await;
            let mut st = me.lock();
            match got {
                Ok(limits) => {
                    st.last = Some((Instant::now(), limits));
                    st.failed = None;
                }
                Err(why) => {
                    tracing::debug!("the plan windows: {why}");
                    st.failed = Some(why);
                }
            }
            st.reading = None;
            drop(st);
            tx.send_replace(true);
        });
        Some(rx)
    }

    /// The windows last read, as of now: their reset times counted from now, and a window
    /// whose reset has passed since is a fresh one, unused.
    fn last(&self) -> Option<PlanLimits> {
        let st = self.lock();
        let (at, limits) = st.last.as_ref()?;
        let gone = at.elapsed().as_secs();
        let windows = limits
            .windows
            .iter()
            .map(|w| match w {
                Event::Window {
                    name,
                    used,
                    resets_in,
                } => {
                    let reset = resets_in.is_some_and(|s| s <= gone);
                    Event::Window {
                        name: name.clone(),
                        used: if reset { 0.0 } else { *used },
                        resets_in: resets_in.filter(|_| !reset).map(|s| s - gone),
                    }
                }
                other => other.clone(),
            })
            .collect();
        Some(PlanLimits {
            plan: limits.plan.clone(),
            windows,
            offer: limits.offer.clone(),
            resets: limits.resets,
        })
    }
}

/// A read through the account's auth gate: never beside another call that may be refreshing
/// the session. One that `answered` (the account's service took its session) makes it fresh.
pub(super) async fn gated(
    gate: Arc<AuthGate>,
    read: impl Future<Output = Result<PlanLimits, String>>,
    answered: fn(&PlanLimits) -> bool,
) -> Result<PlanLimits, String> {
    let mut pass = gate.pass().await;
    let got = read.await;
    if got.as_ref().is_ok_and(answered) {
        pass.begun();
    }
    got
}

#[cfg(test)]
mod tests {
    use super::*;

    fn five_hours(used: f32) -> PlanLimits {
        PlanLimits {
            plan: None,
            windows: vec![Event::Window {
                name: "five_hour".into(),
                used,
                resets_in: Some(3600),
            }],
            offer: None,
            resets: None,
        }
    }

    #[tokio::test(start_paused = true)]
    async fn windows_are_read_once_at_a_time_and_not_too_often() {
        let windows = Arc::new(Windows::default());
        let reads = Arc::new(std::sync::atomic::AtomicU32::new(0));
        let read = |used: f32, ms: u64| {
            let reads = reads.clone();
            async move {
                reads.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                tokio::time::sleep(Duration::from_millis(ms)).await;
                Ok::<_, String>(five_hours(used))
            }
        };
        let used = |l: Option<Result<PlanLimits, String>>| match l {
            Some(Ok(l)) => match &l.windows[..] {
                [Event::Window { used, .. }] => Some(*used),
                _ => None,
            },
            _ => None,
        };
        let (a, b) = tokio::join!(
            windows.read(read(0.1, 1000), Duration::ZERO),
            windows.read(read(0.9, 1000), Duration::ZERO)
        );
        assert_eq!(
            (used(a), used(b)),
            (Some(0.1), Some(0.1)),
            "the read under way is joined"
        );
        assert_eq!(reads.load(std::sync::atomic::Ordering::SeqCst), 1);
        assert_eq!(
            windows.read(read(0.2, 100), Duration::from_secs(300)).await,
            None,
            "at rest, none within the engine's own pace"
        );
        assert_eq!(
            used(windows.read(read(0.3, 100), Duration::ZERO).await),
            Some(0.3),
            "asked for now, a read goes"
        );
        assert_eq!(reads.load(std::sync::atomic::Ordering::SeqCst), 2);
        tokio::time::sleep(Duration::from_secs(3600)).await;
        assert_eq!(
            windows.last().map(|l| l.windows),
            Some(vec![Event::Window {
                name: "five_hour".into(),
                used: 0.0,
                resets_in: None
            }]),
            "past its reset, a window is a fresh one"
        );
        let failed = windows
            .read(
                async { Err::<PlanLimits, _>("no app server".to_string()) },
                Duration::ZERO,
            )
            .await;
        assert_eq!(failed, Some(Err("no app server".to_string())));
    }

    #[tokio::test(start_paused = true)]
    async fn a_call_tells_its_windows_and_keeps_the_others() {
        let window = |name: &str, used: f32| Event::Window {
            name: name.into(),
            used,
            resets_in: None,
        };
        let windows = Windows::default();
        let offer = Offer {
            identity: Some("someone@example.com".into()),
            ..Offer::default()
        };
        windows.told(PlanLimits {
            plan: Some("pro".into()),
            windows: vec![window("five_hour", 0.2), window("seven_day", 0.5)],
            offer: Some(offer.clone()),
            resets: None,
        });
        windows.told(PlanLimits {
            plan: None,
            windows: vec![window("five_hour", 0.3)],
            offer: None,
            resets: None,
        });
        let last = windows.last().expect("told");
        assert_eq!(last.plan.as_deref(), Some("pro"));
        assert_eq!(
            last.offer,
            Some(offer),
            "a turn's windows keep the offer read before"
        );
        assert_eq!(
            last.windows,
            vec![window("five_hour", 0.3), window("seven_day", 0.5)]
        );
    }

    #[tokio::test(start_paused = true)]
    async fn only_an_answered_read_makes_the_session_fresh() {
        let gate = AuthGate::new(crate::gate::FRESH, crate::gate::GUARD);
        let some = |l: &PlanLimits| !l.windows.is_empty();
        let empty = PlanLimits::default();
        let got = gated(gate.clone(), async { Ok(empty.clone()) }, some).await;
        assert_eq!(got, Ok(empty));
        assert!(!gate.fresh(), "no window: nothing says the session works");
        let _ = gated(gate.clone(), async { Ok(five_hours(0.2)) }, some).await;
        assert!(gate.fresh());
    }
}
