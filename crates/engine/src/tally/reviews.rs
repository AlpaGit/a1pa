//! The reviews a1pa started after an agent's work (`review`), the findings their reviewers
//! counted, and those the agent addressed, day by day: the findings of a review whose answering
//! turn changed files. a1pa never reads the agent's words, so a finding the agent contested in
//! words, or fixed by a command alone, is not counted as addressed. Each count is dated when it
//! happens: a review started before midnight and answered after it counts on both days.

use std::sync::Arc;

use serde::{Deserialize, Serialize};

use super::{DayNo, GATHER, Tally, today};

/// A day's reviews, or a period's. Copied: three counts, added by value into periods and the
/// answers that cross to the front ends.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reviews {
    /// Reviewers a1pa started.
    pub started: u64,
    /// The findings their reports counted (a report that numbers none adds none).
    pub findings: u64,
    /// The findings of a review whose answering turn changed files.
    pub addressed: u64,
}

impl Reviews {
    pub fn is_empty(&self) -> bool {
        *self == Reviews::default()
    }

    pub fn add(&mut self, o: Reviews) {
        self.started = self.started.saturating_add(o.started);
        self.findings = self.findings.saturating_add(o.findings);
        self.addressed = self.addressed.saturating_add(o.addressed);
    }

    /// The counts in the order a day's block holds them (`codec`): a later version's come after.
    pub(super) fn fields(&self) -> [u64; 3] {
        [self.started, self.findings, self.addressed]
    }

    /// Field `k` of the block set to `v`; one this version does not know is left.
    pub(super) fn set(&mut self, k: u64, v: u64) {
        match k {
            0 => self.started = v,
            1 => self.findings = v,
            2 => self.addressed = v,
            _ => {}
        }
    }
}

impl Tally {
    /// Reviews counted today: one started, a report's findings, an answer's findings addressed.
    pub(crate) fn add_reviews(self: &Arc<Self>, r: Reviews) {
        self.add_reviews_on(today(), r);
    }

    /// The same, on day `now`.
    pub(crate) fn add_reviews_on(self: &Arc<Self>, now: DayNo, r: Reviews) {
        if r.is_empty() {
            return;
        }
        let queue = {
            let mut st = self.st.lock();
            if st.closed {
                tracing::info!("tally: a review after the folder was let go: not counted");
                return;
            }
            st.roll_to(now);
            st.today.reviews.add(r);
            st.dirty = true;
            !std::mem::replace(&mut st.queued, true)
        };
        if queue {
            self.queue(GATHER);
        }
    }
}
