//! A message sent again by a front end whose host went before answering (it crashed between
//! running the call and writing its answer): the call is asked of the next host under the same
//! name, which never saw it. The message runs once all the same (`host::calls`): if it already
//! reached the conversation, it is not sent a second time.
//!
//! The call's name (its front end's number and its own) goes with its message while it waits,
//! in the queue or on its way to the journal (`Queued::from`, `Sending::from`), and the
//! messages logged, by this run or by an earlier one whose receipts it read, are remembered by it
//! (`Inner::logged_calls`, the latest 1024, in RAM): a message is found by the call that sent
//! it, never by its words, so two messages alike sent one after the other are two. A message an
//! earlier run logged and whose receipt it removed is not found: that run answered its call by
//! then (a host answers a message when it takes it, before logging it).
//!
//! Every client's call checks, whether or not it says it is sent again (an outbox taken in never
//! says so, nor a call a phone kept across a reload of its page): its name is its own, so a
//! message the user sends twice is two calls, never one.
//!
//! A command the user runs (`bang`) is found the same way: its call is in the meta while it runs
//! (`Meta::ran`), then with its end in the mail (`Mail::from`) until the journal holds it.

use std::collections::{HashSet, VecDeque};

use crate::Inner;

/// Calls remembered: far more than a front end has unanswered when its host goes.
const KEPT: usize = 1024;

/// The latest clients' calls whose messages were logged, in RAM only: 16 bytes each.
#[derive(Default)]
pub(crate) struct LoggedCalls {
    set: HashSet<(u64, u64)>,
    order: VecDeque<(u64, u64)>,
}

impl LoggedCalls {
    pub(crate) fn add(&mut self, from: (u64, u64)) {
        if self.set.insert(from) {
            self.order.push_back(from);
        }
        while self.order.len() > KEPT {
            if let Some(old) = self.order.pop_front() {
                self.set.remove(&old);
            }
        }
    }

    fn has(&self, from: (u64, u64)) -> bool {
        self.set.contains(&from)
    }
}

impl Inner {
    /// Whether the message of client call `from`, sent again, already reached conversation `id`:
    /// queued, on its way, or logged by an earlier run.
    pub(crate) fn reached(&self, id: &str, from: (u64, u64)) -> bool {
        let waiting = self.convs.lock().get(id).is_some_and(|m| {
            m.queue.iter().any(|q| q.from == Some(from))
                || m.sending.iter().any(|s| s.from == Some(from))
                // A command it ran (`bang`): at work, or its end on its way to the journal.
                || m.ran.contains(&from)
                || m.mail.iter().any(|x| x.from == Some(from))
        });
        waiting || self.logged_calls.lock().has(from)
    }
}
