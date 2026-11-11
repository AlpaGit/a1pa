use super::*;

const NOW: i64 = 10_000_000_000;
const MIN: i64 = 60_000;

fn read(ago: i64) -> Account {
    Account {
        kept: Kept {
            tried: Some(NOW - ago),
            ok: Some(NOW - ago),
            ..Kept::default()
        },
        ..Account::default()
    }
}

fn seen(active: bool, before: f32, after: f32) -> Seen {
    Seen {
        active,
        before: Some(before),
        after: Some(after),
        ..Seen::default()
    }
}

/// Never read: now. The account at work every three minutes by default, another every five;
/// planned reads set the next one; on battery, five and fifteen.
#[test]
fn an_account_is_read_as_often_as_it_matters() {
    assert_eq!(due(&Account::default(), NOW, false), NOW, "never read: now");
    let mut at_work = read(0);
    at_work.kept.called = Some(NOW - 10 * MIN);
    assert_eq!(due(&at_work, NOW, false), NOW + 3 * MIN);
    assert_eq!(due(&at_work, NOW, true), NOW + 5 * MIN);
    assert_eq!(due(&read(0), NOW, false), NOW + 5 * MIN);
    assert_eq!(due(&read(0), NOW, true), NOW + 15 * MIN);
    let mut planned = read(0);
    planned.kept.next = Some(NOW + 7 * MIN);
    assert_eq!(due(&planned, NOW, false), NOW + 7 * MIN);
    // A call that told its windows since: counted from there.
    planned.told = Some(NOW + MIN);
    planned.kept.interval = Some(4 * MIN);
    assert_eq!(due(&planned, NOW, false), NOW + 5 * MIN);
}

/// What moved halves the interval, down to three minutes; what did not makes it half again as
/// long, up to five minutes at work and ten otherwise; a climb near the line at work is read
/// every minute; an account used up every ten, and never later than a reset plus a minute.
#[test]
fn each_read_plans_the_next_from_what_moved() {
    let (_, i) = plan(Some(6 * MIN), &seen(false, 0.30, 0.32), NOW, 0.0);
    assert_eq!(i, 3 * MIN);
    let (_, i) = plan(Some(3 * MIN), &seen(false, 0.30, 0.302), NOW, 0.0);
    assert_eq!(i, 4 * MIN + 30_000);
    let (_, i) = plan(Some(9 * MIN), &seen(false, 0.30, 0.30), NOW, 0.0);
    assert_eq!(i, 10 * MIN, "ten at most");
    let (_, i) = plan(Some(4 * MIN), &seen(true, 0.30, 0.30), NOW, 0.0);
    assert_eq!(i, 5 * MIN, "five at most at work");
    let climbing = Seen {
        climbing: true,
        ..seen(true, 0.78, 0.80)
    };
    let (next, i) = plan(Some(3 * MIN), &climbing, NOW, 0.0);
    assert_eq!((next, i), (NOW + MIN, MIN));
    let spent = Seen {
        spent: true,
        spent_reset: Some(NOW + 4 * MIN),
        ..seen(false, 0.9, 1.0)
    };
    let (next, i) = plan(None, &spent, NOW, 0.0);
    assert_eq!((next, i), (NOW + 5 * MIN, 10 * MIN));
    let soon = Seen {
        next_reset: Some(NOW + MIN),
        ..seen(false, 0.3, 0.3)
    };
    assert_eq!(plan(None, &soon, NOW, 0.0).0, NOW + 2 * MIN);
    // A tenth either way.
    let (next, _) = plan(Some(6 * MIN), &seen(false, 0.3, 0.3), NOW, 1.0);
    assert_eq!(next, NOW + 594_000);
}

/// An account at work near a line: the switch's other accounts are read at the floor; the
/// account at work, while it climbs, every minute.
#[test]
fn near_a_line_the_switch_reads_its_accounts_at_the_floor() {
    let mut other = read(4 * MIN);
    other.rotation = true;
    other.kept.next = Some(NOW + 6 * MIN);
    assert_eq!(due(&other, NOW, true), NOW + 11 * MIN, "on battery, far");
    other.near = true;
    assert_eq!(due(&other, NOW, true), NOW - MIN, "due now");
    let mut climbing = read(MIN);
    climbing.kept.called = Some(NOW);
    climbing.kept.interval = Some(MIN);
    climbing.kept.next = Some(NOW);
    assert_eq!(due(&climbing, NOW, false), NOW);
}

/// Failed reads wait 30 seconds, then twice as long each time, ten minutes at most, whoever
/// asks; one that works puts the pace back, and its floor holds for every reader.
#[test]
fn failed_reads_space_out() {
    let failed = |n: u32| Account {
        kept: Kept {
            tried: Some(NOW),
            failures: n,
            called: Some(NOW),
            ..Kept::default()
        },
        ..Account::default()
    };
    let waits: Vec<i64> = (1..=7)
        .map(|n| (due(&failed(n), NOW, false) - NOW) / 1000)
        .collect();
    assert_eq!(waits, [30, 60, 120, 240, 480, 600, 600]);
    let c = Cadence::default();
    c.tried("a", NOW, None);
    c.tried("a", NOW, None);
    assert_eq!(c.kept("a").failures, 2);
    assert!(!c.may_read("a", NOW + 30_000, FLOOR_MS));
    assert!(c.may_read("a", NOW + 60_000, FLOOR_MS));
    c.tried("a", NOW, Some((NOW + MIN, MIN)));
    assert_eq!(c.kept("a").failures, 0);
    assert!(!c.may_read("a", NOW + 100_000, FLOOR_MS));
    assert!(c.may_read("a", NOW + FLOOR_MS, FLOOR_MS));
}

/// Reads the provider refused (a key without the right to list its models) wait ten minutes,
/// then twice as long each time, a day at most, never every ten minutes for good; a read that
/// fails otherwise goes back to the short waits, and one that works to the pace.
#[test]
fn refused_reads_space_out_to_a_day() {
    let c = Cadence::default();
    let mut waits = Vec::new();
    for _ in 0..10 {
        c.refused("k", NOW);
        let wait = (1..=24 * 60)
            .map(|m| m * MIN)
            .find(|w| c.may_read("k", NOW + w, 600_000))
            .unwrap_or(i64::MAX);
        waits.push(wait / MIN);
    }
    assert_eq!(waits, [10, 20, 40, 80, 160, 320, 640, 1_280, 1_440, 1_440]);
    c.tried("k", NOW, None);
    assert!(
        c.may_read("k", NOW + MIN, 600_000),
        "an outage after refusals waits as a first failed read"
    );
    c.refused("k", NOW);
    assert_eq!(
        c.kept("k").failures,
        1,
        "and a refusal after it, as a first refusal"
    );
    assert!(c.may_read("k", NOW + 10 * MIN, 600_000));
    c.tried("k", NOW, Some((NOW + MIN, MIN)));
    assert!(c.may_read("k", NOW + 10 * MIN, 600_000) && !c.kept("k").refused);
}

/// A gesture that touches a refused key reads it at once, during its wait, once a minute at most
/// that way, and leaves its wait as it was. A key whose reads were not refused keeps its pace.
#[test]
fn a_gesture_reads_a_refused_key_at_once_once_a_minute() {
    let c = Cadence::default();
    assert!(!c.touch("k", NOW), "never read: its first pass reads it");
    c.tried("k", NOW, None);
    assert!(!c.touch("k", NOW + 1_000), "an outage waits 30 s at most");
    for _ in 0..3 {
        c.refused("k", NOW);
    }
    let waiting = c.kept("k");
    assert!(!c.may_read("k", NOW + 30 * MIN, 600_000), "40 min to wait");
    assert!(c.touch("k", NOW + MIN));
    assert!(!c.touch("k", NOW + MIN + 59_000), "within the minute");
    assert!(c.touch("k", NOW + 2 * MIN), "a minute after the last");
    let now = Kept {
        touched: None,
        ..c.kept("k")
    };
    assert_eq!(now, waiting, "its wait as it was");
    assert!(c.may_read("k", NOW + 40 * MIN, 600_000));
    c.tried("k", NOW + 3 * MIN, Some((NOW + 13 * MIN, 10 * MIN)));
    assert!(!c.touch("k", NOW + 5 * MIN), "listed again: its pace");
}

/// A used-up account is read just after its reset, yet never twice within three minutes.
#[test]
fn a_reset_brings_the_read_forward() {
    let mut spent = read(5 * MIN);
    spent.kept.next = Some(NOW + 10 * MIN);
    spent.spent_until = Some(NOW + 2 * MIN);
    assert_eq!(due(&spent, NOW, false), NOW + 3 * MIN);
    spent.kept.ok = Some(NOW);
    assert_eq!(due(&spent, NOW, false), NOW + 3 * MIN, "the floor holds");
}

/// A pass reads two accounts at most, the most overdue first, and none that is not due.
#[test]
fn a_pass_reads_a_few_accounts_the_most_overdue_first() {
    let accounts = [
        ("fresh", read(MIN)),
        ("late", read(40 * MIN)),
        ("later", read(60 * MIN)),
        ("due", read(11 * MIN)),
    ];
    let got = pass(accounts.iter().map(|(k, a)| (*k, a)), NOW, false);
    assert_eq!(got, ["later", "late"]);
}
