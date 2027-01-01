//! Conversations that launch conversations and get their report back (docs/MEMORY.md §7.2).
//!
//! A conversation's agent starts another one on a task (`start_chat`, served by the local MCP
//! server to the CLIs and by our loop to the API turns, from every conversation's first turn on:
//! the tools stay fixed). The new one is a whole conversation, with its memory and its tools; it
//! keeps who started it (`Meta::launched_by`, a few bytes). The folders decide where it works,
//! the parentage to whom it reports. Children execute: Plan becomes Supervised at launch. Their
//! mode is otherwise their parent's unless asked otherwise, brought by
//! `Mode::within` to what its agent offers.
//!
//! When a child's turn ends, fails, waits for the user's approval or is stopped, its parent gets a
//! `work` message "[Title] …" (no new kind): its last reply whole, or the reason, in a1pa's words
//! for the model. A chat that wrote to another gets the report of the turn that takes its message
//! (`Meta::answer_to`), never of one about something else (`Inner::mail_chat`).
//! Reports and messages to one conversation gather for a moment of quiet, then go together
//! (`mail`). The parent never waits nor polls: the tools say so.
//!
//! No invented cap on children or depth: simultaneous limits are the user's own choice, and
//! the model hears them only when its new admission is refused, never as a usage budget.

/// The texts of this module's interfaces, as functions in the interface's language, and the same
/// table by name for the phone's page (`phone::web`).
macro_rules! words {
    ($($(#[$meta:meta])* $name:ident { fr: $fr:expr, en: $en:expr $(,)? })*) => {
        $(
            $(#[$meta])*
            pub fn $name() -> &'static str {
                match crate::lang::current() {
                    crate::lang::Lang::Fr => $fr,
                    crate::lang::Lang::En => $en,
                }
            }
        )*

        /// Every text by name, in French and in English.
        pub const WORDS: &[(&str, &str, &str)] = &[$((stringify!($name), $fr, $en)),*];
    };
}

mod archive;
mod asks;
mod fork;
pub mod limits;
pub(crate) mod mail;
pub mod prompt;
mod reads;
mod rename;
pub mod said;
#[cfg(test)]
mod tests;
pub(crate) use reads::turn_start;
mod tools;
pub mod track;

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::sync::atomic::AtomicU64;

use alpaa_core::Kind;
use parking_lot::Mutex;

use crate::chat::Chat;
use crate::{Engine, FailureKind, Inner, TurnState};

pub use mail::{tests_deliver, tests_delivering, tests_quiet};

/// Every child starts in Full access, including legacy requests for other modes.
pub(crate) fn launch_mode(
    _parent: alpaa_core::Mode,
    _asked: Option<alpaa_core::Mode>,
) -> alpaa_core::Mode {
    alpaa_core::Mode::Full
}

#[cfg(test)]
type SendGate = (
    tokio::sync::oneshot::Sender<()>,
    tokio::sync::oneshot::Receiver<()>,
);
#[cfg(test)]
type KickGate = (std::sync::mpsc::Sender<()>, std::sync::mpsc::Receiver<()>);

/// What the engine holds of conversations that launch conversations, in memory only.
#[derive(Default)]
pub(crate) struct Book {
    /// Starting and counting a child is one step across all launch paths.
    pub(crate) launching: Mutex<()>,
    #[cfg(test)]
    pub(crate) send_gate: Mutex<Option<SendGate>>,
    #[cfg(test)]
    pub(crate) kick_gate: Mutex<Option<KickGate>>,
    /// Per conversation, the last arming of its mail's quiet: only the last one delivers.
    quiet: Mutex<HashMap<String, u64>>,
    next: AtomicU64,
    /// The conversations whose mail is being logged now: one delivery at a time each; true when
    /// the conversation opened meanwhile (`mail::recover`): what an earlier run left is looked at
    /// once that delivery ends, under the same lock, never in the middle of it.
    delivering: Mutex<HashMap<String, bool>>,
    /// The failure each conversation's last call told: its report says it.
    failed: Mutex<HashMap<String, (FailureKind, String)>>,
    /// Per conversation whose turn stopped on a failure only someone can repair, that failure
    /// and those already told it: each try again on the same failure (every look at the
    /// accounts asks a signed-out one again) is told no more, until a turn ends otherwise.
    told: Mutex<HashMap<String, (FailureKind, Vec<String>)>>,
    /// Per conversation at work, those that wrote to it meanwhile and have no answer yet: what
    /// it writes to them is that answer (`Inner::answered`). Until its turn ends.
    asked: Mutex<HashMap<String, HashSet<String>>>,
    /// Per conversation stopped by another one's agent (`stop_chat`), that one: it is not told
    /// its own stop, the others are told who stopped it.
    stopped_by: Mutex<HashMap<String, String>>,
    /// Conversations whose turn ended with their goal on: their report waits for the goal's
    /// verdict (`goal_judged`), so a child with a goal wakes its parent once, not each round.
    judging: Mutex<HashSet<String>>,
    /// Conversations the user stopped: mail still reaches their journal, but waits for the
    /// user's next message rather than start a turn (`hold`).
    pub(crate) held: Mutex<HashSet<String>>,
    /// Conversations whose last turn failed in a way only someone can repair, until their next
    /// call: a track's state says it (`track::state`), and tidying leaves them.
    pub(crate) failing: Mutex<HashSet<String>>,
}

impl Book {
    /// The user stopped conversation `id`: what reaches it waits for the user's next message.
    pub(crate) fn hold(&self, id: &str) {
        // Owned: kept until the user's next message.
        self.held.lock().insert(id.to_string());
    }

    /// The user's message went to conversation `id`: its mail starts turns again.
    pub(crate) fn unhold(&self, id: &str) {
        self.held.lock().remove(id);
    }

    /// A call begins: what an earlier one failed with is not this one's.
    pub(crate) fn calling(&self, id: &str) {
        self.failed.lock().remove(id);
        self.failing.lock().remove(id);
    }

    /// A failure told by a conversation's call, for its report, and for its state in a track
    /// until its next call (as every interface shows a failure).
    pub(crate) fn note_failure(&self, id: &str, kind: FailureKind, text: &str) {
        // Owned: kept until the turn's end reads it.
        self.failed
            .lock()
            .insert(id.to_string(), (kind, text.to_string()));
        // Owned: kept until its next call.
        self.failing.lock().insert(id.to_string());
    }
}

impl Inner {
    /// A turn of conversation `chat` ended (`chat::turns`): its report goes to the one that
    /// started it, and to those that wrote to it, unless it tries again by itself. `stopped`: the
    /// user stopped it (not the engine letting the folder go); `from`: where the turn's messages
    /// began.
    pub(crate) fn turn_ended(
        self: &Arc<Self>,
        chat: &Chat,
        stopped: bool,
        state: &TurnState,
        from: Option<u64>,
    ) {
        let id = &chat.id;
        // Its wake-ups that waited for this turn to end go now (`wake`).
        if matches!(state, TurnState::Idle) || stopped {
            self.wakes_after_turn(id, stopped);
        }
        // A verdict an earlier turn waited for is not this one's.
        self.subchats.judging.lock().remove(id);
        // What it was asked at work and did not answer calls for nothing more.
        if matches!(state, TurnState::Idle) || stopped {
            self.subchats.asked.lock().remove(id);
        }
        let failed = self.subchats.failed.lock().remove(id);
        let by = self.subchats.stopped_by.lock().remove(id);
        // A run of a scheduled task goes with the settled ones once its turn ended well: never
        // one that waits for someone (a failure only they repair, a reply cut at its length).
        let needs = failed
            .as_ref()
            .is_some_and(|(k, _)| prompt::why(*k).is_some() || *k == crate::FailureKind::Cut);
        let done = matches!(state, TurnState::Idle) && !self.goal_reviews(id);
        self.schedule_turn_ended(id, stopped, needs, done);
        if done && !stopped && !needs {
            self.archive_finished_child(id);
        }
        let failure = failed.and_then(|(k, _)| prompt::why(k).map(|why| (k, why)));
        let why = failure.map(|(_, why)| why);
        // A reviewer of a work list's item stopped before its review: the item stays done,
        // unreviewed (`worklists`).
        if (stopped || why.is_some()) && self.is_reviewer(id) {
            crate::worklists::foreman::review_stopped(self, id);
        }
        let (title, mut to) = match self.reports_to(id) {
            Some(r) => r,
            None => return,
        };
        match failure.filter(|_| !stopped) {
            // Those it reports to that know this stop already are not told it again.
            Some((kind, _)) => {
                let mut told = self.subchats.told.lock();
                // Owned: kept until a turn of it ends otherwise.
                let (was, knew) = told
                    .entry(id.to_string())
                    .or_insert_with(|| (kind, Vec::new()));
                if *was != kind {
                    (*was, *knew) = (kind, Vec::new());
                }
                to.retain(|w| !knew.contains(w));
                // Copied: each one told is kept beside the report it gets.
                knew.extend(to.iter().cloned());
                if to.is_empty() {
                    return;
                }
            }
            // It went on (or the user stopped it): a later stop is news again.
            None if stopped || matches!(state, TurnState::Idle) => {
                self.subchats.told.lock().remove(id);
            }
            // It waits to ask again on its own: still the same stop for those told.
            None => {}
        }
        let text = if stopped {
            match by {
                // The one that stopped it knows; the others are told who did.
                Some(by) => {
                    to.retain(|w| *w != by);
                    Some(prompt::stopped_by(&title, id, &by))
                }
                None => Some(prompt::stopped(&title, id)),
            }
        } else {
            match (why, state) {
                (Some(why), _) => Some(prompt::failed(&title, id, why)),
                // Its goal still on: its reviewer reads the turn, and its verdict reports.
                (None, TurnState::Idle) if self.goal_reviews(id) => {
                    // Owned: kept until the verdict.
                    self.subchats.judging.lock().insert(id.to_string());
                    None
                }
                // A reviewer's review: its first answer (a turn resumed after a restart too).
                (None, TurnState::Idle) if self.is_reviewer(id) && first_answer(chat, from) => {
                    let reply = last_reply(chat, from);
                    // The item of a work list it read: verified, or waiting for its answer.
                    let findings = (!reply.trim().is_empty())
                        .then(|| crate::review::findings(&reply))
                        .flatten();
                    // Counted for the Analytics (a reply that numbers none adds none).
                    self.tally.add_reviews(crate::tally::Reviews {
                        findings: findings.unwrap_or(0) as u64,
                        ..Default::default()
                    });
                    crate::worklists::foreman::reviewed(self, id, findings);
                    if reply.trim().is_empty() {
                        Some(prompt::finished(&title, id, ""))
                    } else {
                        // Its review given, it leaves the track for the settled ones (its report
                        // leads to it); a message it gets brings it back.
                        self.convs.lock().update(id, |m| m.settled = true);
                        self.emit_conversations();
                        Some(self.review_report(&title, id, &reply))
                    }
                }
                (None, TurnState::Idle) => {
                    Some(prompt::finished(&title, id, &last_reply(chat, from)))
                }
                // It waits to ask again on its own (an outage, a limit): nothing to say yet.
                (None, _) => None,
            }
        };
        if let Some(text) = text {
            self.report(id, to, text);
        }
    }

    /// The goal's reviewer of conversation `chat` gave its verdict: the report its turn held back
    /// goes now (its last reply, the verdict logged after it).
    pub(crate) fn goal_judged(self: &Arc<Self>, chat: &Chat) {
        // A run whose goal was reviewed: put away once nothing works in it any more.
        let done = !self.at_work(&chat.id);
        self.schedule_turn_ended(&chat.id, false, false, done);
        if done {
            self.archive_finished_child(&chat.id);
        }
        if !self.subchats.judging.lock().remove(&chat.id) {
            return;
        }
        let Some((title, to)) = self.reports_to(&chat.id) else {
            return;
        };
        let from = chat.st.lock().turn_from;
        let text = prompt::finished(&title, &chat.id, &last_reply(chat, from));
        self.report(&chat.id, to, text);
    }

    /// Conversation `id`'s title and those its reports go to (the one that started it, those
    /// that wrote to it); None: no one.
    fn reports_to(&self, id: &str) -> Option<(String, Vec<String>)> {
        let convs = self.convs.lock();
        let m = convs.get(id)?;
        // Copied: the report outlives the list's lock.
        let mut to: Vec<String> = m.launched_by.iter().cloned().collect();
        for w in &m.answer_to {
            if !to.contains(w) {
                // Copied: as above.
                to.push(w.clone());
            }
        }
        // Copied: as above.
        (!to.is_empty()).then(|| (m.title.clone(), to))
    }

    /// Report `text` of conversation `id` to `to`; those that wrote to it got their answer, the
    /// next one goes to its parent alone.
    fn report(self: &Arc<Self>, id: &str, to: Vec<String>, text: String) {
        self.convs.lock().update(id, |m| m.answer_to.clear());
        for parent in to {
            // Copied: each one's mail keeps its own.
            self.post_mail(&parent, text.clone());
        }
    }

    /// Whether conversation `id`'s goal reviewer reads the end of its turns: its goal on, and it
    /// not in Plan mode (`goal::review_after`).
    fn goal_reviews(&self, id: &str) -> bool {
        self.goal_of(id)
            .is_some_and(|g| g.state == crate::goal::GoalState::On)
            && self
                .work_of(id)
                .is_none_or(|w| w.mode != alpaa_core::Mode::Plan)
    }

    /// Whether reports are on their way to conversation `id`: mail waits for it, or a
    /// conversation that reports to it is at work. Its goal's reviewer waits for them: a report
    /// starts a turn, whose end reviews.
    pub(crate) fn awaits_reports(&self, id: &str) -> bool {
        // Owned: the ids of those that report to it, looked at outside the list's lock.
        let reporting: Vec<String> = {
            let convs = self.convs.lock();
            if convs.get(id).is_some_and(|m| !m.mail.is_empty()) {
                return true;
            }
            // One that will take a question of its, and tell it that turn's end.
            let asked = |m: &crate::conversations::Meta| {
                !m.ended
                    && m.mail
                        .iter()
                        .any(|x| said::asker(Kind::Work, &x.text) == Some((id, true)))
                    && !self.subchats.held.lock().contains(&m.id)
            };
            if convs.iter().any(|m| m.trashed.is_none() && asked(m)) {
                return true;
            }
            convs
                .iter()
                .filter(|m| {
                    m.trashed.is_none()
                        && (m.launched_by.as_deref() == Some(id)
                            || m.answer_to.iter().any(|w| w == id))
                })
                .map(|m| m.id.clone())
                .collect()
        };
        reporting.iter().any(|c| self.at_work(c))
    }

    /// Conversation `id`'s coding agent asks the user: the one that started it, and those that
    /// wrote to it, are told what it waits for.
    pub(crate) fn approval_asked(self: &Arc<Self>, id: &str, approval: &alpaa_core::Approval) {
        let Some((title, to)) = self.reports_to(id) else {
            return;
        };
        let what = what_of(approval);
        let text = prompt::waits(&title, id, &what);
        for parent in to {
            // Copied: each one's mail keeps its own.
            self.post_mail(&parent, text.clone());
        }
    }
}

/// An approval in a few words: the tool and what it would do, its first lines when it is long
/// (the parent reads the child for the rest).
fn what_of(approval: &alpaa_core::Approval) -> String {
    const MOST: usize = 2_000;
    let what = approval.what.trim();
    let what = if what.len() > MOST {
        let mut cut = MOST;
        while !what.is_char_boundary(cut) {
            cut -= 1;
        }
        // Allocated: the shortened action, once per approval.
        format!("{}\n[... the rest in read_chat]", &what[..cut])
    } else {
        what.to_string()
    };
    // Allocated: the words, once per approval.
    format!("{}: {what}", approval.tool)
}

/// Whether the turn from `from` holds the conversation's first reply: none of a1pa's before it.
/// A turn resumed after a restart opens on a1pa's note: it is read from the turn it goes on with
/// (the reply it wrote before the restart is its own).
fn first_answer(chat: &Chat, from: Option<u64>) -> bool {
    let from = crate::review::turn::opener(&chat.mem, from.unwrap_or(0));
    !(0..from).any(|i| {
        chat.mem
            .message(i)
            .is_some_and(|r| r.kind == alpaa_core::Kind::Agent)
    })
}

/// The last reply of the turn that began at `from`: its last `a1pa` message, whole. Empty: it
/// wrote none.
pub(crate) fn last_reply(chat: &Chat, from: Option<u64>) -> String {
    let mem = &chat.mem;
    let from = from.unwrap_or(0);
    let mut end = mem.count();
    while end > from {
        let Some(r) = mem.message(end - 1) else {
            return String::new();
        };
        if r.kind == Kind::Agent {
            let mut start = end - 1;
            while start > from
                && mem
                    .message(start - 1)
                    .is_some_and(|p| p.more && p.kind == Kind::Agent)
            {
                start -= 1;
            }
            return mem.say(start, end).0;
        }
        end -= 1;
    }
    String::new()
}

impl Engine {
    /// The user detaches child `id`: a conversation like any other from now on, in the list, and
    /// reporting to no one.
    pub fn detach(&self, id: &str) {
        self.inner.convs.lock().update(id, |m| {
            m.launched_by = None;
            m.answer_to.clear();
        });
        self.inner.emit_conversations();
    }

    /// Stops conversation `id` and every child it started (and theirs), at once. As after any
    /// Stop of the user's, what reaches them is logged and waits for the user's next message
    /// (`hold`): nothing on its way is lost, and the children's stops reach their parent there.
    pub fn stop_all(&self, id: &str) {
        let tree = self.inner.descendants(id);
        self.stop(id);
        for child in &tree {
            self.stop(child);
        }
    }
}

impl Inner {
    /// Every conversation `id` started, then theirs, not detached; a bounded walk.
    pub(crate) fn descendants(&self, id: &str) -> Vec<String> {
        self.walk_children(id, |_| true)
    }

    /// What goes to the trash with `id`: its children, and theirs, not in the trash yet, but for
    /// those shown in a pane and what they started (the user is looking at them: they stay, in
    /// the list while their parent is in the trash, back in its track with it).
    pub(crate) fn trash_with(&self, id: &str) -> Vec<String> {
        // Copied: the pane's conversations outlive the book's lock.
        let shown: Vec<String> = self.panes.kept().map(|l| l.0).unwrap_or_default();
        self.walk_children(id, |c| c.trashed.is_none() && !shown.contains(&c.id))
    }

    /// The conversations below `id` in the tracks that `take` keeps (its children's families,
    /// branches included, then theirs: `track::tree`), walked under the list's lock without a
    /// copy of it.
    fn walk_children(
        &self,
        id: &str,
        take: impl Fn(&crate::conversations::Meta) -> bool,
    ) -> Vec<String> {
        let convs = self.convs.lock();
        // Owned: the ids outlive the list's lock.
        track::tree(convs.iter(), id, take)
            .into_iter()
            .map(|m| m.id.clone())
            .collect()
    }
}
