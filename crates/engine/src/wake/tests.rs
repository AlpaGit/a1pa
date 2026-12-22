use std::sync::Arc;

use chrono::{NaiveDate, NaiveDateTime};

use super::cadence::{Every, Zone, next, parse};
use super::*;

/// A zone of one hour ahead in winter, two in summer: local time skips 02:00 to 03:00 on
/// 2026-03-29 and lives 02:00 to 03:00 twice on 2026-10-25.
struct Paris;

fn utc(y: i32, mo: u32, d: u32, h: u32, mi: u32) -> i64 {
    NaiveDate::from_ymd_opt(y, mo, d)
        .unwrap()
        .and_hms_opt(h, mi, 0)
        .unwrap()
        .and_utc()
        .timestamp_millis()
}

fn local(y: i32, mo: u32, d: u32, h: u32, mi: u32) -> NaiveDateTime {
    NaiveDate::from_ymd_opt(y, mo, d)
        .unwrap()
        .and_hms_opt(h, mi, 0)
        .unwrap()
}

fn offset(at: i64) -> i64 {
    let summer = utc(2026, 3, 29, 1, 0) <= at && at < utc(2026, 10, 25, 1, 0);
    if summer { 2 * 3_600_000 } else { 3_600_000 }
}

impl Zone for Paris {
    fn local(&self, at: i64) -> NaiveDateTime {
        chrono::DateTime::from_timestamp_millis(at + offset(at))
            .unwrap()
            .naive_utc()
    }

    fn utc(&self, t: NaiveDateTime) -> Option<i64> {
        let wall = t.and_utc().timestamp_millis();
        [2 * 3_600_000, 3_600_000]
            .into_iter()
            .map(|off| wall - off)
            .filter(|at| wall - offset(*at) == *at)
            .min()
    }
}

#[test]
fn a_cadence_reads_as_written() {
    assert_eq!(parse("10m"), Some(Every::Minutes(10)));
    assert_eq!(parse("every 2 hours"), Some(Every::Minutes(120)));
    assert_eq!(parse("1d"), Some(Every::Minutes(1440)));
    assert_eq!(parse("90s"), Some(Every::Minutes(2)));
    assert_eq!(
        parse("*/15  9-18 * * 1-5"),
        Some(Every::Cron("*/15 9-18 * * 1-5".into()))
    );
    for bad in ["", "soon", "0m", "10 parsecs", "61 * * * *", "* * * *"] {
        assert_eq!(parse(bad), None, "{bad}");
    }
}

/// A cron line comes back at the next local minute it names; on weekdays only when it says so;
/// never in the hour skipped in spring, once in the hour lived twice in autumn.
#[test]
fn a_cron_line_follows_local_time() {
    let every = parse("*/15 9-18 * * 1-5").unwrap();
    // Friday 2026-11-13, 18:50 local (17:50 UTC): Monday 9:00 local.
    let at = next(&every, utc(2026, 11, 13, 17, 50), &Paris).unwrap();
    assert_eq!(at, Paris.utc(local(2026, 11, 16, 9, 0)).unwrap());
    // 2:30 each day: the day local time skips it, the next day's.
    let half = parse("30 2 * * *").unwrap();
    let at = next(&half, utc(2026, 3, 28, 23, 0), &Paris).unwrap();
    assert_eq!(Paris.local(at), local(2026, 3, 30, 2, 30));
    // The day it is lived twice: once, the first time.
    let first = next(&half, utc(2026, 10, 24, 23, 0), &Paris).unwrap();
    assert_eq!(first, utc(2026, 10, 25, 0, 30));
    let after = next(&half, first, &Paris).unwrap();
    assert_eq!(Paris.local(after), local(2026, 10, 26, 2, 30));
    // Never: the 31st of February.
    assert_eq!(
        next(&parse("0 0 31 2 *").unwrap(), utc(2026, 1, 1, 0, 0), &Paris),
        None
    );
}

fn wake(every: &str, left: Option<u32>, until: Option<i64>, now: i64) -> Wake {
    let asked = Asked {
        name: "ci",
        every,
        text: "Look at the build.",
        runs: left,
        until,
    };
    make(&asked, now, &Paris).unwrap()
}

/// Each run brings its message back and comes again at its cadence from then; its count spent
/// or its end passed, it ends; one due before this engine began came late; one caught up after
/// its end brings nothing.
#[test]
fn a_wake_up_runs_counts_and_ends() {
    let now = utc(2026, 11, 13, 9, 0);
    let w = wake("10m", Some(2), None, now);
    assert_eq!(w.next, now + 600_000);
    let since = now;
    let (said, after) = run(&w, w.next, since, &Paris);
    let said = said.unwrap();
    assert!(
        said.starts_with("[Wake ci] This chat's wake-up is due (every 10 minutes, 1 more after"),
        "{said}"
    );
    assert!(said.ends_with("\n\nLook at the build."), "{said}");
    let after = after.unwrap();
    assert_eq!(
        (after.left, after.next, after.late),
        (Some(1), w.next + 600_000, false)
    );
    let (_, done) = run(&after, after.next, since, &Paris);
    assert!(done.is_none(), "its count spent");
    // Missed for an hour (a1pa closed): one run, late, then on from now.
    let until = now + 2 * 3_600_000;
    let w = wake("10m", None, Some(until), now);
    let (_, waited) = run(&w, w.next + 3_600_000, since, &Paris);
    assert!(
        !waited.unwrap().late,
        "due in this engine: it waited, it was not missed"
    );
    let (_, after) = run(&w, w.next + 3_600_000, w.next + 1, &Paris);
    let after = after.unwrap();
    assert!(after.late);
    assert_eq!(after.next, w.next + 3_600_000 + 600_000);
    // Whole periods on: one more at its end itself, then none.
    let (_, last) = run(&after, until - 60_000, since, &Paris);
    let last = last.unwrap();
    assert_eq!(last.next, until);
    let (_, done) = run(&last, until, since, &Paris);
    assert!(done.is_none(), "its end passed");
    let (said, done) = run(&after, until + 60_000, since, &Paris);
    assert!(said.is_none() && done.is_none(), "caught up past its end");
    assert_eq!(
        make(
            &Asked {
                runs: Some(0),
                ..asked_ci()
            },
            now,
            &Paris
        ),
        Err(Refused::Never)
    );
    assert_eq!(
        make(
            &Asked {
                every: "never",
                ..asked_ci()
            },
            now,
            &Paris
        ),
        Err(Refused::Cadence)
    );
}

/// A run that came late never shifts the ones after it; whole days keep their local time across a
/// change of hour.
#[test]
fn a_late_run_never_shifts_the_ones_after() {
    let due = utc(2026, 11, 13, 9, 0);
    let ten = Every::Minutes(10);
    assert_eq!(
        cadence::after(&ten, due, due + 3 * 60_000, &Paris),
        Some(due + 600_000)
    );
    assert_eq!(
        cadence::after(&ten, due, due + 600_000, &Paris),
        Some(due + 1_200_000)
    );
    // 09:00 local on the 28th of March (one hour ahead), then the 29th (two hours ahead).
    let day = Every::Minutes(24 * 60);
    let before = utc(2026, 3, 28, 8, 0);
    assert_eq!(
        cadence::after(&day, before, before + 60_000, &Paris),
        Some(utc(2026, 3, 29, 7, 0))
    );
    // Missed for a year: the next 09:00 after now, at once.
    let late = before + 365 * 86_400_000;
    let next = cadence::after(&day, before, late, &Paris).unwrap();
    assert!(next > late && next - late <= 86_400_000);
    assert_eq!(Paris.local(next).time(), local(2026, 1, 1, 9, 0).time());
}

fn asked_ci() -> Asked<'static> {
    Asked {
        name: "ci",
        every: "10m",
        text: "Look at the build.",
        runs: None,
        until: None,
    }
}

/// The soonest wake-up of a list leaves out those waiting for a turn and those in the trash.
#[test]
fn the_soonest_leaves_out_those_waiting() {
    let now = utc(2026, 11, 13, 9, 0);
    let mut a = crate::conversations::fresh("a".into(), None, None, String::new(), Vec::new());
    let mut b = crate::conversations::fresh("b".into(), None, None, String::new(), Vec::new());
    a.wakes.push(Wake {
        waiting: true,
        ..wake("1m", None, None, now)
    });
    b.wakes.push(wake("1h", None, None, now));
    assert_eq!(
        soonest(&[a.clone(), b.clone()], |_| true),
        Some(now + 3_600_000)
    );
    assert_eq!(
        soonest(&[a.clone(), b.clone()], |id| id != "b"),
        None,
        "b held elsewhere"
    );
    b.trashed = Some(now);
    assert_eq!(soonest(&[a, b], |_| true), None);
}

#[test]
fn both_languages_say_every_text() {
    for (name, fr, en) in said::WORDS {
        assert!(!fr.trim().is_empty() && !en.trim().is_empty(), "{name}");
        let holes = |s: &'static str| -> Vec<&'static str> {
            s.split('{')
                .skip(1)
                .filter_map(|r| r.split('}').next())
                .collect()
        };
        assert_eq!(holes(fr), holes(en), "{name}");
    }
}

/// Set by its agent's tool, a wake-up due at rest posts its message for the conversation's
/// journal and comes again from now, said late after a long miss; removed by name, it is gone.
#[test]
fn the_tools_set_run_and_remove_a_wake_up() {
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .enable_all()
        .build()
        .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let (e, _rx) = crate::Engine::start_on(
        rt.handle().clone(),
        crate::Options {
            paths: crate::config::Paths::in_dir(dir.path()),
            factory: Arc::new(|_, _| None),
            pricer: Arc::new(|_, _| 0),
        },
    );
    e.add_connector(crate::demo::connector());
    let id = e.create().id;
    let inner = &e.inner;
    let set = serde_json::json!({ "name": "ci", "every": "10m", "instruction": "Look." });
    let said = inner.wake_tool(&id, prompt::SET, &set);
    assert!(
        said.starts_with("Wake-up \"ci\" set, every 10 minutes"),
        "{said}"
    );
    let bad = serde_json::json!({ "name": "x", "every": "soon", "instruction": "Look." });
    assert!(
        inner
            .wake_tool(&id, prompt::SET, &bad)
            .starts_with("every takes")
    );
    // Arguments of another shape answer how to call it, never a made-up value.
    let ask = |extra: serde_json::Value| {
        let mut v = serde_json::json!({ "name": "y", "every": "1h", "instruction": "Look." });
        v.as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        inner.wake_tool(&id, prompt::SET, &v)
    };
    assert!(ask(serde_json::json!({ "runs": -1 })).starts_with("runs takes"));
    assert!(ask(serde_json::json!({ "until": 5 })).starts_with("until takes"));
    assert!(ask(serde_json::json!({ "runs": "2" })).starts_with("Wake-up \"y\" set"));
    let y = inner.convs.lock().get(&id).unwrap().wakes[1].left;
    assert_eq!(y, Some(2));
    inner.remove_wake(&id, "y");
    assert_eq!(
        inner.wake_tool(&id, prompt::REMOVE, &serde_json::json!({})),
        "remove_wake takes a name: this chat has ci."
    );
    inner.convs.lock().update(&id, |m| m.wakes[0].next = 1);
    inner.wakes_due();
    let m = inner.convs.lock().get(&id).cloned().unwrap();
    assert!(
        m.mail.iter().any(|x| x.text.starts_with("[Wake ci] ")),
        "{:?}",
        m.mail
    );
    assert!(m.wakes[0].late && m.wakes[0].next > now_ms());
    assert_eq!(
        inner.wake_tool(&id, prompt::REMOVE, &serde_json::json!({ "name": "ci" })),
        "Removed."
    );
    assert!(inner.convs.lock().get(&id).unwrap().wakes.is_empty());
}

#[test]
fn wake_words_read_a_cadence_then_the_instruction() {
    // 2026-06-01 10:00 local (summer, two hours ahead).
    let now = utc(2026, 6, 1, 8, 0);
    let read = |w: &str| words::read(w, now, &Paris);
    let w = read("10m Look at the CI").unwrap();
    assert_eq!(
        (
            w.name.as_str(),
            w.every.as_str(),
            w.text.as_str(),
            w.runs,
            w.until
        ),
        ("Look at the CI", "10m", "Look at the CI", None, None)
    );
    let w = read("*/5 9-18 * * 1-5 Check").unwrap();
    assert_eq!(
        (w.every.as_str(), w.text.as_str()),
        ("*/5 9-18 * * 1-5", "Check")
    );
    // In French, a phrase of several words, a count and an end in either order.
    let w = read("toutes les 2 heures 3 fois jusqu'à 18h Relance le build").unwrap();
    assert_eq!(parse(&w.every), Some(Every::Minutes(120)));
    assert_eq!(
        (w.runs, w.until, w.text.as_str()),
        (Some(3), Some(utc(2026, 6, 1, 16, 0)), "Relance le build")
    );
    let w = read("10 min until 9:30 3x Check").unwrap();
    assert_eq!((w.every.as_str(), w.runs), ("10 min", Some(3)));
    // An hour already past today is tomorrow's.
    assert_eq!(w.until, Some(utc(2026, 6, 2, 7, 30)));
    assert_eq!(
        parse(&read("chaque jour Fais le point").unwrap().every),
        Some(Every::Minutes(24 * 60))
    );
    assert_eq!(
        parse(&read("1j Fais le point").unwrap().every),
        Some(Every::Minutes(24 * 60))
    );
    assert_eq!(
        read("jusqu'à 18 h 30 Point").map(|w| w.until),
        None,
        "no cadence first"
    );
    assert_eq!(
        read("1h jusqu'à 18 h 30 Point").unwrap().until,
        Some(utc(2026, 6, 1, 16, 30))
    );
    // Words that are neither a count nor an end start the instruction.
    let w = read("1h until the build passes, check it").unwrap();
    assert_eq!(
        (w.until, w.text.as_str()),
        (None, "until the build passes, check it")
    );
    assert_eq!(read("soon Check"), None);
    // No instruction: refused for it, not for a name `/wake` cannot give.
    let w = read("10m").unwrap();
    assert_eq!(make(&w.asked(), now, &Paris), Err(Refused::NoText));
}

/// One due while its conversation has mail on its way waits, and never piles up; the meta still
/// reads with wake-ups of another shape; `/wake` words without an instruction say so.
#[test]
fn a_wake_up_waits_and_never_piles_up() {
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .enable_all()
        .build()
        .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let (e, _rx) = crate::Engine::start_on(
        rt.handle().clone(),
        crate::Options {
            paths: crate::config::Paths::in_dir(dir.path()),
            factory: Arc::new(|_, _| None),
            pricer: Arc::new(|_, _| 0),
        },
    );
    e.add_connector(crate::demo::connector());
    let id = e.create().id;
    let inner = &e.inner;
    let set = serde_json::json!({ "name": "ci", "every": "1m", "instruction": "Look." });
    inner.wake_tool(&id, prompt::SET, &set);
    for _ in 0..3 {
        inner.convs.lock().update(&id, |m| m.wakes[0].next = 1);
        inner.wakes_due();
    }
    let m = inner.convs.lock().get(&id).cloned().unwrap();
    let posted = m
        .mail
        .iter()
        .filter(|x| x.text.starts_with("[Wake ci]"))
        .count();
    assert_eq!(posted, 1, "{:?}", m.mail);
    assert!(m.wakes[0].waiting);

    let meta: crate::conversations::Meta = serde_json::from_value(serde_json::json!({
        "id": "c", "title": "t", "created": 1, "updated": 2, "wakes": { "newer": true },
    }))
    .unwrap();
    assert!(meta.wakes.is_empty());
    assert_eq!(refusal("10m"), Some(said::wake_no_text()));
    assert_eq!(refusal("10m Look."), None);
}

/// A branch the user goes on in (an edit) takes the wake-ups of the conversation it forks, which
/// wakes no more; another model's answer leaves them where the message was sent.
#[test]
fn a_branch_takes_over_the_wake_ups() {
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .enable_all()
        .build()
        .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let (e, _rx) = crate::Engine::start_on(
        rt.handle().clone(),
        crate::Options {
            paths: crate::config::Paths::in_dir(dir.path()),
            factory: Arc::new(|_, _| None),
            pricer: Arc::new(|_, _| 0),
        },
    );
    e.add_connector(crate::demo::connector());
    let id = e.create().id;
    let inner = &e.inner;
    let set = serde_json::json!({ "name": "ci", "every": "10m", "instruction": "Look." });
    inner.wake_tool(&id, prompt::SET, &set);
    let pick = inner.pick_of(&id).unwrap();
    let other = inner.branch_on(None, &id, 0, None, Some(pick)).unwrap();
    let wakes = |c: &str| inner.convs.lock().get(c).unwrap().wakes.len();
    assert_eq!((wakes(&id), wakes(&other.id)), (1, 0));
    let edited = Some(crate::Edited::Words("Look again.".into()));
    let branch = inner.branch_on(None, &id, 0, edited, None).unwrap();
    assert_eq!((wakes(&id), wakes(&branch.id)), (0, 1));
}

#[test]
fn wakes_due_rearms_alarm_when_due_wake_is_elsewhere() {
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .enable_all()
        .build()
        .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let (e, _rx) = crate::Engine::start_on(
        rt.handle().clone(),
        crate::Options {
            paths: crate::config::Paths::in_dir(dir.path()),
            factory: Arc::new(|_, _| None),
            pricer: Arc::new(|_, _| 0),
        },
    );
    e.add_connector(crate::demo::connector());
    let a = e.create().id;
    let b = e.create().id;
    let inner = &e.inner;
    let set = serde_json::json!({ "name": "ci", "every": "1h", "instruction": "Look." });
    inner.wake_tool(&a, prompt::SET, &set);
    inner.wake_tool(&b, prompt::SET, &set);
    let later = now_ms() + 3_600_000;
    inner.convs.lock().update(&a, |m| m.wakes[0].next = 1);
    inner.convs.lock().update(&b, |m| m.wakes[0].next = later);
    // Conversation A is now held by another process: `wakes_due` runs no wake and makes no meta
    // change, yet must still re-arm `wakes` for Conversation B.
    inner.shared.set_elsewhere(&a, true);
    inner.wakes_due();
    let armed = inner.wakes.0.lock().as_ref().map(|(at, _)| *at);
    assert_eq!(armed, Some(later));
}

/// Paused, a wake-up is left out of the soonest and waits for nothing; resumed after its times
/// went by, it comes at its next time from then, none caught up, never said late; resumed past
/// its end, it ended.
#[test]
fn a_paused_wake_up_resumes_at_its_next_time() {
    let now = utc(2026, 11, 13, 9, 0);
    let mut w = Wake {
        waiting: true,
        late: true,
        ..wake("10m", None, Some(now + 3_600_000), now)
    };
    assert!(pause(&mut w, true, now, &Paris));
    assert!(w.paused && !w.waiting);
    let mut a = crate::conversations::fresh("a".into(), None, None, String::new(), Vec::new());
    a.wakes.push(w.clone());
    assert_eq!(soonest(&[a], |_| true), None, "paused: nothing armed");
    // Three periods and a half later: on the grid after now, not the three missed.
    let later = now + 35 * 60_000;
    assert!(pause(&mut w, false, later, &Paris));
    assert_eq!(
        (w.paused, w.late, w.next),
        (false, false, now + 40 * 60_000)
    );
    assert!(pause(&mut w, true, later, &Paris));
    assert!(
        !pause(&mut w, false, now + 2 * 3_600_000, &Paris),
        "past its end"
    );
}

/// Paused by the user, a wake-up due posts nothing and keeps a1pa open for nothing; its pause is
/// written with the meta; an agent setting it again by its name leaves it paused and says so,
/// the user's `/wake` sets it running again.
#[test]
fn a_paused_wake_up_wakes_nothing_and_stays_paused() {
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .enable_all()
        .build()
        .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let (e, _rx) = crate::Engine::start_on(
        rt.handle().clone(),
        crate::Options {
            paths: crate::config::Paths::in_dir(dir.path()),
            factory: Arc::new(|_, _| None),
            pricer: Arc::new(|_, _| 0),
        },
    );
    e.add_connector(crate::demo::connector());
    let id = e.create().id;
    let inner = &e.inner;
    let set = serde_json::json!({ "name": "ci", "every": "10m", "instruction": "Look." });
    inner.wake_tool(&id, prompt::SET, &set);
    assert_eq!(inner.background().wakes, 1);
    e.pause_wake(&id, "ci", true);
    inner.convs.lock().update(&id, |m| m.wakes[0].next = 1);
    inner.wakes_due();
    let m = inner.convs.lock().get(&id).cloned().unwrap();
    assert!(m.mail.is_empty(), "{:?}", m.mail);
    assert_eq!(inner.background().wakes, 0);
    let written: Wake = serde_json::from_value(serde_json::to_value(&m.wakes[0]).unwrap()).unwrap();
    assert!(written.paused);
    let said = inner.wake_tool(&id, prompt::SET, &set);
    assert!(said.contains("it stays paused"), "{said}");
    assert!(inner.convs.lock().get(&id).unwrap().wakes[0].paused);
    e.set_wake(&id, "10m ci").unwrap();
    let w = inner.convs.lock().get(&id).unwrap().wakes[0].clone();
    assert!(!w.paused && w.next > now_ms(), "{w:?}");
}
