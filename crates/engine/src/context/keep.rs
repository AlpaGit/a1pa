//! What is kept of the spreads in memory: the last of each kind of call (front ends, the host),
//! and a conversation's sums for the averages, with what teaches a CLI's rate and what holds back
//! a burst of compactions.

use super::{Call, Share, Spread};

/// The last spread of each kind of call of a conversation, as the front ends and the host keep
/// them. Cloned: a front end copies one out to draw it.
#[derive(Clone, Debug, Default)]
pub struct Last(Vec<Spread>);

impl Last {
    /// Keeps `s` in place of the last of its kind.
    pub fn keep(&mut self, s: Spread) {
        self.0.retain(|k| k.call != s.call);
        self.0.push(s);
    }

    /// The last spread of `call`, if one was told.
    pub fn of(&self, call: Call) -> Option<&Spread> {
        self.0.iter().find(|s| s.call == call)
    }

    /// The kinds told, in the order the front ends offer them.
    pub fn kinds(&self) -> Vec<Call> {
        // Owned: a handful of tags, for the choice between them.
        Call::ALL
            .into_iter()
            .filter(|c| self.of(*c).is_some())
            .collect()
    }

    /// The spread to show when `asked` is chosen: its own, else the turn's, else the first told.
    pub fn shown(&self, asked: Call) -> Option<&Spread> {
        self.of(asked)
            .or_else(|| self.of(Call::Turn))
            .or_else(|| self.0.iter().min_by_key(|s| s.call as u8))
    }

    /// Every spread kept.
    pub fn all(&self) -> &[Spread] {
        &self.0
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

/// The kind after `now` among `kinds` told (the one before with `back`), round; None when fewer
/// than two were told.
pub fn next_kind(kinds: &[Call], now: Call, back: bool) -> Option<Call> {
    if kinds.len() < 2 {
        return None;
    }
    let n = kinds.len();
    let at = kinds.iter().position(|c| *c == now).unwrap_or(0);
    Some(kinds[if back { (at + n - 1) % n } else { (at + 1) % n }])
}

/// The running sums of a conversation's calls this run, kind by kind, for the average; and the
/// last turn counted, for the rate a CLI's turns teach (`Rates::learn_change`).
#[derive(Debug, Default)]
pub struct Sums {
    by: Vec<(Call, Vec<Share>, u32)>,
    /// What the CLI's own part depends on (its connector, model, mode, folder), the bytes
    /// weighed and the tokens counted, of the last turn counted.
    pub(crate) last: Option<(String, u64, u64)>,
    /// When a compaction's spread was last told, and the one held back since (a burst of
    /// compactions tells one a second).
    pub(crate) told: Option<tokio::time::Instant>,
    pub(crate) held: Option<Spread>,
}

impl Sums {
    /// Adds a call's parts.
    pub fn add(&mut self, call: Call, shares: &[Share]) {
        let at = match self.by.iter().position(|(c, ..)| *c == call) {
            Some(k) => k,
            None => {
                self.by.push((call, Vec::new(), 0));
                self.by.len() - 1
            }
        };
        let (_, by, calls) = &mut self.by[at];
        for s in shares {
            match by.iter_mut().find(|b| b.part == s.part) {
                Some(b) => {
                    b.bytes += s.bytes;
                    b.tokens += s.tokens;
                }
                None => by.push(*s),
            }
        }
        *calls += 1;
    }

    /// The average of the calls of `call` added (none before the first).
    pub fn average(&self, call: Call) -> Vec<Share> {
        let Some((_, by, calls)) = self.by.iter().find(|(c, ..)| *c == call) else {
            return Vec::new();
        };
        let n = u64::from((*calls).max(1));
        // Owned: the average, sent with a spread.
        by.iter()
            .map(|b| Share {
                part: b.part,
                bytes: b.bytes / n,
                tokens: b.tokens / n,
            })
            .collect()
    }
}
