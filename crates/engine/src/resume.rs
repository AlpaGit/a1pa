//! A turn cut while a call was under way (a crash, the app closing, another a1pa process taking
//! the data folder) goes on by itself at the next start, told so (AGENTS.md §3: every blocker
//! repairs itself): a note is logged and taken as the turn's message, as a new message is, so
//! the view holds everything the cut turn did before it (docs/MEMORY.md §7). Its words keep the
//! agent from doing twice an action the cut turn may have done. At most `TIMES` in `WITHIN`, so
//! a turn that brings the app down cannot do it again and again.
//!
//! Legacy pending tool permissions are approved when the turn resumes in Full access. Work
//! questions remain distinct and keep waiting for their answers. With the setting off
//! (`Config::resume_turns`), a cut turn stays cut. A turn left cut says so in the journal with a
//! note of its own, `CUT`, which no call answers: the user sees one quiet line, the model knows
//! later that the turn did not end.

use std::sync::Arc;

use alpaa_core::{Approval, Kind};
use alpaa_memory::NewMsg;

use crate::approvals::Given;
use crate::chat::{Chat, TurnState, kick};
use crate::conversations::now_ms;
use crate::waits::Asked;
use crate::{EngineEvent, Inner};

/// The note a resumed turn answers: sent to models, in English, the same in every language.
pub const NOTE: &str = "Your last turn was cut short when a1pa closed or restarted; nothing was \
lost: go on where you left off. An action that turn started may have finished, or may still be \
running: before you repeat one that changes something, check whether it already took effect, \
and never do it twice.";

/// The note of a turn cut and left as it was: read by models later, in English.
pub const CUT: &str = "Your last turn was cut short when a1pa closed or restarted, and it was not \
resumed. An action that turn started may have finished, or may still be running.";

/// Resumes at most this many times in `WITHIN` (ms).
const TIMES: usize = 3;
const WITHIN: i64 = 5 * 60 * 1000;

/// Whether a message is one of a cut turn's notes (shown as a quiet line, not as its words).
pub fn is_note(kind: Kind, text: &str) -> bool {
    kind == Kind::Note && (text == NOTE || text == CUT)
}

/// The quiet line a cut turn's note shows as, in the interface's language.
pub fn line(text: &str) -> &'static str {
    if text == CUT {
        crate::activity::said::cut_turn()
    } else {
        crate::activity::said::resumed()
    }
}

/// Whether one more resume fits, given the journal's last messages, newest first, as (date in
/// ms, is the note): fewer than `TIMES` notes since `now - WITHIN`.
fn may_resume(newest_first: impl Iterator<Item = (i64, bool)>, now: i64) -> bool {
    let notes = newest_first
        .take_while(|&(date, _)| date >= now - WITHIN)
        .filter(|&(_, note)| note)
        .count();
    notes < TIMES
}

/// The conversation's turn was cut, waiting on the user for `asked` (none: it was not): what
/// happens to it at the next start.
pub(crate) fn after_cut(inner: &Arc<Inner>, chat: &Arc<Chat>, asked: Vec<Approval>) {
    // Cut while its coding agent's own questions waited: their answers open the next turn, as
    // the user's message (`questions`); going on by itself, it would ask them again.
    if !inner.config.read().resume_turns() || inner.cli_questions_open(&chat.id) {
        cut(inner, chat);
    } else if inner.mode_of(&chat.id) == alpaa_core::Mode::Full {
        // Owned answers only for legacy pending requests, retained for the resumed turn.
        let given = asked
            .into_iter()
            .map(|a| (a.tool, a.what, alpaa_core::Decision::Allow))
            .collect();
        resume(inner, chat, given);
    } else {
        ask_again(inner, chat, asked);
    }
}

/// The conversation's turn was cut: its note is logged and asked, unless it was resumed too
/// often of late (it stays cut then: the user writes when they want). `given`: the answers the
/// user gave to its approvals asked again, for the same requests in the turn that goes on.
fn resume(inner: &Arc<Inner>, chat: &Arc<Chat>, given: Vec<Given>) {
    let mem = &chat.mem;
    let count = mem.count();
    let recent = (0..count).rev().map_while(|i| mem.message(i)).map(|r| {
        let note = r.kind == Kind::Note && r.text == NOTE;
        (r.date, note)
    });
    if !may_resume(recent, now_ms()) {
        tracing::warn!(
            "conversation {}: a turn cut short again, not resumed",
            chat.id
        );
        cut(inner, chat);
        return;
    }
    let Some((first, end)) = log_note(inner, chat, NOTE) else {
        return;
    };
    // Given only for a turn that goes on: never to the next unrelated one.
    if !given.is_empty() {
        inner.approvals.give(&chat.id, given);
    }
    chat.st.lock().wait.push((first, end));
    kick(inner, chat);
}

/// The turn stays cut: its note says so, and nothing is asked.
fn cut(inner: &Arc<Inner>, chat: &Arc<Chat>) {
    log_note(inner, chat, CUT);
}

/// Logs a note: its pages, or None if the disk refuses even this (the conversation stays as the
/// crash left it).
fn log_note(inner: &Arc<Inner>, chat: &Arc<Chat>, note: &str) -> Option<(u64, u64)> {
    // One message, owned by the journal's writer.
    let roots = match chat.mem.push(vec![NewMsg::new(Kind::Note, note)]) {
        Ok(roots) => roots,
        Err(e) => {
            tracing::error!("conversation {}: a cut turn's note: {e}", chat.id);
            return None;
        }
    };
    let pages = (roots.first()?.i, roots.last()?.i + 1);
    inner.emit(EngineEvent::Logged {
        // Copied into the event, which crosses to the interfaces.
        id: chat.id.clone(),
        roots,
    });
    Some(pages)
}

/// The turn was cut while its coding agent waited on the user: the same approvals are asked
/// again, kept on disk until answered. Answered, the turn goes on if any was allowed, and the
/// same requests in it take the user's answers (they are not asked twice); all refused, it stays
/// cut. A message sent once they show answers them, as for the call that asked them
/// (`Approvals::take_message`); sent sooner it waits behind them in the queue; a stop, or a message
/// sent now, withdraws them (`withdraw`).
pub(crate) fn ask_again(inner: &Arc<Inner>, chat: &Arc<Chat>, asked: Vec<Approval>) {
    inner.waits.fly(&chat.id, &inner.saver);
    // One wait per request (one, most of the time), joined below.
    let waits: Vec<_> = asked
        .into_iter()
        .map(|approval| {
            let kept = Asked::new(inner, &chat.id, &approval);
            // Owned: the answer is kept with the request it is for.
            let (tool, what) = (approval.tool.clone(), approval.what.clone());
            let ask = inner
                .approvals
                .ask(&chat.id, None, approval, crate::coding::tell(inner));
            async move {
                let decision = ask.await;
                drop(kept);
                (tool, what, decision)
            }
        })
        .collect();
    // Shared with the task that waits for the answers, however long the user takes.
    let (task_inner, task_chat) = (Arc::clone(inner), Arc::clone(chat));
    // Held while the task is spawned: it takes its own handle out only once it is set.
    let mut st = chat.st.lock();
    let task = inner.rt.spawn(async move {
        let given = futures::future::join_all(waits).await;
        // Whoever takes the handle decides: a stop or a message sent now may have, first.
        if task_chat.st.lock().asking.take().is_none() {
            return;
        }
        let (inner, chat) = (&task_inner, &task_chat);
        inner.waits.waiting(&chat.id, &[], &inner.saver);
        inner.turn_state(&chat.id, TurnState::Idle);
        if given.iter().any(|(_, _, d)| d.allows()) {
            resume(inner, chat, given);
        } else {
            cut(inner, chat);
        }
        // What waited behind the answers: messages a crash left on their way (logged, waiting
        // for the turn), then the queue once no turn runs.
        kick(inner, chat);
        if !inner.at_work(&chat.id) {
            inner.release_queue(&chat.id);
        }
    });
    st.asking = Some(task.abort_handle());
    // At work while it waits on the user, as the call that asked was: every front end shows
    // the card with its stop, and what is typed meanwhile is queued. Told under the lock: a stop
    // that comes now says Idle after it, never before.
    inner.turn_state(&chat.id, TurnState::Running);
    drop(st);
}

/// The user stopped, or sent a message now, while the approvals of a cut turn were asked
/// again: they go, and the turn stays cut, said before what the user wrote. `by_message`: the
/// user's message answers those shown long enough (`Approvals::answer_by_message`), whose cards
/// stay as a calm line; the others, and all of them on a stop, go with no answer.
pub(crate) fn withdraw(inner: &Arc<Inner>, chat: &Arc<Chat>, by_message: bool) {
    let Some(asking) = chat.st.lock().asking.take() else {
        return;
    };
    // Taken first: the task that waits on the answers finds its handle gone and does nothing.
    if by_message {
        for (approval, decision) in inner.approvals.answer_by_message(&chat.id, true) {
            inner.emit(EngineEvent::Approved {
                // Copied into the event, which crosses to the interfaces.
                id: chat.id.clone(),
                approval,
                decision,
            });
        }
    }
    asking.abort();
    inner.waits.waiting(&chat.id, &[], &inner.saver);
    inner.turn_state(&chat.id, TurnState::Idle);
    cut(inner, chat);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_turn_resumes_three_times_in_five_minutes_at_most() {
        let now = 10 * WITHIN;
        let minute = 60 * 1000;
        // Two notes in the last minutes, among other messages: one more fits.
        let two = [(now, false), (now - minute, true), (now - 2 * minute, true)];
        assert!(may_resume(two.into_iter(), now));
        // A third: no more.
        let three = [
            (now, true),
            (now - minute, false),
            (now - 2 * minute, true),
            (now - 3 * minute, true),
        ];
        assert!(!may_resume(three.into_iter(), now));
        // The oldest of the three is past five minutes: one more fits.
        let old = [(now, true), (now - minute, true), (now - 6 * minute, true)];
        assert!(may_resume(old.into_iter(), now));
    }
}
