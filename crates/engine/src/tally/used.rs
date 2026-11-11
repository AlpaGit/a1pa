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

impl Tally {
    /// What conversation `id` took from day `from` to day `to`, both counted. Reads files: off
    /// the UI's thread.
    pub(crate) fn used(&self, id: &str, from: DayNo, to: DayNo) -> Used {
        let mut out = Used::default();
        for d in self.days(from, to) {
            for (k, s) in &d.rows {
                if k.conversation == 0 || d.named(k.conversation - 1) != id {
                    continue;
                }
                out.total.add(*s);
                out.priced |= s.micros > 0;
                out.unpriced |= s.micros == 0 && s.tokens.total() > 0;
                match k.purpose {
                    Purpose::Turn => out.turns.add(*s),
                    Purpose::Summary => out.summaries.add(*s),
                    Purpose::Other => out.other.add(*s),
                }
            }
        }
        out
    }
}
