//! How often an account's plan windows are read at rest (docs/CONNECTORS.md §3): as often as
//! the account matters, never more than once in `FLOOR` (once a minute, `URGENT_MS`, for the
//! account at work while a window climbs toward its line). After each read, the next is planned
//! from what moved (`plan`): half the interval when the account's fullest window moved a point,
//! half again as long when it did not, up to five minutes for the account at work (a call within
//! `ACTIVE_FOR`) and ten for the others; an account used up every ten minutes; never later than
//! a window's reset plus a minute. The accounts the automatic switch may move to are read at the
//! floor while an account at work in its list is near a line (`NEAR`), so a move goes by fresh
//! windows. A read that fails waits 30 s, then twice as long each time, ten minutes at most. A
//! pass reads `PER_PASS` accounts at most, the most overdue first, and `AT_ONCE` reads run at a
//! time whoever asks: never every account at once.
//!
//! An account's usage service may take about thirty reads an hour from a client before it
//! refuses it for up to an hour; `FLOOR` keeps each account at twenty an hour at most, the
//! Usage page included, which leaves room for what the user asks.

use std::collections::HashMap;
use std::hash::{BuildHasher, Hasher, RandomState};

use parking_lot::Mutex;
use tokio::sync::Semaphore;

/// Never two reads of an account closer than this (ms): twenty an hour at most.
pub(crate) const FLOOR_MS: i64 = 180_000;
/// The same, as the connectors' own gap between two reads.
pub(crate) const FLOOR: std::time::Duration = std::time::Duration::from_millis(FLOOR_MS as u64);
/// The account at work while one of its windows climbs to within `NEAR` of its line: read this
/// often, until it crosses the line (the switch leaves) or stops climbing.
const URGENT_MS: i64 = 60_000;
/// How near a line an account at work makes the switch's other accounts worth reading at the
/// floor, and the climb urgent.
pub(crate) const NEAR: f32 = 0.15;
/// A window that moved this much between two reads is being used somewhere.
pub(crate) const MOVED: f32 = 0.01;
/// Shares of whole percents compared as the percents they are: 30 % to 31 % is a point.
pub(crate) const EPS: f32 = 1e-4;
/// The account at work: read this often by default, never less than every `ACTIVE_MAX_MS`.
const ACTIVE_MS: i64 = 180_000;
const ACTIVE_MAX_MS: i64 = 300_000;
/// Any other account: by default, and at most.
const OTHER_MS: i64 = 300_000;
const OTHER_MAX_MS: i64 = 600_000;
/// An account used up: its reset is what changes, and it is read just after it.
const SPENT_MS: i64 = 600_000;
/// On battery, but for the account at work and the switch's reads near a line: a CLI started
/// for little wakes the machine.
const BATTERY_MS: i64 = 900_000;
/// An account that answered a call within this is the one at work.
const ACTIVE_FOR_MS: i64 = 30 * 60_000;
/// After a reset, the read that sees it.
const AFTER_RESET_MS: i64 = 60_000;
/// After failed reads: this long after the first, twice as long after each next one, at most
/// `BACKOFF_MAX_MS`.
const BACKOFF_MS: i64 = 30_000;
const BACKOFF_MAX_MS: i64 = 600_000;
/// After reads the provider refused (a key without the right to list its models): the same
/// answer comes soon again, so the wait starts where the other ends and doubles to a day. A key
/// changed is read at once all the same (`key_models`), and a restart starts again.
const REFUSED_MS: i64 = 600_000;
const REFUSED_MAX_MS: i64 = 86_400_000;
/// A gesture of the user's that touches a key whose reads were refused reads it at once, even
/// during that wait (`Cadence::touch`), once this often at most that way.
const TOUCH_MS: i64 = 60_000;
/// The windows the automatic switch trusts: told within this. Older ones (reads failing for an
/// hour) say nothing it can go by any more.
pub(crate) const STALE_MS: i64 = 3_600_000;
/// The accounts a pass reads at most, and the reads that run at once.
pub(crate) const PER_PASS: usize = 2;
const AT_ONCE: usize = 2;
/// Each planned interval moves by a tenth either way, so the reads of several accounts and
/// processes drift apart.
const JITTER: f64 = 0.1;

/// What this run knows of an account's reads, in memory only. Copied: a few small numbers.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Kept {
    /// When its last read at rest ended (ms).
    pub tried: Option<i64>,
    /// Its reads that failed in a row since its last one that worked.
    pub failures: u32,
    /// When it last answered a call (ms).
    pub called: Option<i64>,
    /// The interval its last read planned (ms), and when that put the next one.
    pub interval: Option<i64>,
    pub next: Option<i64>,
    /// When its last read that worked ended (ms): the floor counts from there.
    pub ok: Option<i64>,
    /// Its last read failed because the provider refused it (`Cadence::refused`).
    pub refused: bool,
    /// When a gesture of the user's last read it during that wait (`Cadence::touch`).
    pub touched: Option<i64>,
}

/// The least time between two reads of account `k` that work: a minute while it climbs toward
/// its line (`URGENT_MS`), else `FLOOR`.
pub(crate) fn floor_of(k: &Kept) -> std::time::Duration {
    match k.interval == Some(URGENT_MS) {
        true => std::time::Duration::from_millis(URGENT_MS as u64),
        false => FLOOR,
    }
}

/// One more failed read of `k`: failures of the other kind (an outage after refusals, a refusal
/// after outages) start the count again, each waits as its own kind does.
fn failed(k: &mut Kept, refused: bool) {
    if k.refused != refused {
        k.failures = 0;
    }
    k.refused = refused;
    k.failures = k.failures.saturating_add(1);
}

/// The wait after `failures` reads failed in a row: 30 s, then twice as long each time; after
/// refusals, 10 min, then twice as long each time, a day at most.
fn backoff(failures: u32, refused: bool) -> i64 {
    let (first, most) = match refused {
        true => (REFUSED_MS, REFUSED_MAX_MS),
        false => (BACKOFF_MS, BACKOFF_MAX_MS),
    };
    first
        .saturating_mul(1 << failures.saturating_sub(1).min(8))
        .min(most)
}

/// An account, as the cadence weighs it. Copied: a few small numbers.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Account {
    pub kept: Kept,
    /// When its windows were last told (a read, or a call's own).
    pub told: Option<i64>,
    /// The automatic switch may move a conversation to it.
    pub rotation: bool,
    /// When its used-up window resets, if one is.
    pub spent_until: Option<i64>,
    /// An account at work in the switch's list is near a line, or its windows say nothing: one
    /// the switch may move to is read at the floor.
    pub near: bool,
}

/// What a read that worked saw, against what was known before it. Copied: a few small numbers.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Seen {
    /// The account answered a call within `ACTIVE_FOR_MS`.
    pub active: bool,
    /// Its fullest window before the read and after it (None: none told).
    pub before: Option<f32>,
    pub after: Option<f32>,
    /// One of its windows climbed a point to within `NEAR` of its own line.
    pub climbing: bool,
    /// A window used up, and when the last such one resets.
    pub spent: bool,
    pub spent_reset: Option<i64>,
    /// Its next reset of any window, ahead.
    pub next_reset: Option<i64>,
}

/// After a read that worked at `now`: when the next is due and the interval that sets it.
/// `jitter`: from -1 to 1.
pub(crate) fn plan(prev: Option<i64>, s: &Seen, now: i64, jitter: f64) -> (i64, i64) {
    let (default, ceiling) = match s.active {
        true => (ACTIVE_MS, ACTIVE_MAX_MS),
        false => (OTHER_MS, OTHER_MAX_MS),
    };
    let base = prev.unwrap_or(default);
    let mut interval = match (s.before, s.after) {
        (Some(b), Some(a)) if (a - b).abs() + EPS >= MOVED => (base / 2).max(FLOOR_MS),
        (Some(_), Some(_)) => (base.saturating_mul(3) / 2).clamp(FLOOR_MS, ceiling),
        _ => default,
    };
    if s.active && s.climbing {
        interval = URGENT_MS;
    }
    if s.spent {
        interval = interval.max(SPENT_MS);
    }
    let spread = 1.0 + JITTER * jitter.clamp(-1.0, 1.0);
    let mut next = now.saturating_add((interval as f64 * spread) as i64);
    let reset = match s.spent {
        true => s.spent_reset,
        false => s.next_reset,
    };
    if let Some(r) = reset.filter(|r| *r > now) {
        next = next.min(r.saturating_add(AFTER_RESET_MS));
    }
    (next, interval)
}

/// A number from -1 to 1 from the system's random source.
pub(crate) fn jitter() -> f64 {
    let bits = RandomState::new().build_hasher().finish();
    (bits as f64 / u64::MAX as f64) * 2.0 - 1.0
}

/// When account `a` is due for a read (ms): now or earlier means now.
pub(crate) fn due(a: &Account, now: i64, on_battery: bool) -> i64 {
    let active = a.kept.called.is_some_and(|t| now - t < ACTIVE_FOR_MS);
    let urgent = a.kept.interval == Some(URGENT_MS);
    // The latest word of its windows: a read of ours, or a call's own.
    let last = a.kept.tried.max(a.told);
    if a.kept.failures > 0 {
        // Failed reads: the wait alone, as the reads that work keep their floor.
        return a.kept.tried.map_or(now, |t| {
            t.saturating_add(backoff(a.kept.failures, a.kept.refused))
        });
    }
    let mut at = {
        let interval = a.kept.interval.unwrap_or(match active {
            true => ACTIVE_MS,
            false => OTHER_MS,
        });
        match (a.kept.tried, a.told) {
            // A call told its windows since our last read: the next counts from there.
            (tried, Some(told)) if tried.is_none_or(|t| told > t) => told.saturating_add(interval),
            (Some(tried), _) => a.kept.next.unwrap_or(tried.saturating_add(interval)),
            (None, _) => now,
        }
    };
    let near = a.near && a.rotation && !active;
    if on_battery && !near && !urgent {
        let pace = if active { OTHER_MS } else { BATTERY_MS };
        at = at.max(last.map_or(now, |l| l.saturating_add(pace)));
    }
    if near {
        at = at.min(last.map_or(now, |l| l.saturating_add(FLOOR_MS)));
    }
    if let Some(reset) = a.spent_until {
        at = at.min(reset.saturating_add(AFTER_RESET_MS));
    }
    let floor = if urgent { URGENT_MS } else { FLOOR_MS };
    match a.kept.ok {
        Some(ok) => at.max(ok.saturating_add(floor)),
        None => at,
    }
}

/// Which of `accounts` a pass reads now: those due, the most overdue first, `PER_PASS` at most.
pub(crate) fn pass<'a, K>(
    accounts: impl Iterator<Item = (K, &'a Account)>,
    now: i64,
    on_battery: bool,
) -> Vec<K> {
    // Allocated: the accounts due, a few, once a pass.
    let mut due: Vec<(i64, K)> = accounts
        .map(|(k, a)| (due(a, now, on_battery), k))
        .filter(|(at, _)| *at <= now)
        .collect();
    due.sort_by_key(|(at, _)| *at);
    due.into_iter().take(PER_PASS).map(|(_, k)| k).collect()
}

/// The accounts' reads at rest, as this run knows them.
pub(crate) struct Cadence {
    by: Mutex<HashMap<String, Kept>>,
    /// `AT_ONCE` reads at a time, whoever asks.
    pub(crate) reading: Semaphore,
}

impl Default for Cadence {
    fn default() -> Cadence {
        Cadence {
            by: Mutex::new(HashMap::new()),
            reading: Semaphore::new(AT_ONCE),
        }
    }
}

impl Cadence {
    /// What is known of account `id`'s reads.
    pub(crate) fn kept(&self, id: &str) -> Kept {
        self.by.lock().get(id).copied().unwrap_or_default()
    }

    /// Whether account `id` may be read at `now`, whoever asks: never within `every` of a read
    /// that worked, nor before the wait failed ones call for.
    pub(crate) fn may_read(&self, id: &str, now: i64, every: i64) -> bool {
        let k = self.kept(id);
        if k.failures > 0 {
            return k
                .tried
                .is_none_or(|t| now >= t.saturating_add(backoff(k.failures, k.refused)));
        }
        k.ok.is_none_or(|t| now - t >= every)
    }

    /// A read of account `id` ended at `now`; `planned`: when it worked, the next one and its
    /// interval (`plan`); None: it failed.
    pub(crate) fn tried(&self, id: &str, now: i64, planned: Option<(i64, i64)>) {
        let mut by = self.by.lock();
        // Owned: the map keeps the id, once per account.
        let k = by.entry(id.to_string()).or_default();
        k.tried = Some(now);
        match planned {
            Some((next, interval)) => {
                k.failures = 0;
                k.refused = false;
                k.ok = Some(now);
                k.next = Some(next);
                k.interval = Some(interval);
            }
            None => failed(k, false),
        }
    }

    /// A read of `id` the provider refused ended at `now`: a failure, waited on longer.
    pub(crate) fn refused(&self, id: &str, now: i64) {
        let mut by = self.by.lock();
        // Owned: the map keeps the id, once per account.
        let k = by.entry(id.to_string()).or_default();
        k.tried = Some(now);
        failed(k, true);
    }

    /// A gesture of the user's touched key `id` at `now` (its row opened, the picker opened on
    /// it, one of its models chosen): whether it is read at once, even during its wait. Only a
    /// key whose last read the provider refused, once a `TOUCH_MS` at most that way (the read is
    /// counted as asked here); any other keeps its pace, which a gesture does not change. Such a
    /// read that fails changes no wait (`key_models`): without a gesture, they stay as they were.
    pub(crate) fn touch(&self, id: &str, now: i64) -> bool {
        let mut by = self.by.lock();
        let Some(k) = by.get_mut(id) else {
            return false;
        };
        let again =
            k.refused && k.failures > 0 && k.touched.is_none_or(|t| now - t >= TOUCH_MS || now < t);
        if again {
            k.touched = Some(now);
        }
        again
    }

    /// What was known of `id`'s reads goes: another key behind the same connector.
    pub(crate) fn forget(&self, id: &str) {
        self.by.lock().remove(id);
    }

    /// Connector `id` answered a call at `now`: the account at work, read more often.
    pub(crate) fn called(&self, id: &str, now: i64) {
        let mut by = self.by.lock();
        match by.get_mut(id) {
            Some(k) => k.called = Some(now),
            None => {
                // Owned: the map keeps the id, once per connector that ever answers.
                by.insert(
                    id.to_string(),
                    Kept {
                        called: Some(now),
                        ..Kept::default()
                    },
                );
            }
        }
    }
}

#[cfg(test)]
mod tests;
