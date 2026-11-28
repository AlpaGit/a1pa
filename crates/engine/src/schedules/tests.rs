use std::sync::Arc;

use chrono::{NaiveDate, NaiveDateTime};

use super::*;
use crate::wake::cadence::Zone;

/// A zone of one hour ahead in winter, two in summer (from 2026-03-29 to 2026-10-25).
struct Paris;

fn utc(y: i32, mo: u32, d: u32, h: u32, mi: u32) -> i64 {
    NaiveDate::from_ymd_opt(y, mo, d)
        .unwrap()
        .and_hms_opt(h, mi, 0)
        .unwrap()
        .and_utc()
        .timestamp_millis()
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

fn blank() -> Schedule {
    Schedule {
        id: "s".into(),
        name: "t".into(),
        when: String::new(),
        every: Every::Minutes(60),
        text: "x".into(),
        folders: Vec::new(),
        pick: None,
        mode: None,
        left: None,
        until: None,
        next: None,
        paused: false,
        settle: true,
        by: None,
        late: false,
    }
}

fn cron(line: &str) -> Every {
    Every::Cron(line.into())
}

/// A time of the day reads as the cron line it means, in either language, with a count and an
/// end after it; a bare number is a count, never an hour.
#[test]
fn a_time_of_the_day_reads_as_its_cron_line() {
    // 2026-06-01 10:00 local, a Monday.
    let now = utc(2026, 6, 1, 8, 0);
    let read = |w: &str| when::read(w, now, &Paris).map(|(w, head, rest)| (w.every, head, rest));
    assert_eq!(
        read("chaque jour à 9h trie les issues"),
        Some((
            cron("0 9 * * *"),
            "chaque jour à 9h".into(),
            "trie les issues".into()
        ))
    );
    assert_eq!(
        read("every day at 9:30pm").map(|r| r.0),
        Some(cron("30 21 * * *"))
    );
    assert_eq!(
        read("tous les jours à 7 h 15").map(|r| r.0),
        Some(cron("15 7 * * *"))
    );
    assert_eq!(
        read("en semaine à 8h").map(|r| r.0),
        Some(cron("0 8 * * 1-5"))
    );
    assert_eq!(
        read("du lundi au vendredi à 18h30").map(|r| r.0),
        Some(cron("30 18 * * 1-5"))
    );
    assert_eq!(
        read("weekdays at 8am").map(|r| r.0),
        Some(cron("0 8 * * 1-5"))
    );
    assert_eq!(
        read("chaque lundi à 9h").map(|r| r.0),
        Some(cron("0 9 * * 1"))
    );
    assert_eq!(
        read("every friday at 17:00").map(|r| r.0),
        Some(cron("0 17 * * 5"))
    );
    assert_eq!(
        read("tous les dimanches à 10h").map(|r| r.0),
        Some(cron("0 10 * * 0"))
    );
    // A wake-up's cadence still reads, and `chaque jour 3 fois` keeps 3 as a count.
    let (w, head, rest) = when::read("chaque jour 3 fois Point", now, &Paris).unwrap();
    assert_eq!(
        (w.every, w.runs, head.as_str(), rest.as_str()),
        (
            Every::Minutes(24 * 60),
            Some(3),
            "chaque jour 3 fois",
            "Point"
        )
    );
    // An end on a date: the end of that day; a day without its year is the next to come.
    let (w, _, _) = when::read("chaque jour à 9h jusqu'au 31/12", now, &Paris).unwrap();
    assert_eq!(w.until, Some(utc(2026, 12, 31, 22, 59)));
    let (w, _, _) = when::read("every day at 9:00 until 2027-01-15 10 times", now, &Paris).unwrap();
    assert_eq!(
        (w.until, w.runs),
        (Some(utc(2027, 1, 15, 22, 59)), Some(10))
    );
    assert_eq!(read("soon"), None);
}

/// A task's runs step by whole periods, count down, and end at their count or their end.
#[test]
fn a_task_counts_its_runs_and_ends() {
    let now = utc(2026, 6, 1, 8, 0);
    let mut s = blank();
    set_when(&mut s, "chaque jour à 9h 2 fois", now, &Paris).unwrap();
    // 09:00 local today is 07:00 UTC, already past: tomorrow's.
    assert_eq!(s.next, Some(utc(2026, 6, 2, 7, 0)));
    let due = s.next.unwrap();
    // Run 5 minutes late: the next keeps its time.
    let (next, left) = after_run(&s, due, due + 5 * 60_000, &Paris);
    assert_eq!((next, left), (Some(utc(2026, 6, 3, 7, 0)), Some(1)));
    s.left = left;
    assert_eq!(
        after_run(&s, utc(2026, 6, 3, 7, 0), utc(2026, 6, 3, 7, 0), &Paris),
        (None, Some(0))
    );
    // An end already past refuses, and words left after the time do not read.
    assert_eq!(
        set_when(&mut s, "every day at 9:00 until 2026-01-01", now, &Paris),
        Err(Refused::Never)
    );
    assert_eq!(
        set_when(&mut s, "every day at 9:00 sort the issues", now, &Paris),
        Err(Refused::When)
    );
}

fn engine(dir: &std::path::Path, rt: &tokio::runtime::Runtime) -> Engine {
    let (e, _rx) = crate::Engine::start_on(
        rt.handle().clone(),
        crate::Options {
            paths: crate::config::Paths::in_dir(dir),
            factory: Arc::new(|_, _| None),
            pricer: Arc::new(|_, _| 0),
            features: Default::default(),
        },
    );
    e.add_connector(crate::demo::connector());
    e
}

fn runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .enable_all()
        .build()
        .unwrap()
}

#[test]
fn an_agents_scheduled_run_executes_when_its_parent_plans() {
    let rt = runtime();
    let dir = tempfile::tempdir().unwrap();
    let e = engine(dir.path(), &rt);
    let parent = e.create().id;
    e.set_mode(&parent, Some(Mode::Plan));
    let task = serde_json::json!({
        "name": "Work", "every": "every day at 09:00", "task": "Work", "mode": "plan"
    });
    rt.block_on(e.inner.schedule_tool(&parent, prompt::SCHEDULE, &task));
    e.inner.schedules.change(|list| {
        list[0].next = Some(1);
        (true, ())
    });
    e.inner.schedules_due();
    let run = e
        .conversations()
        .into_iter()
        .find(|m| m.run.is_some())
        .unwrap();
    assert_eq!(run.launched_by.as_deref(), Some(parent.as_str()));
    assert_eq!(run.mode, Some(Mode::Full));
    e.shutdown();
}

#[test]
fn a_refused_scheduled_occurrence_is_reported_and_advanced_without_a_delayed_run() {
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let e = engine(dir.path(), &rt);
    let owner = e.create().id;
    e.set_subagents(
        &owner,
        Some(crate::subchats::limits::Limits {
            total: std::num::NonZeroU32::new(1),
            ..Default::default()
        }),
    );
    let task =
        serde_json::json!({ "name":"Sort", "every":"every day at 09:00", "task":"Sort issues" });
    rt.block_on(e.inner.schedule_tool(&owner, prompt::SCHEDULE, &task));
    e.inner.schedules.change(|list| {
        list[0].next = Some(1);
        list[0].left = Some(2);
        (true, ())
    });
    // A missing owner still waits for restoration, independently of a capacity refusal.
    e.inner
        .convs
        .lock()
        .update(&owner, |m| m.trashed = Some(now_ms()));
    e.inner.schedules_due();
    assert_eq!(e.schedules()[0].next, Some(1));
    e.inner.convs.lock().update(&owner, |m| m.trashed = None);
    let worker = e.create().id;
    e.inner.convs.lock().update(&worker, |m| {
        m.launched_by = Some(owner.clone());
        m.mail
            .push(crate::conversations::Mail::new("Work still running".into()));
    });
    e.inner.schedules_due();
    let advanced = e.schedules()[0].clone();
    assert!(advanced.next.is_some_and(|next| next > now_ms()));
    assert_eq!(advanced.left, Some(1));
    assert!(!advanced.late, "a skipped occurrence did not run late");
    assert!(!e.conversations().iter().any(|m| m.run.is_some()));
    assert!(
        e.conversations()
            .iter()
            .find(|m| m.id == owner)
            .unwrap()
            .mail
            .iter()
            .any(|m| m.text.contains("This occurrence was skipped")
                && m.text.contains("total subagent limit is 1"))
    );
    // Freeing the place cannot run that skipped instruction later, nor after a real reopen.
    e.inner.convs.lock().update(&worker, |m| m.mail.clear());
    e.inner.schedules_due();
    assert!(!e.conversations().iter().any(|m| m.run.is_some()));
    e.shutdown();
    drop(e);
    let e = engine(dir.path(), &rt);
    e.inner.schedules_due();
    assert_eq!(e.schedules()[0].next, advanced.next);
    assert!(!e.conversations().iter().any(|m| m.run.is_some()));
    e.shutdown();
}

/// A task of the user's runs once at its time, however many times were missed, said late after
/// a miss; its run opens a conversation in its folders, titled with its name, never twice for one
/// moment; it goes with the settled ones once its turn ended well; paused, it runs no more, and
/// resumed, what it missed meanwhile is not caught up.
#[test]
fn a_task_opens_its_run_once_and_settles_it() {
    let rt = runtime();
    let dir = tempfile::tempdir().unwrap();
    let e = engine(dir.path(), &rt);
    let from = e.create_in(vec![dir.path().to_path_buf()]).id;
    let s = e.new_schedule(Some(&from));
    assert_eq!(
        e.edit_schedule(&s.id, Edit::Text("Trie les issues.".into())),
        None
    );
    assert!(
        e.edit_schedule(&s.id, Edit::When("bientôt".into()))
            .is_some()
    );
    let inner = &e.inner;
    // Missed for days while a1pa was closed: one run, late.
    inner.schedules.change(|l| {
        l[0].next = Some(1);
        (true, ())
    });
    inner.schedules_due();
    inner.schedules_due();
    let runs: Vec<_> = e
        .conversations()
        .into_iter()
        .filter(|m| m.run.as_ref().is_some_and(|r| r.of == s.id))
        .collect();
    assert_eq!(runs.len(), 1);
    let run = &runs[0];
    assert!(run.title.starts_with(&s.name), "{}", run.title);
    assert_eq!(run.folders, vec![dir.path().to_path_buf()]);
    assert!(run.launched_by.is_none());
    let task = &e.schedules()[0];
    assert!(task.late && task.next.is_some_and(|n| n > now_ms()));
    // The same moment again (an engine that stopped before its task was written): that run.
    let again = inner.start_run(task, 1).unwrap();
    assert_eq!(again.as_deref(), Some(run.id.as_str()));
    // Its turn ends well: settled, once.
    inner.schedule_turn_ended(&run.id, false, false, true);
    let m = inner.convs.lock().get(&run.id).cloned().unwrap();
    assert!(m.settled && !m.run.unwrap().settle);
    // Paused, it does not run; resumed, it runs at its next time from now.
    e.edit_schedule(&s.id, Edit::Paused(true));
    inner.schedules.change(|l| {
        l[0].next = Some(2);
        (true, ())
    });
    inner.schedules_due();
    e.edit_schedule(&s.id, Edit::Paused(false));
    assert!(e.schedules()[0].next.is_some_and(|n| n > now_ms()));
    let count = e.conversations().iter().filter(|m| m.run.is_some()).count();
    assert_eq!(count, 1);
    // Removed and put back (an undo): there again, its runs kept.
    let (at, gone) = e.remove_schedule(&s.id).unwrap();
    assert!(e.schedules().is_empty());
    e.put_schedule(at, gone);
    assert_eq!(e.schedules().len(), 1);
    // Kept across a restart, in one small file.
    e.shutdown();
    drop(e);
    let e = engine(dir.path(), &rt);
    assert_eq!(e.schedules()[0].text, "Trie les issues.");
}

/// An agent's task, set by its tool, runs as its child: the task's head goes to the child, which
/// reports to it; a failed run stays out of the settled ones; the tool replaces by name and
/// removes; `/schedule` words make a task named by its instruction.
#[test]
fn an_agents_task_runs_as_its_child() {
    let rt = runtime();
    let dir = tempfile::tempdir().unwrap();
    let e = engine(dir.path(), &rt);
    let id = e.create().id;
    let inner = &e.inner;
    let ask = serde_json::json!({ "name": "tri", "every": "every day at 09:00", "task": "Sort the issues." });
    let said = rt.block_on(inner.schedule_tool(&id, prompt::SCHEDULE, &ask));
    assert!(said.starts_with("Scheduled \"tri\""), "{said}");
    rt.block_on(inner.schedule_tool(&id, prompt::SCHEDULE, &ask));
    assert_eq!(e.schedules().len(), 1, "the same name replaces");
    let bad = serde_json::json!({ "name": "x", "every": "soon", "task": "Look." });
    assert!(
        rt.block_on(inner.schedule_tool(&id, prompt::SCHEDULE, &bad))
            .starts_with("every takes")
    );
    let task = e.schedules()[0].clone();
    assert_eq!(task.by.as_deref(), Some(id.as_str()));
    let child = inner.start_run(&task, 7).unwrap().unwrap();
    let m = inner.convs.lock().get(&child).cloned().unwrap();
    assert_eq!(m.launched_by.as_deref(), Some(id.as_str()));
    assert!(
        m.mail
            .iter()
            .any(|x| x.text.contains("launched this chat for the work below"))
    );
    inner.schedule_turn_ended(&child, false, true, true);
    let m = inner.convs.lock().get(&child).cloned().unwrap();
    assert!(!m.settled && !m.run.unwrap().settle);
    assert_eq!(
        rt.block_on(inner.schedule_tool(
            &id,
            prompt::UNSCHEDULE,
            &serde_json::json!({ "name": "none" })
        )),
        "No task none scheduled by this chat: it has scheduled tri."
    );
    assert_eq!(
        rt.block_on(inner.schedule_tool(
            &id,
            prompt::UNSCHEDULE,
            &serde_json::json!({ "name": "tri" })
        )),
        "Removed."
    );
    let s = e
        .schedule_words(Some(&id), "en semaine à 8h Fais le point du jour")
        .unwrap();
    assert_eq!(
        (s.name.as_str(), s.when.as_str()),
        ("Fais le point du jour", "en semaine à 8h")
    );
    assert!(e.schedule_words(None, "en semaine à 8h").is_err());
    // Sent again to the next host: the same task, never a second one.
    let again = e
        .schedule_words(Some(&id), "en semaine à 8h Fais le point du jour")
        .unwrap();
    assert_eq!((again.id.as_str(), e.schedules().len()), (s.id.as_str(), 1));
    // Paused by the user, an agent's task scheduled again under its name stays paused.
    rt.block_on(inner.schedule_tool(&id, prompt::SCHEDULE, &ask));
    let mine = e.schedules().into_iter().find(|t| t.by.is_some()).unwrap();
    e.edit_schedule(&mine.id, Edit::Paused(true));
    rt.block_on(inner.schedule_tool(&id, prompt::SCHEDULE, &ask));
    assert!(e.schedules().iter().any(|t| t.id == mine.id && t.paused));
}

#[test]
fn both_languages_say_every_text() {
    for (name, fr, en) in said::ALL {
        let holes = |s: &'static str| -> Vec<&'static str> {
            s.split('{')
                .skip(1)
                .filter_map(|r| r.split('}').next())
                .collect()
        };
        assert_eq!(holes(fr), holes(en), "{name}");
    }
}
