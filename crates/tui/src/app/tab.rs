//! What the terminal's tab says (`crate::tab`): the conversation shown, its turns at work or
//! waiting for the user; and the moments that call the user back while the terminal is not in
//! focus (`alpaa_engine::notify`), for the conversations this terminal sent to in this run (a
//! turn driven from the window or the phone is theirs), as the window's notifications do.

use std::time::{Duration, Instant};

use alpaa_engine::goal::GoalState;
use alpaa_engine::notify::{self, Moment, Now};

use super::App;
use crate::port::Port;
use crate::tab::Progress;

/// How long a moment waits before it is told: what follows it at once (the queue's next turn,
/// an answer given elsewhere, a second question) is read first, and a burst is told once.
const SETTLE: Duration = Duration::from_millis(300);

impl<P: Port> App<P> {
    /// The tab's title (the conversation shown) and its progress: the agent waits for the user
    /// in one of this terminal's conversations (the one shown, those it sent to in this run),
    /// else one of them is at work.
    pub fn tab(&self) -> (Option<&str>, Progress) {
        // As given: an untitled conversation leaves the tab to "a1pa" alone.
        let title = self
            .current
            .as_deref()
            .and_then(|id| self.meta(id))
            .map(|m| m.title.as_str());
        let mine = self
            .current
            .iter()
            .chain(self.sent_here.iter())
            .map(String::as_str);
        let mut progress = Progress::Off;
        for id in mine {
            if self.asking(id) {
                return (title, Progress::Waiting);
            }
            if self.threads.get(id).is_some_and(|t| t.at_work()) {
                progress = Progress::Working;
            }
        }
        // One they started that asks the user (a notification says so too).
        let started = self
            .approvals
            .iter()
            .any(|(id, a)| !a.is_empty() && self.started_from_here(id));
        match started {
            true => (title, Progress::Waiting),
            false => (title, progress),
        }
    }

    /// Whether conversation `id` waits for the user's answer: an approval, a question its agent
    /// waits on, a goal blocked on the user.
    fn asking(&self, id: &str) -> bool {
        self.approvals.get(id).is_some_and(|a| !a.is_empty())
            || self.meta(id).is_some_and(|m| {
                alpaa_engine::questions::waits_for_user(m)
                    || alpaa_engine::goal::waits_for_user(m.goal.as_ref())
            })
    }

    /// `asking`, or a decision its agent went on without that still waits for the user's answer:
    /// what a notification says (`alpaa_engine::notify`).
    fn asks(&self, id: &str) -> bool {
        self.asking(id)
            || self
                .meta(id)
                .is_some_and(alpaa_engine::questions::asks_user)
    }

    /// The user sent a message from here to conversation `id`: its moments may call them back.
    pub(super) fn sent_from_here(&mut self, id: &str) {
        if !self.sent_here.contains(id) {
            // Owned: the set keeps the conversation's id, once.
            self.sent_here.insert(id.to_string());
        }
    }

    /// Something happened in conversation `id` that may call the user back: kept for `SETTLE`,
    /// with what else comes meanwhile.
    pub(super) fn call_back(&mut self, id: &str, moment: Moment, now: Instant) {
        // One started by a conversation sent to from here calls back too when it asks or runs out
        // of usage (the one that started it is told nothing of either); its turn's end goes to
        // the one that started it, which tells it in its own.
        let here = self.sent_here.contains(id)
            || (matches!(moment, Moment::Asks | Moment::OutOfUsage) && self.started_from_here(id));
        if !self.term_calls || !here || !self.port.notifications() {
            return;
        }
        if self.calls.iter().any(|(c, m, _)| c == id && *m == moment) {
            return;
        }
        // Owned: the moment waits past this call.
        self.calls.push((id.to_string(), moment, now + SETTLE));
    }

    /// Whether conversation `id` was started (or its starter, and so on) by one this terminal sent
    /// to in this run: a bounded walk up who started whom.
    fn started_from_here(&self, id: &str) -> bool {
        let mut at = self.meta(id).and_then(|m| m.launched_by.as_deref());
        for _ in 0..64 {
            let Some(by) = at else {
                return false;
            };
            if self.sent_here.contains(by) {
                return true;
            }
            at = self.meta(by).and_then(|m| m.launched_by.as_deref());
        }
        false
    }

    /// When the first moment waiting is due.
    pub(super) fn calls_at(&self) -> Option<Instant> {
        self.calls.iter().map(|(_, _, at)| *at).min()
    }

    /// The moments due by `now` worth a call back, each as what happened and its conversation's
    /// title, once per conversation (the first worth one): none while the terminal is in focus,
    /// where the list says it. Allocated: the few calls, and their titles.
    pub fn calls_due(&mut self, now: Instant) -> Vec<(&'static str, String)> {
        let mut due = Vec::new();
        let mut k = 0;
        while k < self.calls.len() {
            if self.calls[k].2 > now {
                k += 1;
                continue;
            }
            // Copied: the id names the moments taken out of the list below.
            let id = self.calls[k].0.clone();
            // Its other moments go with it: told once.
            let mut moments = Vec::new();
            self.calls.retain(|(c, m, _)| {
                if *c == id {
                    moments.push(*m);
                    false
                } else {
                    true
                }
            });
            if self.term_focused {
                continue;
            }
            let t = self.threads.get(&id);
            let now = Now {
                running: t.is_some_and(|t| t.running()),
                out_of_usage: notify::turn_calls_user(t.and_then(|t| t.turn.as_ref())),
                failure: t.and_then(|t| t.failure.as_ref()).map(|f| f.kind),
                asking: self.asks(&id),
                goal_on: self
                    .meta(&id)
                    .and_then(|m| m.goal.as_ref())
                    .is_some_and(|g| g.state == GoalState::On),
            };
            if let Some(said) = moments.into_iter().find_map(|m| notify::told(m, now)) {
                let title = self
                    .meta(&id)
                    .map(crate::items::title)
                    .unwrap_or_else(|| crate::texts::untitled().to_string());
                due.push((said, title));
            }
        }
        due
    }

    /// The conversations' list changed: a question that now waits for the user's answer (its
    /// agent waits on it or not), a goal met or blocked, may call the user back.
    pub(super) fn listed_moments(&mut self, new: &[alpaa_engine::conversations::Meta]) {
        use alpaa_engine::questions::asks_user;
        // Where nothing can call the user back, nothing is looked for.
        if !self.term_calls || (self.sent_here.is_empty()) {
            return;
        }
        let now = Instant::now();
        // Owned: the moments outlive the lists' borrows (a few at most).
        let mut moments: Vec<(String, Moment)> = Vec::new();
        let worth = |m: &alpaa_engine::conversations::Meta| {
            asks_user(m)
                || m.goal
                    .as_ref()
                    .is_some_and(|g| matches!(g.state, GoalState::Done | GoalState::Blocked))
        };
        for m in new.iter().filter(|m| worth(m)) {
            let old = self.list.iter().find(|o| o.id == m.id);
            if asks_user(m) && !old.is_some_and(asks_user) {
                moments.push((m.id.clone(), Moment::Asks));
            }
            if let Some(goal) = &m.goal
                && matches!(goal.state, GoalState::Done | GoalState::Blocked)
                && old
                    .and_then(|o| o.goal.as_ref())
                    .is_none_or(|g| g.id != goal.id || g.state != goal.state)
            {
                let met = goal.state == GoalState::Done;
                moments.push((m.id.clone(), Moment::Goal { met }));
            }
        }
        for (id, moment) in moments {
            self.call_back(&id, moment, now);
        }
    }
}
