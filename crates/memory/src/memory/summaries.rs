//! Smart-Compact on or off (docs/MEMORY.md §9 bis): whether the memory summarizes at all.
//!
//! Off, the journal still takes every message, word for word, but no node builds (none of the
//! free ones either), no call is made, and no turn waits: the agent manages its own context.
//! Turned back on, the nodes and the views it left out build in the background, as an import's
//! (side 1, §9): the messages logged while it was off are behind `behind`, and no turn waits for
//! them. Every node is still built once and never again, and the views go on from where they
//! were: nothing here rebuilds a view (§5.3).

use alpaa_core::Part;

use super::Memory;
use super::state::State;

/// Whether a conversation's memory summarizes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Summaries {
    /// Smart-Compact on: every node builds. Those whose last message comes before `behind` (the
    /// messages logged while it was off) build in the background: no turn waits for them.
    On { behind: u64 },
    /// Smart-Compact off: nothing builds, no call is made, no turn waits.
    Off,
}

impl Default for Summaries {
    fn default() -> Summaries {
        Summaries::On { behind: 0 }
    }
}

impl Summaries {
    /// The first message whose nodes a turn waits for. Off, none: what is logged meanwhile
    /// builds behind once it is on again, and a memory opened off files what it holds there
    /// without reading a message (`State::side`).
    pub fn behind(self) -> u64 {
        match self {
            Summaries::On { behind } => behind,
            Summaries::Off => u64::MAX,
        }
    }
}

impl Memory {
    /// Turns the summaries on or off. Off cuts the calls in flight (their nodes wait, built once
    /// it is on again) and lets every waiting turn go; on starts what waits, those before
    /// `behind` in the background.
    pub fn set_summaries(&self, summaries: Summaries) {
        {
            let mut st = self.shared().state.lock();
            st.off = summaries == Summaries::Off;
            if st.off {
                for job in st.busy.values() {
                    job.token.cancel();
                }
            } else {
                let behind = summaries.behind().min(st.count);
                st.refile(behind);
            }
            st.fit(false);
        }
        self.shared().pump();
    }
}

impl State {
    /// Moves the background's start to `behind`: each node not built goes to the side it now
    /// falls on.
    fn refile(&mut self, behind: u64) {
        if behind == self.behind {
            return;
        }
        self.behind = behind;
        // Allocated: the queues are taken out whole and filed again, as `ready` files into the
        // very queues a borrow would read; once per switch back on, the nodes not built only.
        let ready: Vec<Part> = std::mem::take(&mut self.ready)
            .into_iter()
            .flat_map(|levels| {
                levels
                    .into_iter()
                    .enumerate()
                    .flat_map(|(l, q)| q.into_iter().map(move |i| Part::new(l as u32, i)))
            })
            .collect();
        self.sides.clear();
        for p in ready {
            self.ready(p, true);
        }
    }
}
