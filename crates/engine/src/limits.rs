//! Connectors at their usage limit (docs/CONNECTORS.md §4): what a limit binds (the whole
//! account, or one model or family of it: `scope`) is set aside until it lifts, so neither a turn,
//! nor the automatic switch, nor a compaction asks it again in a loop. The account's other models
//! still answer.
//!
//! A limit lifts at the first reset of the used-up windows of its scope (an account that told
//! none read lately is read at once, `plans`, and its own reset replaces the guess); as soon as
//! those windows, read again, show room (an early reset, a plan changed); or when a call on it
//! answers. Room lifts a limit once in a row: refused again all the same, those windows did not
//! tell what refused, and the next limit waits for its reset. Whatever waits, a message the user
//! sends is tried once at once (`chat::call`): a refused request costs nothing.
//!
//! Every wait here runs on the wall clock (`wall`): a machine asleep across a reset goes on when
//! it wakes.

mod scope;
mod wall;

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use alpaa_core::Pick;
use tokio_util::sync::CancellationToken;

pub(crate) use scope::{Scope, refusal_scope};
pub(crate) use wall::{sleep_until, sleep_until_system};

use crate::Inner;
use crate::usage::{self, Window};

/// The wall clock of the limits, the plan windows and their waits (ms since the epoch). In a
/// test whose runtime's clock is paused (`start_paused`), it moves with that simulated clock, so
/// a reset comes when the test's time reaches it, never after as long a real wait: a paused
/// runtime's instants are ahead of the system's by what the test advanced (behind, by what it
/// spent without a timer), any other's are the system's own. a1pa itself reads the system's.
pub(crate) fn now_ms() -> i64 {
    if !crate::saver::tested() {
        return crate::conversations::now_ms();
    }
    // The system's time and instant taken once per test process, then moved by the runtime's
    // instant since: exact, and never going back.
    static ANCHOR: std::sync::OnceLock<(std::time::SystemTime, std::time::Instant)> =
        std::sync::OnceLock::new();
    let (wall, real) =
        *ANCHOR.get_or_init(|| (std::time::SystemTime::now(), std::time::Instant::now()));
    let simulated = tokio::time::Instant::now().into_std();
    let moved = match simulated.checked_duration_since(real) {
        Some(since) => wall.checked_add(since),
        None => wall.checked_sub(real.duration_since(simulated)),
    };
    moved
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .and_then(|d| i64::try_from(d.as_millis()).ok())
        .unwrap_or_else(crate::conversations::now_ms)
}

/// How long a connector at its limit is set aside when its provider did not say when the limit
/// resets: then it is asked once more (a refused request costs nothing).
const WAIT_MS: i64 = 15 * 60 * 1000;

/// Two reports of one reset differ by this much at most: the providers tell it in whole
/// seconds, counted from when each report came.
const JITTER_MS: i64 = 5_000;

/// A plan window a call told.
pub(crate) struct Told {
    /// As the usage book keeps it (`usage::of_call`).
    pub name: String,
    pub used: f32,
    /// When it resets (ms since the epoch).
    pub resets_at: Option<i64>,
}

/// A connector's usage limits, by what they bind.
#[derive(Default)]
pub(crate) struct Held {
    by: BTreeMap<Scope, Limit>,
    /// Scopes whose last limit windows with room lifted, and no call answered since: if the
    /// next refusal comes all the same, those windows did not tell what refused, and they no
    /// longer lift its limit (else each read with room would ask again, in a loop).
    doubted: BTreeSet<Scope>,
}

struct Limit {
    /// Until when (ms since the epoch).
    until: i64,
    /// The provider's windows of its scope seen used up while it lasts: once none of its scope
    /// is any more, read again, it lifts.
    bound: BTreeSet<String>,
    /// Windows with room lift it (see `Held::doubted`).
    room: bool,
    /// Stops the wait that frees it at `until` (one per limit: a new time replaces it).
    park: CancellationToken,
}

impl Drop for Limit {
    fn drop(&mut self) {
        self.park.cancel();
    }
}

impl Inner {
    /// A window a call on `pick` told: to the usage book, and to `told`, which the call's end
    /// reads. The window a limit's message makes waits for that end (`limit`), which knows
    /// what the limit binds. Answers whether the book changed.
    pub(crate) fn told_window(
        &self,
        pick: &Pick,
        name: &str,
        used: f32,
        resets_in: Option<u64>,
        told: &mut Vec<Told>,
    ) -> bool {
        let name = usage::of_call(name, &pick.model);
        let resets_at = resets_in.map(|s| now_ms() + i64::try_from(s).unwrap_or(0) * 1000);
        let kept = !usage::stand_in(&name);
        if kept {
            self.usage
                .lock()
                .window(&pick.connector, &name, used, resets_in);
        }
        told.push(Told {
            name,
            used,
            resets_at,
        });
        kept
    }

    /// A call on `pick` met a usage limit binding `scope` (`refusal_scope`; `told`: the windows
    /// the call told): set aside until that scope's used-up windows reset (else for a while).
    /// Answers until when (ms since the epoch).
    pub(crate) fn limit(self: &Arc<Self>, pick: &Pick, scope: Scope, told: &[Told]) -> i64 {
        let connector = pick.connector.as_str();
        let now = now_ms();
        let (until, bound, guessed) = {
            let mut usage = self.usage.lock();
            // What the message said, kept for what the limit binds: a model's limit is not
            // the account's gauge.
            let name = match scope.key() {
                Some(key) => format!("{}:{key}", usage::LIMIT),
                None => usage::LIMIT.to_string(),
            };
            let mut guessed = false;
            for t in told.iter().filter(|t| usage::stand_in(&t.name)) {
                let w = Window {
                    used: t.used,
                    resets_at: t.resets_at,
                    seen_at: now,
                };
                usage.put(connector, &name, w);
                guessed = true;
            }
            let u = usage.get(connector);
            let until = u
                .and_then(|u| u.limit_resets_at(scope.key(), now))
                .unwrap_or(now + WAIT_MS);
            let bound = u.map(|u| u.spent(scope.key(), now)).unwrap_or_default();
            (until, bound.into_iter().collect(), guessed)
        };
        if guessed {
            self.save_usage();
        }
        let park = self.park(connector, scope.clone(), until);
        {
            let mut limits = self.limits.lock();
            let held = limits.entry(connector.to_string()).or_default();
            let room = !held.doubted.contains(&scope);
            held.by.insert(
                scope.clone(),
                Limit {
                    until,
                    bound,
                    room,
                    park,
                },
            );
        }
        self.emit_connectors();
        // An account tells its own windows' resets when asked: asked now, the reset shown and
        // waited for is its own, not a guess or a window read a while ago. Claude's and Codex's
        // readers know only the windows of every model: a model's own limit learns nothing from
        // them. A Google account's tells each group's, which binds the model refused.
        let account = self
            .config
            .read()
            .connectors
            .iter()
            .find(|c| c.id == connector && c.kind.is_account())
            .cloned();
        if let Some(c) = account
            && (scope == Scope::Account || c.kind == crate::config::ConnectorKind::GoogleAccount)
            && self.plans.get().is_some()
        {
            // Shared with the read, which outlives this call; at most one every three minutes,
            // however many refusals come (`plans::cadence::FLOOR`).
            let inner = Arc::clone(self);
            self.rt
                .spawn(async move { inner.read_plan(&c, crate::plans::cadence::FLOOR).await });
        }
        until
    }

    /// New windows came for a connector: each of its limits waits until its scope's used-up
    /// windows reset, or lifts if those that held it show room now. What waits on them looks
    /// again at once.
    pub(crate) fn relimit(self: &Arc<Self>, connector: &str) {
        let now = now_ms();
        let (moved, lifted) = {
            let usage = self.usage.lock();
            let u = usage.get(connector);
            let mut limits = self.limits.lock();
            let Some(held) = limits.get_mut(connector) else {
                return;
            };
            let mut moved = Vec::new();
            let mut lifted = Vec::new();
            for (scope, limit) in held.by.iter_mut().filter(|(_, l)| l.until > now) {
                let key = scope.key();
                if let Some(u) = u {
                    limit.bound.extend(u.spent(key, now));
                }
                match u.and_then(|u| u.spent_reset(key, now)) {
                    // The same reset told again is no move.
                    Some(at) if (at - limit.until).abs() > JITTER_MS => {
                        limit.until = at;
                        moved.push((scope.clone(), at));
                    }
                    Some(_) => {}
                    // Used up with no reset told: it waits as it was.
                    None if u.is_some_and(|u| u.spent_any(key, now)) => {}
                    // What held it shows room: an early reset, a plan changed.
                    None if limit.room && !limit.bound.is_empty() => lifted.push(scope.clone()),
                    // Never told by a window (only by words), or doubted: until its reset.
                    None => {}
                }
            }
            for scope in &lifted {
                held.by.remove(scope);
                held.doubted.insert(scope.clone());
            }
            (moved, lifted)
        };
        for (scope, until) in moved.iter().cloned() {
            let park = self.park(connector, scope.clone(), until);
            let mut limits = self.limits.lock();
            match limits.get_mut(connector).and_then(|h| h.by.get_mut(&scope)) {
                Some(limit) if limit.until == until => {
                    std::mem::replace(&mut limit.park, park).cancel();
                }
                _ => park.cancel(),
            }
        }
        if !lifted.is_empty() {
            self.forget(connector, |key| lifted.iter().any(|s| s.key() == key));
        }
        if !moved.is_empty() || !lifted.is_empty() {
            self.emit_connectors();
            // Each conversation waiting on a limit looks again: it goes, or waits until then.
            self.resume_limited();
        }
    }

    /// A call on `pick` was answered: whatever limited that model on its connector is over (an
    /// early reset, usage bought), and windows with room are trusted again for it.
    pub(crate) fn unlimit(self: &Arc<Self>, pick: &Pick) {
        let lifted = {
            let mut limits = self.limits.lock();
            limits.get_mut(&pick.connector).is_some_and(|held| {
                held.doubted.retain(|s| !s.binds(&pick.model));
                let before = held.by.len();
                held.by.retain(|s, _| !s.binds(&pick.model));
                held.by.len() != before
            })
        };
        // The guesses the answer proves wrong go, held or not: the account's, and the model's.
        self.forget(&pick.connector, |key| {
            key.is_none_or(|key| crate::connect::binds(key, &pick.model))
        });
        if lifted {
            self.emit_connectors();
            self.resume_limited();
        }
    }

    /// A banked reset was spent on `connector`: every limit it held lifts at once (whatever
    /// the windows say, or failed to say), its guesses go, and what waited on them goes on.
    pub(crate) fn reset_spent(self: &Arc<Self>, connector: &str) {
        let lifted = {
            let mut limits = self.limits.lock();
            limits.get_mut(connector).is_some_and(|held| {
                held.doubted.clear();
                let by = std::mem::take(&mut held.by);
                for limit in by.values() {
                    limit.park.cancel();
                }
                !by.is_empty()
            })
        };
        self.forget(connector, |_| true);
        if lifted {
            self.emit_connectors();
            self.resume_limited();
        }
    }

    /// The stand-ins of the scopes `gone` names go: what they guessed is over.
    fn forget(&self, connector: &str, gone: impl Fn(Option<&str>) -> bool) {
        if self.usage.lock().drop_stand_ins(connector, gone) {
            self.save_usage();
            self.emit_connectors();
        }
    }

    /// At `until`, the limit of `scope` lifts, if it still ends then: the picker shows it free
    /// again (what waited on it has its own wake-up). The token stops the wait.
    fn park(self: &Arc<Self>, connector: &str, scope: Scope, until: i64) -> CancellationToken {
        let id = connector.to_string();
        let weak = Arc::downgrade(self);
        let token = CancellationToken::new();
        let stop = token.clone();
        self.rt.spawn(async move {
            tokio::select! {
                _ = sleep_until(until) => {}
                _ = stop.cancelled() => return,
            }
            let Some(inner) = weak.upgrade() else {
                return;
            };
            let cleared = {
                let mut limits = inner.limits.lock();
                limits.get_mut(&id).is_some_and(|held| {
                    let ends = held.by.get(&scope).is_some_and(|l| l.until == until);
                    if ends {
                        held.by.remove(&scope);
                    }
                    ends
                })
            };
            if cleared {
                inner.emit_connectors();
            }
        });
        token
    }

    /// Until when every model of a connector is at its limit; None: not all of them are.
    pub(crate) fn limited(&self, connector: &str) -> Option<i64> {
        let now = now_ms();
        let limits = self.limits.lock();
        let until = limits.get(connector)?.by.get(&Scope::Account)?.until;
        (until > now).then_some(until)
    }

    /// Until when `pick`'s model can't be asked on its connector (the account's limit, or the
    /// model's own); None: it can.
    pub(crate) fn limited_for(&self, pick: &Pick) -> Option<i64> {
        let now = now_ms();
        let limits = self.limits.lock();
        limits
            .get(&pick.connector)?
            .by
            .iter()
            .filter(|(s, l)| l.until > now && s.binds(&pick.model))
            .map(|(_, l)| l.until)
            .max()
    }

    /// A connector's models (or families: `opus`) at their own limit, until when.
    pub(crate) fn limited_models(&self, connector: &str) -> BTreeMap<String, i64> {
        let now = now_ms();
        let limits = self.limits.lock();
        limits
            .get(connector)
            .map(|held| {
                held.by
                    .iter()
                    .filter(|(_, l)| l.until > now)
                    .filter_map(|(s, l)| Some((s.key()?.to_string(), l.until)))
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Whether a connector can be asked at all, as far as we know: built, and signed in.
    pub(crate) fn reachable(&self, connector: &str) -> bool {
        self.provider(connector).is_some()
            && self
                .links
                .lock()
                .get(connector)
                .copied()
                .unwrap_or_default()
                .reachable()
    }

    /// Whether `pick` can take a call now, as far as we know: its connector reachable, its model
    /// under its limits.
    pub(crate) fn usable_for(&self, pick: &Pick) -> bool {
        self.reachable(&pick.connector) && self.limited_for(pick).is_none()
    }
}
