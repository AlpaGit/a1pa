//! What the command line hears from the engine: where its link stands, the turns, their failures,
//! the approvals they wait on, and a count of every change, which a wait wakes on
//! (`Watch::until`).

use std::collections::HashMap;
use std::sync::{Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use alpaa_engine::host::{FrontEvent, LinkState};
use alpaa_engine::{EngineEvent, Failure, TurnState};

/// What the client heard from the engine.
#[derive(Default)]
pub(super) struct Heard {
    pub link: Option<LinkState>,
    pub turns: HashMap<String, TurnState>,
    /// Failures said since the command began, by conversation.
    pub failures: HashMap<String, Failure>,
    /// Failures the engine told as they stood when the command linked: shown on screen, from
    /// turns before the command (`main` moves them here).
    pub shown: HashMap<String, Failure>,
    /// The approvals each conversation waits on (their ids).
    pub asks: HashMap<String, Vec<String>>,
    /// Every change heard, counted: a wait looks again once it moves.
    pub changes: u64,
}

#[derive(Default)]
pub(super) struct Watch {
    heard: Mutex<Heard>,
    changed: Condvar,
}

impl Watch {
    /// What was heard, whatever a thread that panicked holding it left.
    pub fn heard(&self) -> MutexGuard<'_, Heard> {
        self.heard.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn hear(&self, ev: FrontEvent) {
        let mut h = self.heard();
        match ev {
            FrontEvent::Link(state) => {
                // A new link: what was told of the turns is void, the engine tells them again as
                // they stand.
                if matches!(state, LinkState::Connected | LinkState::Hosting) {
                    h.turns.clear();
                    h.asks.clear();
                }
                h.link = Some(state);
            }
            FrontEvent::Engine(ev) => match *ev {
                EngineEvent::Turn { id, state, .. } => {
                    // A turn that asks anew: a failure said before it is no longer its word.
                    if matches!(state, TurnState::Running | TurnState::Settling) {
                        h.failures.remove(&id);
                    }
                    h.turns.insert(id, state);
                }
                EngineEvent::Failure { id, failure } => {
                    h.failures.insert(id, failure);
                }
                EngineEvent::Approval { id, approval } => {
                    h.asks.entry(id).or_default().push(approval.id);
                }
                EngineEvent::Approved { id, approval, .. } => {
                    if let Some(a) = h.asks.get_mut(&id) {
                        a.retain(|x| *x != approval);
                    }
                }
                _ => return,
            },
        }
        h.changes += 1;
        drop(h);
        self.changed.notify_all();
    }

    /// Waits until `done` holds of what was heard, `within` at most: whether it did.
    pub fn until(&self, within: Duration, mut done: impl FnMut(&mut Heard) -> bool) -> bool {
        let end = Instant::now() + within;
        let mut h = self.heard();
        loop {
            if done(&mut h) {
                return true;
            }
            let left = end.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return false;
            }
            h = match self.changed.wait_timeout(h, left) {
                Ok((h, _)) => h,
                Err(e) => e.into_inner().0,
            };
        }
    }
}

/// Whether the link reached an engine.
pub(super) fn linked(link: &Option<LinkState>) -> bool {
    matches!(
        link,
        Some(LinkState::Hosting | LinkState::Connected | LinkState::CaughtUp { .. })
    )
}
