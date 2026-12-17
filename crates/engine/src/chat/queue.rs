//! The user's messages held while a turn is at work (AGENTS.md §3, "File"): shown above the
//! composer, each one can be taken back to edit or sent at once, and the rest go on their own
//! when the turn ends. They live in the conversation's meta, so a crash loses none: a queue an
//! earlier run left goes as soon as its conversation opens again. A queued message is not
//! logged: the memory only sees it once it goes, like any message sent.
//!
//! The app names a queued message by its id, never by its place: once the head has left, a
//! click on a row still acts on that row's message, and a second click finds nothing to do.

use std::sync::Arc;

use alpaa_core::Pick;

use super::send::returned;
use crate::Inner;
use crate::conversations::{Out, Queued, Sending};

impl Inner {
    /// Whether the conversation is at work: a turn running, messages being logged, or the
    /// approvals of a turn cut by a restart asked again (a message waits behind them, as behind
    /// the call that asked them, unless they take it as their answer: `send_or_queue`). One that
    /// waits to ask again (an outage, a usage limit) is not: a message sent then goes at once,
    /// with what waited, and is tried at once (`call`).
    pub(crate) fn at_work(&self, id: &str) -> bool {
        if self.lanes.lock().get(id).is_some_and(|l| !l.is_empty()) {
            return true;
        }
        let chat = self.chats.lock().get(id).cloned();
        chat.is_some_and(|c| {
            let st = c.st.lock();
            st.busy || st.asking.is_some()
        })
    }

    /// The user's message: queued behind the turn at work, else sent after what was queued.
    ///
    /// Checked and queued in one step, under the list's lock: the end of a turn (or of the
    /// messages being logged) sends the queue only once it has ended, through that lock. So a
    /// message is either queued before that and goes with the queue, or finds the conversation
    /// at rest and goes here; it never stays queued with nothing coming to send it.
    /// `also`: the other models it goes to, each on a branch (`fan`). `cards`: the cards waiting
    /// that the interface saw take the user's words as their answer (empty: it answers none, as
    /// a message a1pa sends for a gesture, the answers to the agent's questions, one sent again).
    pub(crate) fn send_or_queue(
        self: &Arc<Self>,
        id: &str,
        out: Out,
        from: Option<(u64, u64)>,
        also: Vec<Pick>,
        cards: Vec<String>,
    ) {
        let elsewhere = self.shared.is_elsewhere(id);
        let launch = self.subchats.launching.lock();
        self.subchats.unhold(id);
        // A card that waits on the user, one of those the interface saw take the message, takes
        // it as its answer (docs/CONNECTORS.md §6.3): it goes to the running call now, never
        // behind the card in the queue.
        if !cards.is_empty() && !elsewhere && self.approvals.take_message(id, &cards) {
            self.approvals.mark(id, cards);
            self.post_also_locked(id, out, from, also);
            return;
        }
        let at_rest = {
            let mut convs = self.convs.lock();
            // This is a new explicit user send, including one queued behind an old call.
            convs.update(id, |m| m.ended = false);
            // At work, or held by another process: it waits in the queue.
            if self.at_work(id) || elsewhere {
                convs.update(id, |m| {
                    m.queue.push(Queued {
                        also,
                        ..Queued::sent_by(out, from)
                    })
                });
                None
            } else {
                Some((out, also))
            }
        };
        if let Some((out, also)) = at_rest {
            // Register both the old queue and this explicit user send before an end can pass
            // their admission decision. No later post can accidentally reopen an ended chat.
            let _ = self.release_queue_locked(id);
            self.post_also_locked(id, out, from, also);
        }
        drop(launch);
        if elsewhere {
            self.open_when_free(id);
        }
        self.emit_conversations();
    }

    /// Sends what was queued, in order: the turn ended, the user sends again, or the
    /// conversation opens with a queue an earlier run left. Returns true when it broadcast an
    /// updated `Conversations` list (via question settlement or queue release).
    pub(crate) fn release_queue(self: &Arc<Self>, id: &str) -> bool {
        // Held by another a1pa process: the queue waits for it (or for this one to open it).
        // Letting the folder go: the next engine sends it.
        if self.shared.is_elsewhere(id) || self.leaving() {
            return false;
        }
        let (ended, settle_questions) = {
            let convs = self.convs.lock();
            match convs.get(id) {
                Some(m) => (
                    m.ended,
                    !m.questions.is_empty() && self.questions_need_settle(id, m),
                ),
                None => (false, false),
            }
        };
        if ended {
            return false;
        }
        // The answers to the agent's questions given meanwhile that no call took go too
        // (`questions`).
        if settle_questions {
            self.settle(id);
        }
        // Queued no more and on their way, in one write: a crash never finds them in neither.
        let released = {
            let _launch = self.subchats.launching.lock();
            self.release_queue_locked(id)
        };
        if released {
            self.emit_conversations();
        }
        settle_questions || released
    }

    /// The caller holds `launching`; no question settlement here can recursively send.
    /// Returns true when at least one queued message moved into its lane and changed meta.
    fn release_queue_locked(self: &Arc<Self>, id: &str) -> bool {
        // Owned messages move to their lanes in the same write as their persistent receipts.
        let mut outs: Vec<(Out, Vec<Pick>)> = Vec::new();
        {
            let mut convs = self.convs.lock();
            if convs.get(id).is_none_or(|m| m.ended || m.queue.is_empty()) {
                return false;
            }
            convs.update(id, |m| {
                for mut q in std::mem::take(&mut m.queue) {
                    let from = q.from;
                    let also = std::mem::take(&mut q.also);
                    let out = q.out();
                    // Allocated: the lane takes one copy, the meta keeps the other.
                    outs.push((out.clone(), also));
                    m.sending.push(Sending {
                        at: None,
                        out,
                        from,
                        returned: false,
                        taken: false,
                    });
                }
            });
            // Into the lane in the same hold: a message sent meanwhile on another thread
            // (`post`) goes after them, as it was sent after them.
            for (out, also) in outs {
                self.lane(id, out, also);
            }
        }
        true
    }

    /// The conversations whose queue an earlier run left (it closed, or crashed, during a turn),
    /// or messages waiting for their answer (`waits`): each one opens, and opening sends its
    /// queue and asks what waited, as that run would have.
    pub(crate) fn resume_queues(self: &Arc<Self>) {
        // Borrowed iteration avoids cloning every Meta at startup; only the few ids with pending
        // work are owned past the lock and ordered most-recent-first as `list()` does.
        let mut by_recency: Vec<(i64, String)> = Vec::new();
        // Allocated: only conversations with leftover `sending` receipts (usually zero).
        let mut sending: Vec<(String, usize)> = Vec::new();
        {
            let convs = self.convs.lock();
            for m in convs.iter() {
                // A goal left on goes on too, as a cut turn does.
                let goal_on = m
                    .goal
                    .as_ref()
                    .is_some_and(|g| g.state == crate::goal::GoalState::On);
                if m.trashed.is_some()
                    || !(goal_on
                        || !(m.queue.is_empty() && m.sending.is_empty() && m.mail.is_empty()))
                {
                    continue;
                }
                if !m.sending.is_empty() {
                    // Cloned: id outlives the conversations lock for `waits.sending_left`.
                    sending.push((m.id.clone(), m.sending.len()));
                }
                // Cloned: id moves to the spawned task that opens this conversation.
                by_recency.push((m.updated, m.id.clone()));
            }
        }
        by_recency.sort_by_key(|b| std::cmp::Reverse(b.0));
        // Owned: sorted ids of conversations to resume; reused directly when adding waited ids.
        let mut queued: Vec<String> = by_recency.into_iter().map(|(_, id)| id).collect();
        for (id, count) in sending {
            self.waits.sending_left(&id, count);
        }
        let waited = self.waits.ids();
        if !waited.is_empty() {
            let convs = self.convs.lock();
            for id in waited {
                // In the trash, it waits there: asked again once restored and opened.
                let trashed = convs.get(&id).is_some_and(|m| m.trashed.is_some());
                if !trashed && !queued.contains(&id) {
                    queued.push(id);
                }
            }
        }
        for id in queued {
            // Shared with the task that opens it.
            let inner = Arc::clone(self);
            self.rt.spawn(async move {
                let _ = inner.chat(&id).await;
            });
        }
    }

    /// Queued message `q`, sent now: the running call takes it between two tool calls, else
    /// the next one does. Nothing if it already left.
    pub(crate) fn send_queued(self: &Arc<Self>, id: &str, q: u64) {
        let launch = self.subchats.launching.lock();
        let busy = self
            .chats
            .lock()
            .get(id)
            .is_some_and(|chat| chat.st.lock().busy);
        if busy || self.shared.is_elsewhere(id) {
            drop(launch);
            self.promote_pending(id, Some(q));
            return;
        }
        // Shared: resumed approvals belong to the interrupted call, not this explicit send.
        if let Some(chat) = self.chats.lock().get(id).cloned() {
            crate::resume::withdraw(self, &chat, true);
        }
        let next = {
            let mut convs = self.convs.lock();
            let Some(at) = convs
                .get(id)
                .and_then(|m| m.queue.iter().position(|p| p.id == q))
            else {
                return;
            };
            let mut next = None;
            convs.update(id, |m| {
                let mut q = m.queue.remove(at);
                let also = std::mem::take(&mut q.also);
                let from = q.from;
                let out = q.out();
                // Owned recovery receipt: queue removal and send registration persist together.
                m.sending.push(Sending {
                    at: None,
                    out: out.clone(),
                    from,
                    returned: false,
                    taken: false,
                });
                next = Some((out, also));
            });
            next
        };
        if let Some((out, also)) = next {
            self.lane(id, out, also);
        }
        drop(launch);
        self.emit_conversations();
    }

    /// Queued message `q` taken back, to edit it; None if it already left (sent, or taken
    /// back by an earlier click).
    pub(crate) fn unqueue(&self, id: &str, q: u64) -> Option<Out> {
        let taken = {
            let mut convs = self.convs.lock();
            let at = convs.get(id)?.queue.iter().position(|m| m.id == q)?;
            let mut taken = None;
            convs.update(id, |m| taken = Some(m.queue.remove(at).out()));
            taken
        };
        self.emit_conversations();
        // A text that starts with `!` went as a message: it comes back escaped (`bang`).
        taken.map(|out| Out {
            text: crate::bang::back_to_field(out.text),
            files: out.files,
        })
    }

    /// A stop gives the queue back to the draft, like everything no model got.
    pub(crate) fn queue_to_draft(
        self: &Arc<Self>,
        id: &str,
        drafted: Option<&mut Vec<super::Range>>,
    ) {
        // Shared: the Stop transfer coordinates with the lane's wait registration.
        let chat = self.chats.lock().get(id).cloned();
        let text = {
            let mut convs = self.convs.lock();
            if convs.get(id).is_none_or(|m| {
                m.queue.is_empty() && m.sending.iter().all(|s| s.taken || s.returned)
            }) {
                return;
            }
            // Owned: one draft event after the queue and draft have been saved together.
            let mut text = String::new();
            convs.update(id, |m| {
                // Move the queued messages into the draft, with no copy or intermediate
                // persisted state in which neither the queue nor the draft has their words.
                // A lane's receipt can still be syncing when Stop ends its connector. Copy its
                // unsent words into the draft and mark recovery returned in this same write.
                let mut outs: Vec<Out> = m
                    .sending
                    .iter_mut()
                    .filter_map(|s| {
                        if s.taken || s.returned {
                            return None;
                        }
                        s.returned = true;
                        Some(s.out.clone())
                    })
                    .collect();
                outs.extend(std::mem::take(&mut m.queue).into_iter().map(Queued::out));
                let was_returned = |at| {
                    m.sending
                        .iter()
                        .any(|s| s.returned && !s.taken && s.at == Some(at))
                };
                if let Some(drafted) = drafted {
                    drafted.retain(|r| !was_returned(r.0));
                }
                if let Some(chat) = &chat {
                    let mut st = chat.st.lock();
                    st.wait.retain(|r| !was_returned(r.0));
                    st.outs.retain(|(at, _)| !was_returned(*at));
                }
                text = returned(m, outs);
            });
            text
        };
        if !text.is_empty() {
            self.draft_back(id, text);
        }
        self.emit_conversations();
    }
}
