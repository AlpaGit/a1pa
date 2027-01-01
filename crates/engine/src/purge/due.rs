//! What the upkeep moves now, read from the list: the families settled long enough go to the
//! trash, the conversations in the trash long enough go for good.
//!
//! A family is a conversation and its branches, as the list shows them in one row; it is
//! settled when its latest member is (by hand, or inactive for the list's delay,
//! `sections`). Its settling counts from its last activity, and the activity of the
//! conversations it started (they go to the trash with it): a family settled by hand counts
//! from there too, the moment it was settled being written nowhere. A family goes whatever the
//! state of the conversation that started it (its report stays in that one's journal), but
//! never while something is alive in it or below it, in what it started at any depth: a turn at
//! work or waiting for the user, a question still asked, a wake-up, a goal, a message on its way,
//! a room, a pin, a snooze. A live child keeps its whole tree, since a family takes what it
//! started with it.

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

/// Whether something in `m` is alive, whatever its age: a room, a wake-up, a goal, a question
/// still asked or an answer not told yet, a message queued or on its way.
fn alive(m: &Meta) -> bool {
    m.room.is_some()
        || !m.wakes.is_empty()
        || crate::longrun::runs(m)
        || m.goal.is_some()
        || crate::questions::pending(&m.questions)
        || !m.queue.is_empty()
        || !m.sending.is_empty()
}

/// No place: a meta in the trash has no family, a family not seen yet no slot.
const NONE: usize = usize::MAX;

/// A family of branches out of the trash, by the places of its members in the list.
struct Family {
    /// Its most recently updated member.
    latest: usize,
    /// Its members' last activity.
    last: i64,
    /// Something in it is alive, pinned or snoozed: it stays, with what started it.
    keep: bool,
    /// The families its members started.
    kids: Vec<usize>,
}

/// The members of the families of `metas` due by `when` at `now` (the list's delay `put_away`
/// days, 0: never), `held` saying which work or wait on the user now. Linear in the list: each
/// family's tree is folded once, bottom up, however many families share it.
pub(super) fn due(
    metas: &[&Meta],
    held: &dyn Fn(&Meta) -> bool,
    put_away: u32,
    when: When,
    now: i64,
) -> Vec<String> {
    let n = metas.len();
    // Borrowed: each id's place in the list, made once per pass.
    let at: HashMap<&str, usize> = metas
        .iter()
        .enumerate()
        .map(|(k, m)| (m.id.as_str(), k))
        .collect();
    // Allocated: each meta's family, by the place of the root its branches lead up to (through
    // those in the trash too, as the list draws it), each chain walked once.
    let mut root = vec![NONE; n];
    // Reused for every chain: the places walked up from one meta.
    let mut chain: Vec<usize> = Vec::new();
    for k in 0..n {
        chain.clear();
        let mut i = k;
        let top = loop {
            if root[i] != NONE {
                break root[i];
            }
            chain.push(i);
            match metas[i].parent.as_ref().and_then(|p| at.get(p.id.as_str())) {
                // A chain of branches never loops; a damaged one stops where it would.
                Some(&up) if !chain.contains(&up) => i = up,
                _ => break i,
            }
        };
        for &c in &chain {
            root[c] = top;
        }
    }
    // Allocated: the families, and each live meta's (by place); one slot per root.
    let mut families: Vec<Family> = Vec::new();
    let mut family = vec![NONE; n];
    let mut slot = vec![NONE; n];
    for (k, m) in metas.iter().enumerate() {
        if m.trashed.is_some() {
            continue;
        }
        let r = root[k];
        if slot[r] == NONE {
            slot[r] = families.len();
            families.push(Family {
                latest: k,
                last: i64::MIN,
                keep: false,
                kids: Vec::new(),
            });
        }
        let f = &mut families[slot[r]];
        family[k] = slot[r];
        if m.updated >= metas[f.latest].updated {
            f.latest = k;
        }
        f.last = f.last.max(m.back.map_or(m.updated, |b| b.max(m.updated)));
        f.keep |= m.pinned.is_some() || alive(m) || held(m);
    }
    for f in &mut families {
        f.keep |= metas[f.latest].snoozed.is_some_and(|until| until > now);
    }
    for (k, m) in metas.iter().enumerate() {
        let Some(&by) = m.launched_by.as_deref().and_then(|b| at.get(b)) else {
            continue;
        };
        let (from, to) = (family[by], family[k]);
        // Started by one in the trash: no family above it here.
        if from != NONE && to != NONE && from != to {
            families[from].kids.push(to);
        }
    }
    // Each family's tree folded bottom up: kept if anything in it is, and its last activity.
    // 0: not seen, 1: on the walk's path, 2: folded.
    // Allocated: one entry per family, for the fold and what it found.
    let mut state = vec![0u8; families.len()];
    let mut keep: Vec<bool> = families.iter().map(|f| f.keep).collect();
    let mut last: Vec<i64> = families.iter().map(|f| f.last).collect();
    // Reused for every walk: the path down, each family with its next child to look at.
    let mut path: Vec<(usize, usize)> = Vec::new();
    for start in 0..families.len() {
        if state[start] != 0 {
            continue;
        }
        state[start] = 1;
        path.push((start, 0));
        while let Some(top) = path.last_mut() {
            let (f, next) = *top;
            if let Some(&c) = families[f].kids.get(next) {
                top.1 += 1;
                match state[c] {
                    0 => {
                        state[c] = 1;
                        path.push((c, 0));
                    }
                    2 => {
                        keep[f] |= keep[c];
                        last[f] = last[f].max(last[c]);
                    }
                    // Launches that loop (damaged): what is in the loop stays.
                    _ => keep[f] = true,
                }
            } else {
                state[f] = 2;
                path.pop();
                if let Some(&(up, _)) = path.last() {
                    keep[up] |= keep[f];
                    last[up] = last[up].max(last[f]);
                }
            }
        }
    }
    // Allocated: one entry per family, read for each member below.
    let going: Vec<bool> = families
        .iter()
        .enumerate()
        .map(|(f, fam)| {
            if keep[f] {
                return false;
            }
            // Since when it is settled: its last activity, or past the list's delay.
            let since = if metas[fam.latest].settled {
                last[f]
            } else if put_away > 0 {
                last[f] + i64::from(put_away) * DAY_MS
            } else {
                return false;
            };
            match when {
                When::Now => since <= now,
                When::After(days) => since + i64::from(days) * DAY_MS <= now,
            }
        })
        .collect();
    let mut out: Vec<String> = family
        .iter()
        .enumerate()
        .filter(|&(_, &f)| f != NONE && going[f])
        // Owned: the ids outlive the list's lock.
        .map(|(k, _)| metas[k].id.clone())
        .collect();
    // Sorted: a list's order never hangs on a hash table's.
    out.sort_unstable();
    out
}
