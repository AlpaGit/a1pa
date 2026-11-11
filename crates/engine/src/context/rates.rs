//! The rate a call's bytes are made tokens at, model by model: 3.3 bytes a token to start (what a
//! real turn of Claude Code counted for English prose), then learned on what the provider counts,
//! in memory only (back to the start at each launch, nothing on disk). Two kinds of calls teach
//! it: one whose whole request a1pa weighed (a key, a server: the count is of a1pa's parts
//! alone), and two turns of a coding agent's CLI in a row on the same model, where what a1pa's
//! parts changed by is set against what the count changed by (the CLI's own part, the same
//! from one turn to the next, falls out). The latest counts weigh most: each new one halves the
//! weight of those before.

use std::collections::HashMap;

use parking_lot::Mutex;
use serde::{Deserialize, Serialize};

/// The rate before any count, in hundredths of a byte a token: 3.3.
pub const START: u16 = 330;
/// Rates outside these, in hundredths, are no text's: a count that does not match what was sent
/// (a provider that counts something else).
const LOWEST: u16 = 100;
const HIGHEST: u16 = 800;
/// The bytes a count needs to say something of the rate: below, the provider's own framing of
/// the request (a few dozen tokens) weighs too much.
const SAMPLE: u64 = 2_048;
/// What a1pa's parts must change by from one turn of a CLI to the next for the change to teach
/// the rate: the CLI's own part may move a little too (its environment, its date), and that
/// stays small beside it.
const CHANGE: u64 = 16_384;

/// The rate a spread's bytes were made tokens at. Copied: a number and a flag.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rate {
    /// Hundredths of a byte a token.
    pub centi: u16,
    /// Learned on this model's counts (else the start).
    pub learned: bool,
}

impl Default for Rate {
    fn default() -> Self {
        Rate {
            centi: START,
            learned: false,
        }
    }
}

/// What each model's counts taught, as decayed sums of bytes and of tokens.
#[derive(Default)]
pub(crate) struct Rates(Mutex<HashMap<String, (f64, f64)>>);

impl Rates {
    /// The rate of `model` now.
    pub(crate) fn of(&self, model: &str) -> Rate {
        match self.0.lock().get(model) {
            Some(&(bytes, tokens)) if tokens > 0.0 => Rate {
                centi: (bytes / tokens * 100.0)
                    .round()
                    .clamp(f64::from(LOWEST), f64::from(HIGHEST)) as u16,
                learned: true,
            },
            _ => Rate::default(),
        }
    }

    /// Learns that `bytes` of text a1pa sent to `model` counted `tokens` (its images taken out).
    pub(crate) fn learn(&self, model: &str, bytes: u64, tokens: u64) {
        if bytes < SAMPLE || tokens == 0 {
            return;
        }
        let centi = bytes as f64 / tokens as f64 * 100.0;
        if !(f64::from(LOWEST)..=f64::from(HIGHEST)).contains(&centi) {
            return;
        }
        let mut by = self.0.lock();
        // Owned: the model's name keys its rate, once per model this run.
        let (b, t) = by.entry(model.to_string()).or_insert((0.0, 0.0));
        *b = *b / 2.0 + bytes as f64;
        *t = *t / 2.0 + tokens as f64;
    }

    /// Learns on two turns of a CLI in a row on `model`: the bytes a1pa weighed and the tokens
    /// counted for the one before (`was`) and this one (`now`).
    pub(crate) fn learn_change(&self, model: &str, was: (u64, u64), now: (u64, u64)) {
        let bytes = now.0 as i64 - was.0 as i64;
        let tokens = now.1 as i64 - was.1 as i64;
        if bytes.unsigned_abs() < CHANGE || bytes.signum() != tokens.signum() {
            return;
        }
        self.learn(model, bytes.unsigned_abs(), tokens.unsigned_abs());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A model starts at 3.3 bytes a token; its counts teach it, the latest weighing most; a
    /// count too small or that matches no text teaches nothing; another model keeps the start.
    #[test]
    fn a_model_learns_its_rate_on_its_counts() {
        let r = Rates::default();
        assert_eq!(r.of("m"), Rate::default());
        r.learn("m", 1_000, 250);
        r.learn("m", 40_000, 100_000);
        assert_eq!(r.of("m"), Rate::default(), "nothing learned yet");
        r.learn("m", 40_000, 10_000);
        assert_eq!(
            r.of("m"),
            Rate {
                centi: 400,
                learned: true
            }
        );
        // Those before halved (20 000 and 5 000), then 30 000 and 10 000 added.
        r.learn("m", 30_000, 10_000);
        assert_eq!(r.of("m").centi, 333);
        assert_eq!(r.of("other"), Rate::default());
    }

    /// Two turns of a CLI teach by their change, only when a1pa's parts moved enough, and the
    /// count moved the same way.
    #[test]
    fn a_cli_teaches_by_the_change_between_two_turns() {
        let r = Rates::default();
        r.learn_change("m", (50_000, 30_000), (60_000, 33_000));
        assert!(!r.of("m").learned, "too small a change");
        r.learn_change("m", (50_000, 30_000), (90_000, 29_000));
        assert!(!r.of("m").learned, "the count moved the other way");
        r.learn_change("m", (90_000, 40_000), (50_000, 28_000));
        assert_eq!(r.of("m").centi, 333);
    }
}
