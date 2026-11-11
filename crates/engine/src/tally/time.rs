//! The agents' time a day counts, by part (`timing`), and each conversation's share of it.

use std::sync::Arc;

use super::{DayNo, GATHER, Tally, today};
use crate::timing::Part;

impl Tally {
    /// An agent's time (ms) in a part, in `conversation`'s turn, counted today.
    pub(crate) fn add_time(self: &Arc<Self>, conversation: &str, part: Part, ms: u64) {
        self.add_time_on(today(), Some(conversation), part, ms);
    }

    /// The same, on day `now`; `conversation` None: the day's alone (a scenario's earlier days).
    pub(crate) fn add_time_on(
        self: &Arc<Self>,
        now: DayNo,
        conversation: Option<&str>,
        part: Part,
        ms: u64,
    ) {
        if ms == 0 {
            return;
        }
        let queue = {
            let mut st = self.st.lock();
            if st.closed {
                tracing::info!("tally: time after the folder was let go: not counted");
                return;
            }
            st.roll_to(now);
            let day = &mut st.today;
            day.time.add(part, ms);
            if let Some(c) = conversation {
                let name = day.name(c);
                day.convs.entry(name).or_default().add(part, ms);
            }
            st.dirty = true;
            !std::mem::replace(&mut st.queued, true)
        };
        if queue {
            self.queue(GATHER);
        }
    }
}
