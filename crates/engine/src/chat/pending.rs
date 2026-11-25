//! Messages promoted with Send now stay in the durable queue until submission, not just inbox
//! receipt. Cancelling a queue row and admitting its ticket use the same metadata lock.
//! The answers to the agent's questions go to the running call the same way: made into the
//! user's message, and told to the agent, only once the call admits them (`questions`).

use std::fmt;
use std::sync::{Arc, Weak};

use alpaa_core::{BoxFuture, Input, PendingInput, Pick, Say};
use parking_lot::Mutex;
use tokio::sync::oneshot;

use crate::Inner;
use crate::conversations::{Out, Queued, Sending};

/// What a ticket admits. Copy: a tag and a number, read by each check of the ticket.
#[derive(Clone, Copy, Debug)]
enum Claimed {
    /// The user's queued message of this id (`Queued::id`).
    Queued(u64),
    /// The answers to the agent's questions ready to go when the call admits them, all
    /// together, as the user's message (`questions`).
    Answers,
}

/// A connector waits for the ordinary lane to finish logging the message it has just claimed.
type Receipt = oneshot::Sender<Option<(super::Range, Say)>>;

pub(crate) struct Handoff {
    pub call: u64,
    pub halt: tokio_util::sync::CancellationToken,
    reply: Mutex<Option<Receipt>>,
}

impl Handoff {
    pub fn finish(&self, say: Option<(super::Range, Say)>) {
        if let Some(reply) = self.reply.lock().take() {
            let _ = reply.send(say);
        }
    }
}

struct Ticket {
    // Weak: the engine owns the inbox; a ticket must not keep that owner alive through a cycle.
    inner: Weak<Inner>,
    id: String,
    what: Claimed,
    call: u64,
}

impl fmt::Debug for Ticket {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PendingInput")
            .field("what", &self.what)
            .finish()
    }
}

impl PendingInput for Ticket {
    fn pending(&self) -> bool {
        // Temporary shared ownership keeps the metadata alive during this non-consuming check.
        let Some(inner) = self.inner.upgrade() else {
            return false;
        };
        match self.what {
            Claimed::Queued(q) => inner.convs.lock().get(&self.id).is_some_and(|m| {
                m.queue
                    .iter()
                    .any(|p| p.id == q && p.now == Some(self.call))
            }),
            // Still this call's, and answers no admission took since it was offered.
            Claimed::Answers => {
                let current = inner
                    .chats
                    .lock()
                    .get(&self.id)
                    .is_some_and(|c| c.st.lock().calls == self.call);
                current
                    && inner
                        .convs
                        .lock()
                        .get(&self.id)
                        .is_some_and(|m| inner.answers_ready(&self.id, m))
            }
        }
    }

    fn claim(&self) -> BoxFuture<'_, Option<Say>> {
        // Boxed: the provider-independent admission callback crosses an async trait boundary.
        Box::pin(async move {
            let inner = self.inner.upgrade()?;
            // Shared chat/token: both must survive the cancellable admission wait.
            let chat = inner.chats.lock().get(&self.id).cloned()?;
            let halt = chat.st.lock().halt.clone()?;
            tokio::select! {
                biased;
                _ = halt.cancelled() => None,
                say = inner.claim_pending(&self.id, self.what, self.call) => say,
            }
        })
    }
}

impl Inner {
    pub(crate) fn send_pending(
        self: &Arc<Self>,
        id: &str,
        out: Out,
        from: Option<(u64, u64)>,
        also: Vec<Pick>,
    ) {
        let launch = self.subchats.launching.lock();
        let q = {
            let mut convs = self.convs.lock();
            let busy = self
                .chats
                .lock()
                .get(id)
                .is_some_and(|chat| chat.st.lock().busy);
            if !busy && !self.shared.is_elsewhere(id) {
                drop(convs);
                self.post_also_locked(id, out, from, also);
                return;
            }
            let mut q = None;
            convs.update(id, |m| {
                m.ended = false;
                let pending = Queued {
                    also,
                    now: Some(0),
                    ..Queued::sent_by(out, from)
                };
                q = Some(pending.id);
                m.queue.push(pending);
            });
            q
        };
        drop(launch);
        if let Some(q) = q {
            self.promote_pending(id, Some(q));
        }
        self.emit_conversations();
    }

    /// A new inbox offers urgent messages again; stale tickets carry the old generation only.
    pub(crate) fn promote_pending(self: &Arc<Self>, id: &str, only: Option<u64>) {
        let chat = self.chats.lock().get(id).cloned();
        let Some(chat) = chat else { return };
        let (call, inbox) = {
            let st = chat.st.lock();
            (st.calls, st.inbox.clone())
        };
        let mut ids = Vec::new();
        self.convs.lock().update(id, |m| {
            for q in &mut m.queue {
                if only.is_some_and(|at| at != q.id) || (only.is_none() && q.now.is_none()) {
                    continue;
                }
                let promoted = inbox.as_ref().map_or(0, |_| call);
                if q.now == Some(promoted) && promoted != 0 {
                    continue;
                }
                q.now = Some(promoted);
                if inbox.is_some() {
                    ids.push(q.id);
                }
            }
        });
        if let Some(inbox) = inbox {
            for q in ids {
                let ticket = Ticket {
                    inner: Arc::downgrade(self),
                    // Owned: the ticket lives in a connector after this borrowed id is gone.
                    id: id.to_string(),
                    what: Claimed::Queued(q),
                    call,
                };
                // Shared: protocol buffers may retain the same ticket through a retry.
                let _ = inbox.send(Input::Pending(Arc::new(ticket)));
            }
        }
    }

    /// Conversation `id`'s answers to its agent's questions, ready to go, offered to its running
    /// call as a message sent now: the call takes them at its next admission (between two tool
    /// calls), and only then are they made into the user's message and told to the agent. No
    /// call running, or one that takes no message mid-turn: the turn's end sends them
    /// (`release_queue`); a Stop first leaves them to the user, untold. A ticket offered twice
    /// admits them once: the second finds none left.
    pub(crate) fn offer_answers(self: &Arc<Self>, id: &str) {
        let ready = self
            .convs
            .lock()
            .get(id)
            .is_some_and(|m| self.answers_ready(id, m));
        if !ready {
            return;
        }
        let chats = self.chats.lock();
        let Some(chat) = chats.get(id) else {
            return;
        };
        let st = chat.st.lock();
        let Some(inbox) = &st.inbox else {
            return;
        };
        if st.halt.as_ref().is_some_and(|h| h.is_cancelled()) {
            return;
        }
        let ticket = Ticket {
            inner: Arc::downgrade(self),
            // Owned: the ticket lives in a connector after this borrowed id is gone.
            id: id.to_string(),
            what: Claimed::Answers,
            call: st.calls,
        };
        // Shared: protocol buffers may retain the same ticket through a retry.
        let _ = inbox.send(Input::Pending(Arc::new(ticket)));
    }

    async fn claim_pending(self: &Arc<Self>, id: &str, what: Claimed, call: u64) -> Option<Say> {
        // Shared: admission and its lane observe the same call's cancellation.
        let chat = self.chats.lock().get(id).cloned()?;
        let halt = chat.st.lock().halt.clone()?;
        let (reply, answer) = oneshot::channel();
        // Shared: the lane keeps its receipt while the worker logs a copied entry.
        let handoff = Arc::new(Handoff {
            call,
            halt,
            reply: Mutex::new(Some(reply)),
        });
        {
            let _launch = self.subchats.launching.lock();
            let chat = self.chats.lock().get(id).cloned()?;
            let mut convs = self.convs.lock();
            let st = chat.st.lock();
            if st.calls != call
                || st.inbox.is_none()
                || st.halt.as_ref().is_some_and(|s| s.is_cancelled())
            {
                return None;
            }
            drop(st);
            let mut next = None;
            match what {
                Claimed::Queued(q) => {
                    let at = convs.get(id)?.queue.iter().position(|p| p.id == q)?;
                    convs.update(id, |m| {
                        let mut q = m.queue.remove(at);
                        let from = q.from;
                        let also = std::mem::take(&mut q.also);
                        let out = q.out();
                        // Owned: recovery keeps a copy while the logging lane owns the other.
                        m.sending.push(Sending {
                            at: None,
                            out: out.clone(),
                            from,
                            returned: false,
                            taken: false,
                        });
                        next = Some((out, also));
                    });
                }
                Claimed::Answers => {
                    // Read first: answers an earlier admission took leave nothing to write.
                    if !convs.get(id).is_some_and(|m| self.answers_ready(id, m)) {
                        return None;
                    }
                    // Told to the agent and on their way in one write: a crash finds them
                    // either untold, or sent again from the receipt, never both nor neither.
                    convs.update(id, |m| {
                        let Some(text) = self.tell_answers(id, m) else {
                            return;
                        };
                        let out = Out::text(text);
                        // Owned: recovery keeps a copy while the logging lane owns the other.
                        m.sending.push(Sending {
                            at: None,
                            out: out.clone(),
                            from: None,
                            returned: false,
                            taken: false,
                        });
                        next = Some((out, Vec::new()));
                    });
                }
            }
            let (out, also) = next?;
            self.lane_handoff(id, out, also, Some(handoff));
        }
        if matches!(what, Claimed::Answers) {
            // The user answered: reports held after a Stop flow again, as after any message.
            self.subchats.unhold(id);
        }
        self.emit_conversations();
        let (range, say) = answer.await.ok().flatten()?;
        // Register only when the connector actually receives the logged message. A dropped
        // claim leaves the range in wait, where Stop can return it to the draft.
        let chat = self.chats.lock().get(id).cloned()?;
        let mut convs = self.convs.lock();
        let mut st = chat.st.lock();
        if st.calls != call
            || st.inbox.is_none()
            || st.halt.as_ref().is_some_and(|h| h.is_cancelled())
        {
            return None;
        }
        let at = st.wait.iter().position(|r| *r == range)?;
        convs.update(id, |m| {
            if let Some(s) = m.sending.iter_mut().find(|s| s.at == Some(range.0)) {
                s.taken = true;
            }
        });
        st.wait.remove(at);
        st.sent.push(range);
        Some(say)
    }
}
