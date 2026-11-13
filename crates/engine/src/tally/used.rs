//! What one conversation took since it began (item 27 of the list): its tokens, the share of its
//! input read from the cache, and its cost where its calls had a price, its turns and its
//! summaries apart, read from the tally's days. Nothing more is kept on disk for it.

use serde::{Deserialize, Serialize};

use super::{DayNo, Purpose, Share, Tally};

/// What a conversation took over its days. Copied: a few numbers, answered to the front ends.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Used {
    pub total: Share,
    /// Its turns (their tool steps included).
    pub turns: Share,
    /// What the tally counts as summaries: its memory's (Smart-Compact), and a coding agent's
    /// own compaction at rest.
    pub summaries: Share,
    /// Its titles and side questions.
    pub other: Share,
    /// The conversations it started, at any depth (their branches included), and a1pa's
    /// reviewers of its turns: in `total` too (decision of the user, 2026-11-11).
    #[serde(default)]
    pub subchats: Share,
    #[serde(default)]
    pub reviewers: Share,
    /// Some of its calls had a price (an API key, a server with prices): its cost says
    /// something. None had one (an account's plan): no cost is shown.
    pub priced: bool,
    /// Some of its calls had none: a cost shown is that of the others only.
    #[serde(default)]
    pub unpriced: bool,
}

impl Used {
    /// The share of the input read from the cache, in percent: None before any input, or where
    /// nothing went through a cache (a model without one).
    pub fn cached_percent(&self) -> Option<u64> {
        let t = self.total.tokens;
        let input = t.input + t.cache_read + t.cache_write;
        (input > 0 && t.cache_read + t.cache_write > 0).then(|| t.cache_read * 100 / input)
    }
}

/// Whose a conversation counted in another's total is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Whose {
    Own,
    /// One it started (at any depth).
    Sub,
    /// a1pa's reviewer of its turns.
    Reviewer,
}

impl Tally {
    /// What the conversations of `whose` took from day `from` to day `to`, both counted, as one
    /// conversation's total: its own calls by purpose, those it started and its reviewers apart.
    /// Reads files: off the UI's thread.
    pub(crate) fn used(
        &self,
        whose: &std::collections::HashMap<&str, Whose>,
        from: DayNo,
        to: DayNo,
    ) -> Used {
        let mut out = Used::default();
        for d in self.days(from, to) {
            for (k, s) in &d.rows {
                let Some(w) = k
                    .conversation
                    .checked_sub(1)
                    .and_then(|n| whose.get(d.named(n)))
                else {
                    continue;
                };
                out.total.add(*s);
                out.priced |= s.micros > 0;
                out.unpriced |= s.micros == 0 && s.tokens.total() > 0;
                match (w, k.purpose) {
                    (Whose::Own, Purpose::Turn) => out.turns.add(*s),
                    (Whose::Own, Purpose::Summary) => out.summaries.add(*s),
                    (Whose::Own, Purpose::Other) => out.other.add(*s),
                    (Whose::Sub, _) => out.subchats.add(*s),
                    (Whose::Reviewer, _) => out.reviewers.add(*s),
                }
            }
        }
        out
    }
}
