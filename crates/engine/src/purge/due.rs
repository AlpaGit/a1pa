//! What the upkeep moves now, read from the list: the families settled long enough go to the
//! trash, the conversations in the trash long enough go for good.
//!
//! A family is a conversation and its branches, as the list shows them in one row; it is
//! settled when its latest member is (by hand, or inactive for the list's delay,
//! `sections`). Its settling counts from its last activity, and the activity of the
//! conversations it started (they go to the trash with it): a family settled by hand counts
//! from there too, the moment it was settled being written nowhere. A conversation started by
//! another one that is not in the trash goes with that one, never on its own. Nothing that
//! works, waits for the user, has a wake-up, a goal or a message on its way goes; nor a pinned
//! family, nor a room.

use std::collections::{HashMap, HashSet};

use crate::Inner;
use crate::conversations::Meta;

use super::DAY_MS;

/// When a family is due.
#[derive(Clone, Copy, Debug)]
pub(super) enum When {
    /// Settled for this many days.
    After(u32),
    /// Settled at all: the palette's "Move settled conversations to the trash".
    Now,
}

/// The members of the families settled for `days` at `now`: to the trash, each with its
/// children.
pub(super) fn settled_for(inner: &Inner, days: u32, now: i64) -> Vec<String> {
    due_in(inner, When::After(days), now)
}

/// The members of every family settled at `now`.
pub(super) fn settled_now(inner: &Inner, now: i64) -> Vec<String> {
    due_in(inner, When::Now, now)
}

/// The conversations that went to the trash before `before` (ms since the epoch).
pub(super) fn trashed_before(inner: &Inner, before: i64) -> Vec<String> {
    inner
        .convs
        .lock()
        .iter()
        .filter(|m| m.trashed.is_some_and(|at| at < before))
        // Owned: the ids outlive the list's lock.
        .map(|m| m.id.clone())
        .collect()
}

fn due_in(inner: &Inner, when: When, now: i64) -> Vec<String> {
    let put_away = inner.config.read().put_away_days();
    // What works or waits on the user now (RAM only): read before the list's lock, which
    // `at_work` must not be taken under.
    let held: HashSet<String> = {
        // Owned: the ids, for the checks below without the list's lock.
        let ids: Vec<String> = inner.convs.lock().iter().map(|m| m.id.clone()).collect();
        ids.into_iter()
            .filter(|id| inner.at_work(id) || inner.approvals.waits(id))
            .collect()
    };
    let convs = inner.convs.lock();
    // Borrowed: every meta, once, for the families.
    let metas: Vec<&Meta> = convs.iter().collect();
    due(&metas, &|m| held.contains(&m.id), put_away, when, now)
}

/// Whether `m` must stay where it is whatever its age: something in it is alive.
fn alive(m: &Meta) -> bool {
    m.room.is_some()
        || !m.wakes.is_empty()
        || m.goal.is_some()
        || !m.questions.is_empty()
        || !m.queue.is_empty()
        || !m.sending.is_empty()
}

/// The members of the families of `metas` due by `when` at `now` (the list's delay `put_away`
/// days, 0: never), `held` saying which work or wait on the user now.
pub(super) fn due(
    metas: &[&Meta],
    held: &dyn Fn(&Meta) -> bool,
    put_away: u32,
    when: When,
    now: i64,
) -> Vec<String> {
    let by_id: HashMap<&str, &Meta> = metas.iter().map(|m| (m.id.as_str(), *m)).collect();
    let live = |id: &str| by_id.get(id).is_some_and(|m| m.trashed.is_none());
    // Each conversation's family: the root its branches lead up to.
    let root_of = |m: &Meta| -> String {
        let mut at = m;
        // A chain of branches never loops; bounded all the same.
        for _ in 0..metas.len() {
            match at.parent.as_ref().and_then(|p| by_id.get(p.id.as_str())) {
                Some(up) if up.id != at.id => at = up,
                _ => break,
            }
        }
        // Owned: the root's id keys the families below.
        at.id.clone()
    };
    let mut families: HashMap<String, Vec<&Meta>> = HashMap::new();
    let mut started: HashMap<&str, Vec<&Meta>> = HashMap::new();
    for m in metas.iter().filter(|m| m.trashed.is_none()) {
        families.entry(root_of(m)).or_default().push(m);
        if let Some(by) = m.launched_by.as_deref() {
            started.entry(by).or_default().push(m);
        }
    }
    let mut out = Vec::new();
    for members in families.values() {
        // Started by a conversation out of the trash: it goes with that one.
        let led = members.iter().any(|m| {
            m.launched_by
                .as_deref()
                .is_some_and(|by| live(by) && !members.iter().any(|o| o.id == by))
        });
        if led {
            continue;
        }
        let Some(latest) = members.iter().max_by_key(|m| m.updated) else {
            continue;
        };
        if members.iter().any(|m| m.pinned.is_some())
            || latest.snoozed.is_some_and(|until| until > now)
        {
            continue;
        }
        // The family and what it started, below it: they go together.
        let mut all: Vec<&Meta> = members.clone();
        let mut seen: HashSet<&str> = all.iter().map(|m| m.id.as_str()).collect();
        let mut k = 0;
        while k < all.len() {
            if let Some(children) = started.get(all[k].id.as_str()) {
                for c in children {
                    let family = families.get(&root_of(c)).map_or(&[][..], Vec::as_slice);
                    for f in std::iter::once(c).chain(family) {
                        if seen.insert(f.id.as_str()) {
                            all.push(f);
                        }
                    }
                }
            }
            k += 1;
        }
        if all.iter().any(|m| alive(m) || held(m)) {
            continue;
        }
        let last = all
            .iter()
            .map(|m| m.back.map_or(m.updated, |b| b.max(m.updated)))
            .max()
            .unwrap_or(latest.updated);
        // Since when it is settled: its last activity, or past the list's delay.
        let since = if latest.settled {
            last
        } else if put_away > 0 {
            last + i64::from(put_away) * DAY_MS
        } else {
            continue;
        };
        let is_due = match when {
            When::Now => since <= now,
            When::After(days) => since + i64::from(days) * DAY_MS <= now,
        };
        if is_due {
            // Owned: the ids outlive the list's lock.
            out.extend(members.iter().map(|m| m.id.clone()));
        }
    }
    // Sorted: a list's order never hangs on a hash table's.
    out.sort_unstable();
    out
}
