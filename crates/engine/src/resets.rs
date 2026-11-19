//! A ChatGPT account's banked resets (docs/CONNECTORS.md §3): a reserve the user spends at will,
//! one at a time, that brings the account's windows back to zero. Codex's app server counts them
//! with every read of the windows, and spends one on `account/rateLimitResetCredit/consume`.
//!
//! Never spent on its own: a reserve does not come back. A front end asks (`Engine::use_reset`)
//! once its countdown with "Undo" ran out (AGENTS.md §3.7: undo rather than confirm). The windows
//! are read again on the same connection, and whatever waited on the limit goes on by the usual
//! wake-up (`relimit`). An attempt keeps its key until Codex answers it: tried again after an
//! answer that never came, it is the same attempt (Codex then says it was spent already), never a
//! second reset.

use std::collections::HashMap;
use std::sync::Arc;

use alpaa_connectors::{ResetOutcome, ResetSpent};
use alpaa_core::{BoxFuture, Event};
use parking_lot::Mutex;

use crate::config::{ConnectorConfig, ConnectorKind, Paths};
use crate::connect::PlanLimits;
use crate::events::EngineEvent;
use crate::{Engine, Inner};

/// Spends one banked reset of an account under a key (the attempt's), and reads its windows
/// again; the app passes `connect::reset_spender()` (tests and demos pass fakes).
pub type ResetSpender = Arc<
    dyn Fn(&ConnectorConfig, &Paths, String) -> BoxFuture<'static, Result<ResetSpent, String>>
        + Send
        + Sync,
>;

/// What spending a reset came to, as the front ends say it.
pub type ResetSaid = Result<ResetOutcome, String>;

/// The spender, and the key of each account's attempt not answered yet.
#[derive(Default)]
pub(crate) struct Resets {
    spender: std::sync::OnceLock<ResetSpender>,
    keys: Mutex<HashMap<String, String>>,
}

/// A key no other attempt has: the moment and a random number from the process's hasher.
fn new_key() -> String {
    use std::hash::{BuildHasher, Hasher};
    let mut h = std::collections::hash_map::RandomState::new().build_hasher();
    h.write_i64(crate::conversations::now_ms());
    format!(
        "a1pa-{}-{:016x}",
        crate::conversations::now_ms(),
        h.finish()
    )
}

impl Engine {
    /// From now on, spends banked resets with `spender` (the app passes
    /// `connect::reset_spender()`); an engine that is not given it spends none.
    pub fn spend_resets(&self, spender: ResetSpender) {
        let _ = self.inner.resets.spender.set(spender);
    }

    /// Spends one of `connector`'s banked resets (a ChatGPT account's), on the user's gesture
    /// alone: what it came to is told (`EngineEvent::ResetSpent`), the windows read again.
    pub fn use_reset(&self, connector: &str) {
        let Some(config) = self
            .inner
            .config
            .read()
            .connectors
            .iter()
            .find(|c| c.id == connector)
            .cloned()
        else {
            return;
        };
        if config.kind != ConnectorKind::ChatgptAccount {
            return;
        }
        // Shared with the task that spends it.
        let inner = Arc::clone(&self.inner);
        self.inner
            .rt
            .spawn(async move { inner.spend_reset(config).await });
    }
}

impl Inner {
    async fn spend_reset(self: Arc<Self>, config: ConnectorConfig) {
        let id = config.id.as_str();
        // The account spent on: the windows its answer tells are its own (`record_plan`).
        let era = self.usage.lock().era(id);
        let said: ResetSaid = if self.pretend.get().is_some() {
            Ok(self.pretend_reset(id))
        } else {
            let Some(spender) = self.resets.spender.get().cloned() else {
                return;
            };
            // The attempt's key: the one not answered yet, else a new one. Owned by the map and
            // by the call.
            let key = self
                .resets
                .keys
                .lock()
                .entry(config.id.clone())
                .or_insert_with(new_key)
                .clone();
            match spender(&config, &self.paths, key).await {
                Ok(spent) => {
                    self.resets.keys.lock().remove(id);
                    match spent.limits {
                        Some(limits) => self.record_plan(id, limits, era),
                        // The windows did not come with the answer: read now.
                        None => {
                            // Shared with the read, which outlives this call; the config owned
                            // by it.
                            let inner = Arc::clone(&self);
                            let c = config.clone();
                            self.rt.spawn(async move {
                                inner.read_plan(&c, std::time::Duration::ZERO).await
                            });
                        }
                    }
                    Ok(spent.outcome)
                }
                Err(why) => {
                    tracing::info!("connector {id}: a banked reset: {why}");
                    // The provider's words as every front end shows them (`words::plain`).
                    Err(crate::words::plain(&why))
                }
            }
        };
        // Spent (now, or by the attempt whose answer was lost): what waited on the account's
        // limits goes on at once, whatever its windows told.
        if matches!(
            said,
            Ok(ResetOutcome::Reset | ResetOutcome::AlreadyRedeemed)
        ) {
            self.reset_spent(id);
        }
        let _ = self.events.send(EngineEvent::ResetSpent {
            // Owned: the event goes to every front end.
            connector: config.id.clone(),
            said,
        });
    }

    /// A scenario's account spends a reset of the ones it seeded: its windows back to zero.
    fn pretend_reset(self: &Arc<Self>, id: &str) -> ResetOutcome {
        let (outcome, era) = {
            let mut usage = self.usage.lock();
            let era = usage.era(id);
            let left = usage.get(id).and_then(|u| u.resets).unwrap_or(0);
            let outcome = if left == 0 {
                ResetOutcome::NoCredit
            } else {
                usage.resets(id, left - 1);
                ResetOutcome::Reset
            };
            (outcome, era)
        };
        if outcome == ResetOutcome::Reset {
            let names: Vec<(String, Option<i64>)> = self
                .usage
                .lock()
                .get(id)
                .map(|u| {
                    u.windows
                        .iter()
                        .filter(|(n, _)| !crate::usage::stand_in(n))
                        // Owned: the windows are written again below, under the lock.
                        .map(|(n, w)| (n.clone(), w.resets_at))
                        .collect()
                })
                .unwrap_or_default();
            let now = crate::limits::now_ms();
            let windows = names
                .into_iter()
                .map(|(name, at)| Event::Window {
                    name,
                    used: 0.0,
                    resets_in: at.map(|at| u64::try_from((at - now).max(0) / 1000).unwrap_or(0)),
                })
                .collect();
            self.record_plan(
                id,
                PlanLimits {
                    windows,
                    ..PlanLimits::default()
                },
                era,
            );
        } else {
            self.save_usage();
            self.emit_connectors();
        }
        outcome
    }
}
