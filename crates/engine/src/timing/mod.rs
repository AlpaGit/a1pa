//! Where an agent's time goes, the same in every interface: a turn's time split into five
//! parts, read from what the journal already keeps (each call, its result and each reply, with
//! the date it was logged; docs/CONNECTORS.md §6.6), nothing more written per message.
//!
//! - Build and tests: the run of a command that builds, runs the tests, checks or formats
//!   (`command`: its programs and its words).
//! - Writing code: the model's time that leads to a change of a file (from the event before to
//!   the call that writes), and the change itself.
//! - Reading and searching: reads, searches, file lists, the web, the memory.
//! - Other commands: any other command or tool (a subagent, a tool of an MCP server).
//! - Thinking and answering: the model's time that leads to no change (its thoughts, its reply,
//!   its questions).
//!
//! The stretch from one event of a turn to the next goes to a part (`Clock`): while calls wait
//! for their result, to what the strongest of them does (a build before a read); else, to the
//! model, by what it leads to. A message of the user's, a resumed turn's note or a goal's report
//! opens a turn: the stretch before it is nobody's, unless calls still ran then and a result
//! follows (it was sent into the turn). A call whose result never came adds nothing past its
//! start: nothing is guessed.
//!
//! The engine counts each day's parts as the turns run (`live`, into the tally), and each
//! conversation's share of them, its clock held while a turn waits for a limit, an outage or the
//! user's answer to an approval: such a wait is nobody's time. `split` reads the same parts from
//! a journal (a scenario's turns).

pub mod command;
mod live;
pub mod said;

use std::collections::VecDeque;

use alpaa_core::Kind;
use serde::{Deserialize, Serialize};

use crate::Root;
use crate::activity::{Act, act};

pub(crate) use live::Clocks;

/// A part of an agent's time.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Part {
    /// Building, running the tests, checking or formatting.
    Build,
    /// Writing code: the model's time that leads to a change, and the change.
    Code,
    /// Reading and searching.
    Read,
    /// Any other command or tool.
    Other,
    /// Thinking and answering: the model's time that leads to no change.
    Think,
}

/// How many parts there are.
pub const PARTS: usize = 5;

impl Part {
    /// Every part, in the order bars stack them and lists say them.
    pub const ALL: [Part; PARTS] = [
        Part::Build,
        Part::Code,
        Part::Read,
        Part::Other,
        Part::Think,
    ];

    /// Its place in `ALL` (and in `Times`).
    pub fn index(self) -> usize {
        match self {
            Part::Build => 0,
            Part::Code => 1,
            Part::Read => 2,
            Part::Other => 3,
            Part::Think => 4,
        }
    }
}

/// Milliseconds by part, in `Part::ALL`'s order (an array on the wire).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Times(pub [u64; PARTS]);

impl Times {
    pub fn of(&self, part: Part) -> u64 {
        self.0[part.index()]
    }

    pub fn add(&mut self, part: Part, ms: u64) {
        self.0[part.index()] += ms;
    }

    pub fn add_all(&mut self, o: Times) {
        for (a, b) in self.0.iter_mut().zip(o.0) {
            *a += b;
        }
    }

    pub fn total(&self) -> u64 {
        self.0.iter().sum()
    }

    pub fn is_empty(&self) -> bool {
        self.total() == 0
    }
}

/// How the Analytics rank the conversations of a period: by the tokens they used, or by the time
/// their agents spent building and testing.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Rank {
    #[default]
    Tokens,
    Build,
}

/// What the run of a call counts as, by what it does.
pub fn run_part(act: &Act) -> Part {
    match act {
        Act::Change(_) => Part::Code,
        Act::Command(line) => command::part(line),
        Act::Read(_) | Act::Search(_) | Act::Web(_) | Act::Memory => Part::Read,
        // The agent writing down what it means to do: part of its thinking.
        Act::List => Part::Think,
        Act::Agent(_) | Act::Chat(..) | Act::Image(_) | Act::Show { .. } | Act::Other(_) => {
            Part::Other
        }
    }
}

/// A turn's time, read message by message in the order they were logged (pages of one message
/// are one event).
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Clock {
    /// When the turn under way last did something; None: no turn known yet, or a wait.
    last: Option<i64>,
    /// The calls waiting for their result, oldest first (a CLI may call several at once, and
    /// their results come in that order): what each one's run counts as.
    running: VecDeque<Part>,
    /// The page before: its kind and whether more pages followed (a later page of a message is
    /// the same event).
    prev: Option<(Kind, bool)>,
    /// The engine waits (a limit, an outage, the user's answer): nothing counts, and what follows
    /// counts from when it goes on (`resume`).
    held: bool,
    /// The engine's own clock of a turn it knows at work (`live`): a message of the user's or a
    /// report logged meanwhile was sent into the turn, and opens none.
    live: bool,
    /// Read in a journal: a message that came while calls ran, and the stretch up to it, until
    /// the next page says whether it was sent into the turn (a result follows: the stretch is
    /// the call's) or opened a new one (the calls were cut: it is nobody's).
    pending: Option<(Part, u64)>,
}

impl Clock {
    /// A clock for a turn that began at `at` (ms since the epoch).
    fn started(at: i64) -> Clock {
        Clock {
            last: Some(at),
            ..Clock::default()
        }
    }

    /// The engine's clock for the turn it began at `at`.
    pub fn live(at: i64) -> Clock {
        Clock {
            live: true,
            ..Clock::started(at)
        }
    }

    /// What the stretch to now counts as: the strongest of the calls running (a build before a
    /// read: results may come out of order), else the model's.
    fn running_part(&self) -> Option<Part> {
        self.running.iter().copied().min_by_key(|p| p.index())
    }

    /// The engine waits from `at`: the stretch up to it counts, then nothing until it goes on.
    pub fn hold(&mut self, at: i64, mut add: impl FnMut(Part, u64)) {
        if let Some(last) = self.last.filter(|_| !self.held) {
            let ms = u64::try_from(at - last).unwrap_or(0);
            if ms > 0 {
                add(self.running_part().unwrap_or(Part::Think), ms);
            }
        }
        self.held = true;
        self.last = None;
    }

    /// The engine goes on at `at`: a clock held counts from then.
    pub fn resume(&mut self, at: i64) {
        if std::mem::replace(&mut self.held, false) || self.last.is_none() {
            self.last = Some(at);
        }
    }

    /// One page logged: `add(part, ms)` gets the stretch it closes, if one counts.
    pub fn step(&mut self, r: &Root, mut add: impl FnMut(Part, u64)) {
        let later_page = self.prev.is_some_and(|(k, more)| more && k == r.kind);
        self.prev = Some((r.kind, r.more));
        if later_page {
            return;
        }
        if r.imported {
            // Another tool's dates: no turn of ours.
            self.last = None;
            self.running.clear();
            self.pending = None;
            return;
        }
        // A message that came while calls ran: this page says what it was.
        if let Some((p, ms)) = self.pending.take() {
            if r.kind == Kind::Echo && !self.running.is_empty() {
                add(p, ms);
            } else {
                self.running.clear();
            }
        }
        let opens = matches!(r.kind, Kind::User | Kind::Note | Kind::Work);
        if opens && !self.live {
            // A turn opens, unless calls still run: a result next says it was sent into the turn.
            // A resumed turn's note always opens one: the calls before it were cut.
            let resumed = r.kind == Kind::Note;
            self.pending = match (self.running_part(), self.last.filter(|_| !self.held)) {
                _ if resumed => None,
                (Some(p), Some(last)) => Some((p, u64::try_from(r.date - last).unwrap_or(0))),
                _ => None,
            };
            if self.pending.is_none() {
                self.running.clear();
            }
            if !self.held {
                self.last = Some(r.date);
            }
            return;
        }
        let act = match r.kind {
            Kind::Tool => Some(act(&r.text)),
            _ => None,
        };
        if let Some(last) = self.last.filter(|_| !self.held) {
            let ms = u64::try_from(r.date - last).unwrap_or(0);
            let part = match (self.running_part(), &act) {
                (Some(p), _) => Some(p),
                (None, Some(Act::Change(_))) => Some(Part::Code),
                // A result with no call before it: what ran is not known.
                (None, None) if r.kind == Kind::Echo => None,
                (None, _) => Some(Part::Think),
            };
            if let Some(p) = part.filter(|_| ms > 0) {
                add(p, ms);
            }
        }
        if !self.held {
            self.last = Some(r.date);
        }
        match (r.kind, act) {
            (Kind::Tool, Some(a)) => self.running.push_back(run_part(&a)),
            (Kind::Echo, _) => {
                self.running.pop_front();
            }
            _ => {}
        }
    }
}

/// The parts of `roots` (in order), all of them counted.
pub fn split<'a>(roots: impl IntoIterator<Item = &'a Root>) -> Times {
    let mut clock = Clock::default();
    let mut times = Times::default();
    for r in roots {
        clock.step(r, |part, ms| times.add(part, ms));
    }
    times
}

#[cfg(test)]
mod tests;
