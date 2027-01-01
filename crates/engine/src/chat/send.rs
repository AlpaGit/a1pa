//! The user's messages: logged in the order they were sent, one conversation at a time, then
//! taken by the running call or queued for the next one. What can't be logged, or what a stop
//! takes back before any model got it, goes back to the conversation's draft (AGENTS.md §3:
//! what the user typed is never lost).

use std::sync::Arc;

use alpaa_core::{Kind, Pick};
use alpaa_memory::Memory;

use super::{Chat, Range, kick};
use crate::conversations::{Out, Queued, Sending, now_ms, title_from};
use crate::drafts::put_before;
use crate::{EngineEvent, Failure, FailureKind, Inner};

impl Inner {
    /// Queues the user's message behind the earlier ones of its conversation: one task per
    /// conversation logs them, in order. On its way from now on (`Meta::sending`): a crash before
    /// it is logged sends it at the next start.
    /// `from`: the client's call that sent it (None: the host's own window).
    pub(crate) fn post(self: &Arc<Self>, id: &str, out: Out, from: Option<(u64, u64)>) {
        self.post_also(id, out, from, Vec::new());
    }

    /// `post`, the message going to the models of `also` too, each on a branch (`fan`).
    pub(crate) fn post_also(
        self: &Arc<Self>,
        id: &str,
        out: Out,
        from: Option<(u64, u64)>,
        also: Vec<Pick>,
    ) {
        let _launch = self.subchats.launching.lock();
        self.post_also_locked(id, out, from, also);
    }

    /// The launch lock also lets a queue decision register its send before a durable end.
    pub(super) fn post_also_locked(
        self: &Arc<Self>,
        id: &str,
        out: Out,
        from: Option<(u64, u64)>,
        also: Vec<Pick>,
    ) {
        self.subchats.unhold(id);
        // Sent now while a cut turn's approvals were asked again (a message sent otherwise waits
        // behind them in the queue): they go, the turn stays cut, said before this message.
        let chat = self.chats.lock().get(id).cloned();
        if let Some(chat) = chat {
            crate::resume::withdraw(self, &chat, true);
        }
        let mut convs = self.convs.lock();
        convs.update(id, |m| {
            m.ended = false;
            // Allocated: the meta keeps its own copy, the lane takes `out`.
            m.sending.push(Sending {
                at: None,
                out: out.clone(),
                from,
                returned: false,
                taken: false,
            })
        });
        // Into its lane in the same hold as its receipt: a queue released meanwhile (a turn's
        // end, on another thread) never overtakes it, nor it the queue (`release_queue`).
        self.lane(id, out, also);
        drop(convs);
    }

    /// A message already on its way (`Meta::sending`), behind the others of its lane, with the
    /// other models it goes to.
    pub(crate) fn lane(self: &Arc<Self>, id: &str, out: Out, also: Vec<Pick>) {
        self.lane_handoff(id, out, also, None);
    }

    pub(crate) fn lane_handoff(
        self: &Arc<Self>,
        id: &str,
        out: Out,
        also: Vec<Pick>,
        handoff: Option<Arc<super::pending::Handoff>>,
    ) {
        let first = {
            let mut lanes = self.lanes.lock();
            let lane = lanes.entry(id.to_string()).or_default();
            lane.push_back(crate::fan::Laned { out, also, handoff });
            lane.len() == 1
        };
        if first {
            // Shared with the lane's task, which outlives this call; the id copied for it.
            let (inner, id) = (Arc::clone(self), id.to_string());
            self.rt.spawn(async move { inner.drain_lane(&id).await });
        }
    }

    /// Logs a conversation's queued messages; a message stays first in its lane until it is
    /// logged, so the lane's length says whether this task runs.
    async fn drain_lane(self: &Arc<Self>, id: &str) {
        loop {
            let next = self.lanes.lock().get(id).and_then(|l| l.front().cloned());
            let Some(crate::fan::Laned { out, also, handoff }) = next else {
                return;
            };
            let logged = send(self, id, out, also, handoff.as_deref()).await;
            if let Some(handoff) = handoff {
                handoff.finish(None);
            }
            if !logged {
                // The engine lets the folder go (`leave`): the lane's messages go to the front of
                // the queue on disk, in order (they were sent before anything queued meanwhile),
                // and the next engine sends them.
                // Their other models stay with this run: the next engine sends them to the
                // conversation's model alone.
                let rest: Vec<Out> = self
                    .lanes
                    .lock()
                    .remove(id)
                    .map(|l| l.into_iter().map(|entry| entry.out).collect())
                    .unwrap_or_default();
                // One write: on their way no more, queued instead. Only the lane's own entries go
                // (not reached yet); one an earlier run left stays for the next engine to settle.
                self.convs.lock().update(id, |m| {
                    // Each with the call that sent it (`chat::again`); as many as the lane held.
                    let mut queued = Vec::with_capacity(rest.len());
                    for out in rest {
                        let returned = m
                            .sending
                            .iter()
                            .find(|s| s.out == out)
                            .is_some_and(|s| s.returned);
                        let from = sent_by(m, &out);
                        arrived(m, None, &out);
                        if !returned {
                            queued.push(Queued::sent_by(out, from));
                        } else if let Some(from) = from {
                            self.logged_calls.lock().add(from);
                        }
                    }
                    m.queue.splice(0..0, queued);
                });
                self.emit_conversations();
                return;
            }
            let mut lanes = self.lanes.lock();
            let done = lanes.get_mut(id).is_none_or(|l| {
                l.pop_front();
                l.is_empty()
            });
            if done {
                lanes.remove(id);
                drop(lanes);
                // A message queued while these were logged waits for a turn's end; if none runs
                // now (a message that could not be logged, a turn already over), it goes now.
                if !self.at_work(id) {
                    self.release_queue(id);
                }
                return;
            }
        }
    }
}

/// The user's message: logged, then taken by the running call or the next one. If it can't be
/// logged, it goes back to the draft, and the failure is shown. False: not logged, the engine
/// lets the folder go (its lane goes to the queue).
async fn send(
    inner: &Arc<Inner>,
    id: &str,
    out: Out,
    also: Vec<Pick>,
    handoff: Option<&super::pending::Handoff>,
) -> bool {
    // A lane entry that had not begun when it was ended is already in the draft. Settle its
    // receipt without logging or submitting it, even if the user has since reopened this chat.
    let returned = inner.convs.lock().get(id).is_some_and(|m| {
        m.sending
            .iter()
            .find(|s| s.at.is_none() && s.out == out)
            .is_some_and(|s| s.returned)
    });
    if returned {
        inner.convs.lock().update(id, |m| {
            if let Some(from) = arrived(m, None, &out) {
                inner.logged_calls.lock().add(from);
            }
        });
        inner.emit_conversations();
        return true;
    }
    let chat = inner.chat_urgent(id).await;
    if inner.leaving() {
        return false;
    }
    let mut at = None;
    let logged = match chat {
        Some(chat) => {
            // Where it goes, on disk for good before it goes there: a crash, of the app or of
            // the machine, between the two finds it in the journal or not, and acts once
            // (`unsent`).
            let count = chat.mem.count();
            at = Some(count);
            inner.convs.lock().update(id, |m| {
                if let Some(s) = m
                    .sending
                    .iter_mut()
                    .find(|s| s.at.is_none() && s.out == out)
                {
                    s.at = Some(count);
                }
            });
            let saver = Arc::clone(&inner.saver);
            // Owned: the blocking task that syncs it outlives the lock.
            let meta = inner.convs.lock().dir(id).join("meta.json");
            let _ = tokio::task::spawn_blocking(move || {
                let _ = saver.flush_path(&meta);
                // Not only in the system's cache: a machine that stops still has it.
                if let Err(e) = crate::saver::sync(&meta) {
                    tracing::warn!("{}: {e}", meta.display());
                }
            })
            .await;
            #[cfg(test)]
            {
                let gate = inner.subchats.send_gate.lock().take();
                if let Some((paused, resume)) = gate {
                    let _ = paused.send(());
                    let _ = resume.await;
                }
            }
            let msg = crate::attach::message(inner, &out);
            chat.mem
                .push(vec![msg])
                .map(|roots| (chat, roots))
                .map_err(|e| e.to_string())
        }
        None if inner.shared.is_elsewhere(id) => {
            // Another a1pa process holds it: the message waits in its queue, kept on disk, and
            // goes from whichever process holds it, or opens it next. One write: on its way no
            // more, queued instead.
            let launch = inner.subchats.launching.lock();
            inner.convs.lock().update(id, |m| {
                let returned = m
                    .sending
                    .iter()
                    .find(|s| s.out == out)
                    .is_some_and(|s| s.returned);
                let from = sent_by(m, &out);
                arrived(m, None, &out);
                if !returned {
                    m.queue.push(Queued::sent_by(out, from));
                } else if let Some(from) = from {
                    inner.logged_calls.lock().add(from);
                }
            });
            drop(launch);
            inner.emit_conversations();
            inner.open_when_free(id);
            return true;
        }
        None => Err("the conversation could not be opened".to_string()),
    };
    let (chat, roots) = match logged {
        Ok(x) => x,
        Err(e) => {
            tracing::error!("conversation {id}: the user's message was not logged: {e}");
            // Back in the draft first: a crash between the two writes then sends it again
            // rather than losing it. Copied: the draft takes one, the other finds its entry.
            let launch = inner.subchats.launching.lock();
            let returned = inner.convs.lock().get(id).is_some_and(|m| {
                m.sending
                    .iter()
                    .find(|s| s.at == at && s.out == out)
                    .is_some_and(|s| s.returned)
            });
            if !returned {
                give_back(inner, id, vec![out.clone()]);
            }
            inner.convs.lock().update(id, |m| {
                arrived(m, at, &out);
            });
            drop(launch);
            inner.emit_conversations();
            inner.emit(EngineEvent::Failure {
                id: id.to_string(),
                failure: Failure {
                    kind: FailureKind::Disk,
                    text: e.to_string(),
                    connector: None,
                },
            });
            return true;
        }
    };
    let Some(first) = roots.first().map(|r| r.i) else {
        return true;
    };
    let end = roots.last().map_or(first, |r| r.i + 1);
    // Sent to other models too: each answers it on a branch cut right after it (`fan`).
    // A durable end can occur while the journal's receipt syncs. Its old send remains logged,
    // but cannot start a model or fan out after the end, even if a newer user send reopened it.
    let launch = inner.subchats.launching.lock();
    let mut ended = false;
    inner.convs.lock().update(id, |m| {
        ended = m.ended;
        if let Some(s) = m.sending.iter_mut().find(|s| s.at == at && s.out == out) {
            // Provider entries may have landed during receipt sync. Recovery can use either
            // watermark, but admission must match this user's actual range from now on.
            s.at = Some(first);
            ended |= s.returned;
            s.taken = !ended && handoff.is_none();
        }
        if m.title.is_empty() {
            // Files alone: the first one's name.
            m.title = match (out.text.trim().is_empty(), out.files.first()) {
                (true, Some(f)) => title_from(&f.name),
                _ => title_from(&out.text),
            };
        }
        m.updated = now_ms();
        // Written in again: back in the list, out of the snoozed and the settled.
        m.snoozed = None;
        m.settled = false;
        // Its activity is now: the moment it was brought back counts no more.
        m.back = None;
    });
    at = Some(first);
    if !ended {
        inner.fan_out(id, also, end, handoff.map(|h| &h.halt));
    }
    // A blocked goal is back at work; a met one is gone.
    if !ended && !handoff.is_some_and(|h| h.halt.is_cancelled()) {
        inner.goal_user_wrote(id);
    }
    // What the user wrote takes the place of the next step's chip (`questions`).
    inner.questions_user_wrote(id, &out.text);
    // Copied: a stop gives the message back as it was sent, its files as files, until a model
    // gets it (`ChatState::outs`); the receipt below takes the other.
    let kept = out.clone();
    inner.emit_conversations();
    inner.emit(EngineEvent::Logged {
        id: id.to_string(),
        roots,
    });
    if ended {
        drop(launch);
    } else {
        let said = take(inner, &chat, (first, end), kept, handoff.map(|h| h.call));
        if let Some(handoff) = handoff {
            handoff.finish(said.map(|say| ((first, end), say)));
        }
        drop(launch);
        if handoff.is_some_and(|h| h.halt.is_cancelled()) {
            // Stop may have completed while this lane was syncing. Its late range must
            // return now instead of starting another turn or waiting for an ended one.
            let drafted = {
                let mut st = chat.st.lock();
                (!st.busy).then(|| std::mem::take(&mut st.wait))
            };
            if let Some(drafted) = drafted {
                to_draft(inner, &chat, drafted);
            }
        } else {
            kick(inner, &chat);
        }
    }
    // Retire the durable receipt only after its range has reached wait/sent (or the draft).
    // Stop's metadata transfer and wait registration must still see the same receipt.
    let flushed = chat.mem.flushed();
    // Shared with the flush task; its owned id and message outlive this lane invocation.
    let (waiting, id_owned) = (Arc::clone(inner), id.to_string());
    inner.rt.spawn(async move {
        flushed.await;
        // Held for a move, what waits is written in a file of its own (`waits`): until it is, this
        // receipt is all that says the message was never asked (`unsent`).
        if waiting.holds() && !waiting.waits.flush(&waiting.saver) {
            return;
        }
        waiting.convs.lock().update(&id_owned, |m| {
            if let Some(from) = arrived(m, at, &out) {
                waiting.logged_calls.lock().add(from);
            }
        });
    });
    true
}

/// The client's call that sent `out`, on its way and not reached yet (None: the host's own).
fn sent_by(m: &crate::conversations::Meta, out: &Out) -> Option<(u64, u64)> {
    m.sending
        .iter()
        .find(|s| s.at.is_none() && s.out == *out)
        .and_then(|s| s.from)
}

/// `out`, which was on its way to `at` (None: not reached yet), is on its way no more; the
/// client's call that sent it, if one did.
fn arrived(m: &mut crate::conversations::Meta, at: Option<u64>, out: &Out) -> Option<(u64, u64)> {
    let k = m
        .sending
        .iter()
        .position(|s| s.out == *out && (s.at == at || s.at.is_none()))?;
    m.sending.remove(k).from
}

impl Inner {
    /// What a run that stopped (a crash) left on its way to `id`'s journal: those the journal
    /// holds are done, the others go again, in order, once. `mem`: its journal.
    /// Leftover sending receipts from a prior run: returns the messages still to log, those the
    /// journal holds that no turn answered, plus whether `Meta::sending` changed in `convs` (e.g.,
    /// already-logged or returned receipts cleared on recovery).
    pub(crate) fn unsent(&self, id: &str, mem: &Memory) -> (Vec<Out>, Vec<Range>, bool) {
        // Those this run posted since are on their way here, behind them.
        let left = self.waits.take_sending(id);
        if left == 0 {
            return (Vec::new(), Vec::new(), false);
        }
        // Allocated: messages that still need logging after crash recovery.
        let mut unsent = Vec::new();
        // Allocated only for a message no turn took.
        let mut unasked = Vec::new();
        let mut changed = false;
        self.convs.lock().update(id, |m| {
            let left = left.min(m.sending.len());
            if left == 0 {
                return;
            }
            changed = true;
            let ours = m.sending.split_off(left);
            for s in std::mem::take(&mut m.sending) {
                if s.returned {
                    if let Some(from) = s.from {
                        self.logged_calls.lock().add(from);
                    }
                    continue;
                }
                let logged = s.at.and_then(|at| {
                    logged_since(mem, at, &crate::attach::logged(&self.files, &s.out))
                });
                if let Some(range) = logged {
                    if !answered_after(mem, range.1) {
                        unasked.push(range);
                    }
                    // Logged: a client's call that sent it, asked again here, runs no more.
                    if let Some(from) = s.from {
                        self.logged_calls.lock().add(from);
                    }
                    continue;
                }
                // Allocated: the lane takes one copy, the meta keeps the other.
                unsent.push(s.out.clone());
                m.sending.push(Sending {
                    at: None,
                    out: s.out,
                    from: s.from,
                    returned: false,
                    taken: false,
                });
            }
            m.sending.extend(ours);
        });
        if !unsent.is_empty() {
            tracing::info!("conversation {id}: {} messages sent again", unsent.len());
        }
        (unsent, unasked, changed)
    }
}

/// Whether a turn left anything in the journal from `end` on.
fn answered_after(mem: &Memory, end: u64) -> bool {
    (end..mem.count()).any(|i| {
        mem.message(i)
            .is_some_and(|r| !matches!(r.kind, Kind::User | Kind::Work | Kind::Note))
    })
}

/// Where `text` was logged from `at` on: the first message of the user there is it, whole
/// (one lane logs them, one at a time, in order; a call's entries may come between).
fn logged_since(mem: &Memory, at: u64, text: &str) -> Option<Range> {
    let count = mem.count();
    for i in at..count {
        let r = mem.message(i)?;
        if r.kind != Kind::User || r.imported {
            continue;
        }
        let mut end = i + 1;
        while end < count && mem.message(end - 1).is_some_and(|p| p.more) {
            end += 1;
        }
        // Its pages joined (a few at most, read once at a start after a crash).
        return (mem.say(i, end).0 == text).then_some((i, end));
    }
    None
}

/// A message logged: to the running call if nothing waits before it and it goes whole beside
/// the call's view, else to the next call, which asks even a model at its usage limit, once (a
/// refused request costs nothing). A new message also ends the replay of what a model refused:
/// the conversation moved on.
fn take(
    inner: &Arc<Inner>,
    chat: &Arc<Chat>,
    msg: Range,
    out: Out,
    handoff: Option<u64>,
) -> Option<alpaa_core::Say> {
    // Read before the chat's lock: the conversations' lock is taken before it elsewhere, and
    // the message's images are read from disk. Only what a running call may take now.
    // Its own statement: the chat's lock is let go before the conversations' is taken. Made
    // for the running call's model, which may not be the conversation's (the switch chose it),
    // and for that call only (`calls`).
    let (running, mut reader, call) = {
        let st = chat.st.lock();
        (st.inbox.is_some(), st.reader, st.calls)
    };
    let fits = || {
        if reader.tools {
            let sent = crate::attach::sent(&inner.files, &chat.mem, &[msg]);
            chat.mem.whole_sent(msg.0, &sent) == msg.0
        } else {
            chat.mem.whole(msg.0) == msg.0
        }
    };
    // A message with PDFs its model reads waits for the next call: the room of the running one
    // was measured without them, and a refusal could not go again once the call acted.
    let say = (running && fits())
        .then(|| {
            let (text, images) = chat.mem.say(msg.0, msg.1);
            crate::attach::for_model(&inner.files, text, &images, &mut reader)
        })
        .filter(|say| !say.imgs.iter().any(|i| i.mime == alpaa_core::PDF));
    let convs = inner.convs.lock();
    if handoff.is_some()
        && convs
            .get(&chat.id)
            .is_some_and(|m| m.sending.iter().any(|s| s.at == Some(msg.0) && s.returned))
    {
        return None;
    }
    let mut st = chat.st.lock();
    st.refused.clear();
    if handoff == Some(st.calls)
        && st.inbox.is_some()
        && st.wait.is_empty()
        && !st.halt.as_ref().is_some_and(|h| h.is_cancelled())
        && let Some(say) = say
    {
        // Until the connector receives the receipt, Stop still owns this waiting range.
        st.wait.push(msg);
        st.outs.push((msg.0, out));
        drop(st);
        drop(convs);
        answer_cards(inner, chat);
        return Some(say);
    }
    if handoff.is_none()
        && let Some(say) = say
        && st.wait.is_empty()
        && st.calls == call
        && let Some(inbox) = &st.inbox
        && inbox.send(say.into()).is_ok()
    {
        st.sent.push(msg);
        // A stop before the model takes it gives it back as sent, files as files.
        st.outs.push((msg.0, out));
        drop(st);
        drop(convs);
        // In its inbox first, so the connector finds it.
        answer_cards(inner, chat);
        return None;
    }
    st.wait.push(msg);
    st.outs.push((msg.0, out));
    st.anyway = true;
    drop(st);
    drop(convs);
    // A call that can't take it now (it takes no message, or this one waits behind others)
    // still has its cards answered: left waiting, the call would hold the message behind a card
    // the user answered by sending it. It reaches the next call.
    answer_cards(inner, chat);
    None
}

/// The cards of `chat`'s running call waiting on the user take a message of theirs as their
/// answer: declined, the message after (docs/CONNECTORS.md §6.3).
fn answer_cards(inner: &Arc<Inner>, chat: &Chat) {
    for (approval, decision) in inner.approvals.answer_by_message(&chat.id, false) {
        inner.emit(EngineEvent::Approved {
            // Copied into the event, which crosses to the interfaces.
            id: chat.id.clone(),
            approval,
            decision,
        });
    }
}

/// Messages no model got: their text and files back in the draft, before what it holds; as the
/// user sent them, else (found waiting at a start) as the journal holds them.
pub(super) fn to_draft(inner: &Arc<Inner>, chat: &Chat, ranges: Vec<Range>) {
    if ranges.is_empty() {
        return;
    }
    // Only the user's own words go back: a report of the goal's reviewer waiting to go (a work
    // message) is no draft's, however it came to wait (a restart, a host that left).
    let ranges: Vec<Range> = ranges
        .into_iter()
        .filter(|&(a, _)| chat.mem.message(a).is_none_or(|r| r.kind == Kind::User))
        .collect();
    // Allocated: the messages as sent, taken out of the state in one lock.
    let mut kept: Vec<Option<Out>> = {
        let mut st = chat.st.lock();
        ranges
            .iter()
            .map(|&(a, _)| {
                let k = st.outs.iter().position(|(at, _)| *at == a)?;
                Some(st.outs.swap_remove(k).1)
            })
            .collect()
    };
    // Allocated: one message each, handed to the draft.
    let outs = ranges
        .iter()
        .zip(kept.iter_mut())
        .map(|(&(a, b), kept)| {
            kept.take().unwrap_or_else(|| {
                let (text, images) = chat.mem.say(a, b);
                Out {
                    text,
                    files: crate::attach::back(&inner.files, &images),
                }
            })
        })
        .collect();
    // Returned ranges and their draft persist together: a receipt not yet flushed to the
    // journal must not replay these words after a Stop followed by a machine crash.
    let mut text = String::new();
    inner.convs.lock().update(&chat.id, |m| {
        for s in &mut m.sending {
            if s.at.is_some_and(|at| ranges.iter().any(|r| r.0 == at)) {
                s.returned = true;
            }
        }
        text = returned(m, outs);
    });
    if !text.is_empty() {
        inner.draft_back(&chat.id, text);
    }
    inner.emit_conversations();
}

/// Messages back in a conversation's draft, before what it holds: their texts joined, their
/// files before its files. The app puts the text back in the composer (`EngineEvent::Draft`);
/// the files show from the meta.
pub(super) fn give_back(inner: &Arc<Inner>, id: &str, outs: Vec<Out>) {
    let mut text = String::new();
    inner.convs.lock().update(id, |m| text = returned(m, outs));
    if !text.is_empty() {
        inner.draft_back(id, text);
    }
    inner.emit_conversations();
}

/// Updates a draft in the same metadata write as marking its sending receipts returned.
pub(crate) fn returned(m: &mut crate::conversations::Meta, outs: Vec<Out>) -> String {
    // Owned only while returning user words: joined once into the durable draft.
    let mut texts = Vec::new();
    // Owned attachments move into the draft, without duplicating their stored contents.
    let mut files = Vec::new();
    for out in outs {
        if !out.text.is_empty() {
            texts.push(out.text);
        }
        files.extend(out.files);
    }
    // A text that starts with `!` went as a message: it comes back escaped (`bang`).
    let text = crate::bang::back_to_field(texts.join("\n\n"));
    if !text.is_empty() {
        m.draft = put_before(&text, &m.draft);
    }
    if !files.is_empty() {
        // Those already there stay where they are; the others come first.
        files.retain(|f| !m.files.iter().any(|g| g.id == f.id));
        files.append(&mut m.files);
        m.files = std::mem::take(&mut files);
    }
    text
}
