//! The switch's ranking (`super::choose`): the accounts the turn may land on, the bar on undoing
//! the last move, and the user's order; and the account a conversation started by another one
//! begins on (`start`), by the week that ends first or by that same order (`First`).

use super::*;

/// Accounts the switch weighs against the conversation's: in rotation, signed in, not a key.
fn census<'a>(a: &'a Ask<'a>) -> impl Iterator<Item = usize> + 'a {
    (0..a.order.len()).filter(move |&k| {
        let c = &a.order[k];
        k != a.current && c.reachable && c.in_rotation && !c.paid
    })
}

/// A key the user let in, in the order: the last resort when the turn must leave.
pub(super) fn last_resort(a: &Ask) -> Option<usize> {
    (0..a.order.len()).find(|&k| {
        let c = &a.order[k];
        k != a.current && c.paid && c.let_in && c.ready(a.lines)
    })
}

/// With every account over its lines: a move only toward twice the room left, or `SPENT` more,
/// the smaller of the two.
fn clearly_more(theirs: f32, ours: f32) -> bool {
    theirs + EPS >= (ours * 2.0).min(ours + SPENT)
}

/// The ranking, with the bar on undoing the last move; without it when it leaves nothing and
/// the account left recovered.
pub(super) fn ranked(a: &Ask, trigger: Trigger) -> Vec<usize> {
    let bar = a
        .bar
        .filter(|_| matches!(trigger, Trigger::Over | Trigger::Below));
    let Some(bar) = bar else {
        return rank(a, trigger, None);
    };
    let recovered = recovered(a, &bar);
    let barred = no_return(a, &bar, recovered);
    let ranked = rank(a, trigger, barred);
    if barred.is_some() && ranked.is_empty() && recovered {
        let free = rank(a, trigger, None);
        if !free.is_empty() {
            return free;
        }
    }
    ranked
}

/// The account the last move left, while it is barred: until it recovered and now beats the
/// conversation's by the margin of the all-over case.
fn no_return(a: &Ask, bar: &Bar, recovered: bool) -> Option<usize> {
    if !recovered {
        return Some(bar.from);
    }
    let peer = &a.order[bar.from];
    if let Some(h) = peer.raw() {
        let beats = match a.order[a.current].raw() {
            Some(ours) => clearly_more(h, ours),
            None => peer.binding(a.lines).is_some_and(|b| !b.over()),
        };
        if beats {
            return None;
        }
    }
    Some(bar.from)
}

/// Whether the account the last move left is better than it was then: burn on the account the
/// conversation is on never counts.
fn recovered(a: &Ask, bar: &Bar) -> bool {
    let Some(left) = bar.left else {
        return true;
    };
    let lines = a.lines;
    let (peer, cur) = (&a.order[bar.from], &a.order[a.current]);
    let Some(left_raw) = left.raw else {
        // It could not answer then: nothing measured to compare with. Under its lines now, or
        // back clearly sooner than the conversation's account.
        if peer.binding(lines).is_some_and(|b| !b.over()) {
            return true;
        }
        return match (
            peer.recovers_at(Some(lines), a.now),
            cur.recovers_at(Some(lines), a.now),
        ) {
            (Some(p), Some(c)) => p < c - RECOVERY_MS,
            (Some(p), None) => p - a.now <= HORIZON_MS,
            (None, _) => false,
        };
    };
    if let Some(h) = peer.raw() {
        let dominates = match cur.raw() {
            Some(ours) => h > ours * 2.0 + SPENT,
            None => peer.binding(lines).is_some_and(|b| !b.over()),
        };
        if dominates || h + EPS >= (left_raw + SPENT).min(1.0) {
            return true;
        }
    }
    let was = left.recovers_at.unwrap_or(i64::MAX);
    peer.recovers_at(Some(lines), a.now)
        .is_some_and(|p| p < was.saturating_sub(RECOVERY_MS))
}

/// The accounts the turn may land on, the strategy's best first (the order breaks ties).
fn rank(a: &Ask, trigger: Trigger, barred: Option<usize>) -> Vec<usize> {
    let lines = a.lines;
    let cur = &a.order[a.current];
    let expires = a.strategy == Strategy::ExpiresFirst;
    let week_first = a.strategy == Strategy::WeekFirst;
    // Every account over its lines (those whose windows say nothing aside): landing under them
    // has no answer, and the most room left before a limit decides. An escape asks it of the
    // others alone. One that can't take the turn's model (at its limit, its words alone saying
    // so) counts as over.
    let (mut seen, mut over) = (0usize, 0usize);
    for k in census(a) {
        let c = &a.order[k];
        if let Some(b) = c.binding(lines) {
            seen += 1;
            over += usize::from(b.over() || !c.usable);
        }
    }
    let others_over = seen > 0 && over == seen;
    let all_over = match trigger {
        Trigger::Escape | Trigger::AtLimit => others_over,
        _ => (binding_over(cur, lines) || (cur.paid && cur.over_spend)) && others_over,
    };
    let ours_raw = cur.raw();
    let ours_room = cur.binding(lines).map(|b| b.room).or(ours_raw);
    let ours_week = cur.week_resets(a.now);
    let landing = matches!(trigger, Trigger::Over | Trigger::Below | Trigger::Key);
    // Allocated: the accounts that qualify with their keys, a few, once per turn weighed.
    let mut out: Vec<((f64, f64), usize)> = Vec::new();
    for k in census(a) {
        let c = &a.order[k];
        let Some(h) = c.raw() else {
            continue;
        };
        if h <= 0.0 || !c.usable || Some(k) == barred {
            continue;
        }
        let Some(b) = c.binding(lines) else {
            continue;
        };
        let week = c.week_resets(a.now);
        if landing {
            if b.over() && !all_over {
                continue;
            }
            if all_over {
                if !clearly_more(h, ours_raw.unwrap_or(0.0)) {
                    continue;
                }
            } else if expires {
                let sooner = matches!((week, ours_week), (Some(w), Some(o)) if w < o);
                if trigger == Trigger::Below && !sooner {
                    continue;
                }
            } else if let Some(ours) = ours_room
                && b.room - ours + EPS < HYSTERESIS
            {
                continue;
            }
        }
        let never = f64::INFINITY;
        let at = |t: Option<i64>| t.map_or(never, |t| t as f64);
        let key = if all_over {
            (-f64::from(h), at(c.recovers_at(None, a.now)))
        } else if expires || (week_first && trigger == Trigger::Over) {
            (at(week), -f64::from(b.room))
        } else {
            (-f64::from(b.room), 0.0)
        };
        out.push((key, k));
    }
    out.sort_by(|x, y| x.0.0.total_cmp(&y.0.0).then(x.0.1.total_cmp(&y.0.1)));
    out.into_iter().map(|(_, k)| k).collect()
}

fn binding_over(c: &Candidate, lines: Lines) -> bool {
    c.binding(lines).is_some_and(|b| b.over())
}

/// Which of the accounts ready to take a conversation another one starts comes first (`start`).
/// Copied: a tag.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum First {
    /// The one whose week resets first, so a week about to end is spent before it is lost; the
    /// most room breaks a tie.
    WeekEnds,
    /// The first as they are listed: the user's own order.
    Listed,
}

/// Where a conversation another one starts begins, among `accounts`: one provider's, each
/// weighed for the model asked, `named` the one it was asked on. The account ready to take it
/// (under all its lines) that `first` says; the project's account `home` before any when it is
/// ready. With none ready: the one with the most left before a limit; then one whose windows say
/// nothing; then, all at their limit, the one back first. `named` keeps a tie and is the last
/// resort (signed out, it is taken only when nothing else is); another account is taken only
/// signed in and in rotation.
pub fn start(
    accounts: &[Candidate],
    named: usize,
    home: Option<usize>,
    first: First,
    lines: Lines,
    now: i64,
) -> usize {
    let open = |k: usize| k == named || (accounts[k].reachable && accounts[k].in_rotation);
    if let Some(h) = home.filter(|&h| open(h) && accounts[h].ready(lines)) {
        return h;
    }
    // The user's order asks nothing of the weeks: its first ready account. With none ready, the
    // classes below order what is left, as they do without an order.
    if first == First::Listed
        && let Some(k) = (0..accounts.len()).find(|&k| open(k) && accounts[k].ready(lines))
    {
        return k;
    }
    // Milliseconds since the epoch stay far under 2^53: exact as a float, as `rank` reads them.
    let at = |t: Option<i64>| t.map_or(f64::INFINITY, |t| t as f64);
    // Its class first (ready, room left over a line, nothing told, at its limit, signed out),
    // then what orders it among its class.
    let key = |k: usize| -> (u8, f64, f64) {
        let c = &accounts[k];
        if !c.reachable {
            return (4, 0.0, 0.0);
        }
        let back = || at(c.recovers_at(None, now));
        match c.raw() {
            _ if !c.usable => (3, back(), 0.0),
            Some(left) if left <= 0.0 => (3, back(), 0.0),
            None => (2, 0.0, 0.0),
            Some(left) => match c.binding(lines) {
                Some(b) if !b.over() => (0, at(c.week_resets(now)), -f64::from(b.room)),
                _ => (1, -f64::from(left), back()),
            },
        }
    };
    (0..accounts.len())
        .filter(|&k| open(k))
        .min_by(|&x, &y| {
            let (a, b) = (key(x), key(y));
            a.0.cmp(&b.0)
                .then(a.1.total_cmp(&b.1))
                .then(a.2.total_cmp(&b.2))
                // A tie keeps the one named, then the first of the list.
                .then((x != named).cmp(&(y != named)))
        })
        .unwrap_or(named)
}

/// The user's order: the first account of the list ready to land on (under all its lines),
/// with no margin; back to an earlier one once it is ready; never onto one over a line. With
/// nothing ready, the turn stays, a key the user let in being the last resort; but a turn that
/// can't run where it is goes where there is the most room left (an account first, a key let in
/// after), and to a ready account whose windows were not told just now, rather than wait
/// (AGENTS.md §3, principle zero).
pub(super) fn my_order(a: &Ask, trigger: Trigger, why: Why) -> Choice {
    let lines = a.lines;
    let cur = &a.order[a.current];
    let escape = matches!(trigger, Trigger::Escape | Trigger::AtLimit);
    let ours_ready = !escape && cur.in_rotation && !cur.paid && cur.ready(lines);
    let mut ready = census(a)
        .filter(|&k| a.order[k].ready(lines))
        .filter(|&k| !ours_ready || (a.return_to_preferred && k < a.current));
    // A move goes by windows told within `FRESH_MS`: back to an earlier account waits on a read
    // of it; leaving, the first fresh one is taken, a stale one only when the turn can't run
    // where it is.
    // Back up the order, or off an account that is not in it (out of rotation) while under its
    // lines: the first of the order.
    let why = match trigger {
        Trigger::Below => Why::Preferred,
        _ => why,
    };
    if ours_ready {
        if let Some(k) = ready.next() {
            return match a.order[k].fresh {
                true => Choice::Move(k, Why::Preferred),
                false => Choice::Read([a.current, k]),
            };
        }
    } else {
        let (mut first, mut fresh) = (None, None);
        for k in ready {
            first = first.or(Some(k));
            if a.order[k].fresh {
                fresh = Some(k);
                break;
            }
        }
        match (fresh, first) {
            (Some(k), _) => return Choice::Move(k, why),
            (None, Some(k)) if escape => return Choice::Move(k, why),
            (None, Some(k)) => return Choice::Read([a.current, k]),
            (None, None) => {}
        }
    }
    if ours_ready || matches!(trigger, Trigger::Below | Trigger::Key) {
        return Choice::Stay;
    }
    if escape {
        let roomiest = census(a)
            .filter(|&k| a.order[k].usable)
            .filter_map(|k| a.order[k].raw().filter(|r| *r > 0.0).map(|r| (k, r)))
            .fold(None::<(usize, f32)>, |best, (k, r)| match best {
                Some((_, b)) if b >= r => best,
                _ => Some((k, r)),
            });
        if let Some((k, _)) = roomiest {
            return Choice::Move(k, why);
        }
    }
    last_resort(a).map_or(Choice::Stay, |k| Choice::Move(k, why))
}
