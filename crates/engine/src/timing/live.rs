//! The parts, counted by the engine as the turns run: every message logged passes the clock of its
//! conversation's turn at work (`Inner::emit`), and the stretch it closes goes to the tally's day
//! and to that conversation's share of it. The engine knows what the journal does not: when a
//! turn starts asking, and when it waits (a usage limit, an outage, the user's answer to an
//! approval): its clock is held meanwhile, and goes on from when the turn does.

use std::collections::{HashMap, HashSet};

use parking_lot::Mutex;

use super::Clock;
use crate::{EngineEvent, Inner, TurnState};

/// A turn at work: its clock, whether it waits to ask again, and the approvals it waits on.
struct Live {
    clock: Clock,
    waiting: bool,
    asked: HashSet<String>,
}

impl Live {
    fn held(&self) -> bool {
        self.waiting || !self.asked.is_empty()
    }
}

/// What takes the stretches of conversation `id`'s turn: the tally's day and that conversation.
fn adder<'a>(
    tally: &'a std::sync::Arc<crate::tally::Tally>,
    id: &'a str,
) -> impl FnMut(super::Part, u64) + 'a {
    move |part, ms| tally.add_time(id, part, ms)
}

/// The clock of each conversation's turn at work, in memory: none between turns.
#[derive(Default)]
pub(crate) struct Clocks(Mutex<HashMap<String, Live>>);

impl Inner {
    /// An event of the engine's, as it goes out: the turns' clocks follow what it says
    /// (`Inner::emit`).
    pub(crate) fn time_event(&self, ev: &EngineEvent) {
        let now = crate::conversations::now_ms();
        let tally = &self.tally;
        let add = |id| adder(tally, id);
        let mut clocks = self.clocks.0.lock();
        match ev {
            // The stretches the messages logged close count for today.
            EngineEvent::Logged { id, roots } => {
                if let Some(live) = clocks.get_mut(id) {
                    for r in roots {
                        live.clock.step(r, add(id));
                    }
                }
            }
            EngineEvent::Turn { id, state, .. } => match state {
                // Over: a call still without its result adds nothing more.
                TurnState::Idle => {
                    clocks.remove(id);
                }
                TurnState::Running | TurnState::Settling => match clocks.get_mut(id) {
                    Some(live) => {
                        live.waiting = false;
                        if !live.held() {
                            live.clock.resume(now);
                        }
                    }
                    None => {
                        let live = Live {
                            clock: Clock::live(now),
                            waiting: false,
                            asked: HashSet::new(),
                        };
                        // Its key owned by the map, once per turn.
                        clocks.insert(id.to_string(), live);
                    }
                },
                TurnState::Waiting { .. } => {
                    if let Some(live) = clocks.get_mut(id) {
                        if !live.held() {
                            live.clock.hold(now, add(id));
                        }
                        live.waiting = true;
                    }
                }
            },
            // The user's answer is the user's time, not the agent's.
            EngineEvent::Approval { id, approval } => {
                if let Some(live) = clocks.get_mut(id) {
                    if !live.held() {
                        live.clock.hold(now, add(id));
                    }
                    // Owned: kept until its answer comes (a few at most).
                    live.asked.insert(approval.id.clone());
                }
            }
            EngineEvent::Approved { id, approval, .. } => {
                if let Some(live) = clocks.get_mut(id)
                    && live.asked.remove(approval)
                    && !live.held()
                {
                    live.clock.resume(now);
                }
            }
            _ => {}
        }
    }
}
