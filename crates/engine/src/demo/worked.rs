//! The agents' time of the Analytics' scenario: coding turns over the last weeks in some of its
//! conversations (reads, edits, a build or the tests, then a reply), a conversation that mostly
//! reads, and chats; logged with their dates, and each turn's split given back by day and
//! conversation for the tally, which takes its days in order (the scenario counts them with its
//! calls); the days before them get a share of the day's time too, no conversation's.

use std::collections::BTreeMap;

use alpaa_core::Kind;
use alpaa_memory::NewMsg;

use crate::tally::{self, DayNo};
use crate::timing::{Part, Times, split};
use crate::{Engine, Root};

/// What a conversation's agent does in a turn.
#[derive(Clone, Copy)]
pub(super) enum Work {
    /// Reads a few files, edits some, then runs `cmd` for `build` seconds (a range).
    Codes {
        reads: usize,
        edits: usize,
        cmd: &'static str,
        build: (f64, f64),
    },
    /// Searches and reads, then answers at length.
    Reads,
    /// Answers.
    Chats,
}

/// A small steady generator, as the scenario's.
pub(super) struct Dice(pub u64);

impl Dice {
    fn next(&mut self) -> f64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % 10_000) as f64 / 10_000.0
    }

    /// Between `a` and `b` seconds, in ms.
    fn secs(&mut self, (a, b): (f64, f64)) -> i64 {
        ((a + (b - a) * self.next()) * 1000.0) as i64
    }
}

/// One turn of `work` from `at` (ms): its messages, in order.
fn turn(work: Work, at: i64, d: &mut Dice) -> Vec<(Kind, String, i64)> {
    let mut t = at;
    let mut out = vec![(Kind::User, "On continue ?".to_string(), t)];
    let mut push = |kind: Kind, text: String, wait: i64, t: &mut i64| {
        *t += wait;
        out.push((kind, text, *t));
    };
    match work {
        Work::Codes {
            reads,
            edits,
            cmd,
            build,
        } => {
            push(
                Kind::Agent,
                "Je regarde.".into(),
                d.secs((3.0, 10.0)),
                &mut t,
            );
            for k in 0..reads {
                let call = format!(r#"Read {{"file_path":"src/part_{k}.rs"}}"#);
                push(Kind::Tool, call, d.secs((2.0, 6.0)), &mut t);
                push(
                    Kind::Echo,
                    "fn main() {}".into(),
                    d.secs((0.2, 0.8)),
                    &mut t,
                );
            }
            for k in 0..edits {
                let call = format!(
                    r#"Edit {{"file_path":"src/part_{k}.rs","old_string":"a","new_string":"b"}}"#
                );
                push(Kind::Tool, call, d.secs((20.0, 75.0)), &mut t);
                push(Kind::Echo, "ok".into(), d.secs((0.3, 1.0)), &mut t);
            }
            let call = format!(r#"Bash {{"command":"{cmd}"}}"#);
            push(Kind::Tool, call, d.secs((2.0, 6.0)), &mut t);
            push(Kind::Echo, "ok".into(), d.secs(build), &mut t);
            push(
                Kind::Agent,
                "C'est fait.".into(),
                d.secs((5.0, 15.0)),
                &mut t,
            );
        }
        Work::Reads => {
            for k in 0..6 {
                let call = match k % 3 {
                    0 => r#"Bash {"command":"rg -n 'fn handle' src"}"#.to_string(),
                    1 => r#"Grep {"pattern":"Event"}"#.to_string(),
                    _ => format!(r#"Read {{"file_path":"src/flow_{k}.rs"}}"#),
                };
                push(Kind::Tool, call, d.secs((2.0, 8.0)), &mut t);
                push(Kind::Echo, "...".into(), d.secs((0.5, 3.0)), &mut t);
            }
            push(
                Kind::Agent,
                "Voici le flux.".into(),
                d.secs((30.0, 70.0)),
                &mut t,
            );
        }
        Work::Chats => push(Kind::Agent, "Bien sûr.".into(), d.secs((4.0, 18.0)), &mut t),
    }
    out
}

/// Logs `work`'s turns over the last weeks in conversation `id` (a few days in two, one to three
/// turns each), and adds their time to `days`, each on its day, under `id`.
pub(super) fn seed(
    engine: &Engine,
    id: &str,
    work: Work,
    today: DayNo,
    d: &mut Dice,
    days: &mut BTreeMap<DayNo, BTreeMap<String, Times>>,
) {
    let mut msgs: Vec<NewMsg> = Vec::new();
    let mut roots: Vec<Root> = Vec::new();
    for back in (0..24).rev() {
        if d.next() < 0.55 {
            continue;
        }
        let day = today - back;
        let mut at = tally::day_start_ms(day) + d.secs((9.0 * 3600.0, 11.0 * 3600.0));
        let turns = 1 + (d.next() * 3.0) as usize;
        for _ in 0..turns {
            let one = turn(work, at, d);
            // The turn's own messages, as a journal holds them: its split counts on its day.
            let these: Vec<Root> = one
                .iter()
                .enumerate()
                .map(|(k, (kind, text, date))| Root {
                    i: (roots.len() + k) as u64,
                    kind: *kind,
                    // Copied: the message is logged, and read here as the engine reads it.
                    text: text.clone(),
                    date: *date,
                    images: Vec::new(),
                    imported: false,
                    line: None,
                    more: false,
                })
                .collect();
            // Owned: the scenario's map keeps the id, once per day it worked.
            let conv = days.entry(day).or_default().entry(id.to_string());
            conv.or_default().add_all(split(&these));
            at = one.last().map_or(at, |m| m.2) + d.secs((1_200.0, 5_400.0));
            msgs.extend(one.into_iter().map(|(kind, text, date)| NewMsg {
                date: Some(date),
                ..NewMsg::new(kind, text)
            }));
            roots.extend(these);
        }
    }
    engine.seed(id, msgs);
}

/// A day's time into the tally, each conversation's own (the scenario's days come in order).
pub(super) fn count(engine: &Engine, day: DayNo, convs: &BTreeMap<String, Times>) {
    for (id, t) in convs {
        for p in Part::ALL {
            engine.inner.tally.add_time_on(day, Some(id), p, t.of(p));
        }
    }
}

/// The agents' time of a day before the weeks logged: about what a day of work takes, more on a
/// busy one.
pub(super) fn earlier(engine: &Engine, day: DayNo, busy: f64, d: &mut Dice) {
    // Minutes of each part on an ordinary day.
    let mins = [55.0, 70.0, 25.0, 8.0, 40.0];
    for (p, m) in Part::ALL.into_iter().zip(mins) {
        let ms = m * 60_000.0 * busy * (0.5 + d.next());
        engine.inner.tally.add_time_on(day, None, p, ms as u64);
    }
}
