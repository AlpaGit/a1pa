//! A conversation's turns: calls while messages wait, one at a time; the stop; the wake-ups
//! that ask again on their own; the log of what calls write.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use alpaa_memory::NewMsg;
use tokio_util::sync::CancellationToken;

use super::call::{Next, call};
use super::send::to_draft;
use super::{Chat, ChatState, Recheck, TurnState, WakeFor};
use crate::limits::sleep_until;
use crate::rest::rest;
use crate::{EngineEvent, Failure, FailureKind, Inner};

/// How long entries a disk error kept back wait before they are logged again.
const RELOG: Duration = Duration::from_secs(5);

/// How often a turn waiting for a folder looks whether it is back: one look at the file system,
/// nothing started, so the turn goes on within this time of a drive plugged back in.
const FOLDER_LOOK: Duration = Duration::from_secs(2);

/// Starts the turns if messages wait and none runs. A wake-up armed meanwhile is void: the
/// turns ask now.
pub(crate) fn kick(inner: &Arc<Inner>, chat: &Arc<Chat>) {
    #[cfg(test)]
    {
        let gate = inner.subchats.kick_gate.lock().take();
        if let Some((paused, resume)) = gate {
            let _ = paused.send(());
            resume.recv_timeout(Duration::from_secs(20)).unwrap();
        }
    }
    // The durable end and the busy transition share this lock: no old wake can pass an end.
    let launch = inner.subchats.launching.lock();
    if inner.convs.lock().get(&chat.id).is_some_and(|m| m.ended) {
        return;
    }
    // A room starts no turn: the user's words logged there go to the members they name.
    if inner.is_room(&chat.id) {
        drop(launch);
        crate::rooms::kicked(inner, chat);
        return;
    }
    {
        let st = chat.st.lock();
        if st.busy || st.wait.is_empty() || inner.leaving() || st.asking.is_some() {
            return;
        }
    }
    // A report or wake-up can restart an idle child after its former slot was reused. Admission
    // and setting busy are one step, as a new child's admission and metadata creation are.
    let parent = inner.convs.lock().get(&chat.id).and_then(|m| {
        // Owned: admission takes the list's lock after this borrow is released.
        m.launched_by.clone()
    });
    if let Some(parent) = parent {
        let user = !chat.st.lock().outs.is_empty();
        if !user && let Err(why) = inner.admit_subagent_except(&parent, Some(&chat.id)) {
            let mut st = chat.st.lock();
            if !st.busy {
                // Reports remain whole for the user's next turn. No stale task is queued or
                // retried silently after a slot frees; a new start still answers its refusal.
                let wait = std::mem::take(&mut st.wait);
                st.carry.extend(wait);
                if let Some(wake) = st.wake.take() {
                    wake.cancel();
                }
                st.wake_for = WakeFor::Retry;
                inner.waits.waiting(&chat.id, &[], &inner.saver);
                tracing::trace!("automatic child continuation held: {why}");
                drop(st);
                // Owned: the track keeps a visible stop until the next admitted call.
                inner.subchats.failing.lock().insert(chat.id.to_string());
                // Owned: the report crosses the list's lock and reaches the parent by mail.
                let title = inner.convs.lock().get(&chat.id).map(|m| m.title.clone());
                if let Some(title) = title {
                    let text = crate::subchats::prompt::failed(
                        &title,
                        &chat.id,
                        crate::subchats::prompt::LIMIT_HELD,
                    );
                    drop(launch);
                    inner.post_mail(&parent, text);
                    inner.emit_conversations();
                }
            }
            return;
        }
    }
    let halt = {
        let mut st = chat.st.lock();
        // Letting the folder go: what waits is the next engine's to ask (`leave`).
        // Approvals of a cut turn asked again: the turn waits for their answers.
        if st.busy || st.wait.is_empty() || inner.leaving() || st.asking.is_some() {
            return;
        }
        st.busy = true;
        // A turn takes the goal's reviewer's place: its end reviews anew.
        let judged = st.judge.take().map(|(_, t)| t.cancel()).is_some();
        st.turn_from = st.wait.first().map(|r| r.0);
        st.declared = None;
        // A wake-up still armed for an outage: asked again as the same turn. After a limit or a
        // folder back, which may have taken hours, a new turn begins.
        let after_outage = st.wake.is_some() && st.wake_for == WakeFor::Retry;
        inner.begin_turn(&chat.id, st.wait.first().map(|r| r.0), after_outage);
        if let Some(wake) = st.wake.take() {
            wake.cancel();
        }
        st.wake_for = WakeFor::Retry;
        st.recheck = Recheck::None;
        st.refolded = false;
        // What it asks is kept for a crash to leave (`waits`).
        inner.waits.waiting(&chat.id, &st.wait, &inner.saver);
        let halt = CancellationToken::new();
        st.halt = Some(halt.clone());
        (halt, judged)
    };
    let (halt, judged) = halt;
    drop(launch);
    if judged {
        crate::goal::edit(inner, &chat.id, |g| g.checking = false);
    }
    // Where its repositories stand before its agent commits (`git_sync`).
    inner.sync_before_turn(&chat.id);
    let (inner, chat) = (inner.clone(), chat.clone());
    inner
        .clone()
        .rt
        .spawn(async move { turns(&inner, &chat, halt).await });
}

/// Calls while messages wait. Whether to go on is decided under the same lock that ends the
/// turns (`busy`), so a message coming at that moment is never left waiting: either this loop
/// sees it, or its `kick` finds the turns ended and starts new ones. Likewise a usage limit
/// lifted while the turn was ending (`recheck`): it looks again before it waits.
async fn turns(inner: &Arc<Inner>, chat: &Arc<Chat>, mut halt: CancellationToken) {
    loop {
        // What an earlier call failed with is not this one's (`subchats`).
        inner.subchats.calling(&chat.id);
        let next = call(inner, chat, &halt).await;
        let mut st = chat.st.lock();
        // A call that answered to its end with nothing left to do: the turn went well
        // (`plus::plan`). Taken: the next call says its own.
        let well = std::mem::take(&mut st.answered) && matches!(next, Next::Go);
        let halted = halt.is_cancelled();
        // A change told while the turn was ending: a limit lifted brings back what waits on a
        // limit; a connector repaired or the user's "Retry", whatever it waits on.
        let again = match std::mem::take(&mut st.recheck) {
            Recheck::All => matches!(next, Next::Park | Next::Wait { .. } | Next::Folder { .. }),
            Recheck::Repaired => matches!(next, Next::Park | Next::Wait { .. }),
            Recheck::Limits => matches!(next, Next::Wait { limit: true, .. }),
            Recheck::None => false,
        };
        // The folders changed meanwhile: a folder wait looks again in the new ones.
        let again =
            again || (std::mem::take(&mut st.refolded) && matches!(next, Next::Folder { .. }));
        if !halted && !inner.leaving() && (matches!(next, Next::Go) || again) && !st.wait.is_empty()
        {
            halt = CancellationToken::new();
            st.halt = Some(halt.clone());
            continue;
        }
        st.busy = false;
        // What follows the turn (its report, its reviewer, the goal's, the work lists) counted
        // in the same hold: no one reads it at rest between the two (`Following`).
        st.following += 1;
        st.inbox = None;
        st.halt = None;
        st.sent.clear();
        // Those a model got are given back no more.
        let ChatState { wait, outs, .. } = &mut *st;
        outs.retain(|(at, _)| wait.iter().any(|r| r.0 == *at));
        // A stop gives back to the draft what no model got; the engine letting the folder go
        // keeps it for the next one instead (`leave`).
        let leaving = inner.leaving();
        // A turn that ended on its own reports even while the engine leaves; a cut one, or one
        // that would have asked again, is the next engine's to finish.
        let reports =
            !leaving || (!halted && !matches!(next, Next::Wait { .. } | Next::Folder { .. }));
        let drafted = if halted && !leaving {
            std::mem::take(&mut st.wait)
        } else {
            Vec::new()
        };
        let state = match next {
            Next::Wait { why, until, limit } if !halted && !leaving => {
                wake_at(inner, chat, &mut st, until);
                st.wake_for = if limit {
                    WakeFor::Limit
                } else {
                    WakeFor::Retry
                };
                TurnState::Waiting {
                    why,
                    until: Some(until),
                    limit,
                    in_call: false,
                    folder: None,
                }
            }
            Next::Folder { why, folder } if !halted && !leaving => {
                // Allocated: the path its watch owns; the state keeps the words for the screens.
                wake_when_back(inner, chat, &mut st, PathBuf::from(&folder));
                st.wake_for = WakeFor::Folder;
                TurnState::Waiting {
                    why,
                    until: None,
                    limit: false,
                    in_call: false,
                    folder: Some(folder),
                }
            }
            _ => TurnState::Idle,
        };
        let done = state == TurnState::Idle;
        // Answers given before a restart were for this turn only: they go once it is over, not
        // while it waits to ask again (a limit, an outage).
        if done {
            inner.approvals.forget(&chat.id);
        }
        // A call the engine leaving cut stays cut, for the next engine to resume; else only
        // what still waits is kept (`waits`).
        if !(halted && leaving) {
            inner.waits.waiting(&chat.id, &st.wait, &inner.saver);
        }
        // Told under the lock: states reach the app in the order they happen.
        // Kept for the report of the turn (`subchats`): the state goes to the front ends.
        let (ended, from) = (state.clone(), st.turn_from);
        inner.turn_state(&chat.id, state);
        drop(st);
        // Let go once what follows the turn is done, whichever way it returns.
        let _following = super::Following(Arc::clone(chat));
        // Its report goes to the conversation that started it (`reports`).
        if reports {
            inner.turn_ended(chat, halted, &ended, from);
        }
        // A turn that ended sends the queue. A stop gave it back to the draft already; the app
        // closing keeps it queued, for next time.
        to_draft(inner, chat, drafted);
        log_entries(inner, chat, Vec::new());
        if done && !halted {
            // Where the turn ended, before the queue sends what waited behind it.
            let end = chat.mem.count();
            inner.release_queue(&chat.id);
            // In Plan, a reply that carried nothing out is the plan, offered to run once nothing
            // more goes after it.
            if well {
                inner.plan_turn_ended(&chat.id, &chat.mem, from, end);
            }
            // With the goal on and nothing more to send, its reviewer reads the turn.
            crate::goal::review_after(inner, chat);
            // A turn that did work: a1pa's own reviewer reads it (`review`).
            inner.review_after(chat, from, end);
        }
        // The findings of the reviews this turn read that it addressed, stopped or not: counted
        // for the Analytics (`review`).
        if done && !leaving {
            inner.count_addressed(chat, from);
            // A copy still under its drawn name: its branch named from the first message.
            inner.name_copy(&chat.id);
            // The TEMP markers its agent may have left or lifted, looked at again off the turns'
            // way (`unfinished`).
            let folders = inner.folders_of(&chat.id);
            inner.look_unfinished(&folders, false);
            // A commit its agent made: synced now that it is done (`git_sync`).
            inner.sync_after_turn(&chat.id, &folders);
        }
        // The work lists it holds items of: reviewed once done, led on (`worklists`), whichever
        // way the turn ended (an item marked done and then stopped is reviewed too); one it
        // works on goes to its review anyway when the turn ended well without marking it done.
        let ended_well = done && !halted && well;
        crate::worklists::foreman::turn_ended(inner, chat, from, ended_well);
        rest(inner, chat);
        return;
    }
}

/// Asks again at `until` (ms since the epoch, on the wall clock: a machine asleep across it asks
/// as soon as it wakes), on its own, unless a stop or a turn comes first.
fn wake_at(inner: &Arc<Inner>, chat: &Arc<Chat>, st: &mut ChatState, until: i64) {
    if let Some(old) = st.wake.take() {
        old.cancel();
    }
    let token = CancellationToken::new();
    st.wake = Some(token.clone());
    let (inner, chat) = (inner.clone(), chat.clone());
    inner.clone().rt.spawn(async move {
        tokio::select! {
            _ = sleep_until(until) => {}
            _ = token.cancelled() => return,
        }
        kick(&inner, &chat);
    });
}

/// Asks again once `folder` is back (a drive plugged in again, a network drive reconnected),
/// unless a stop or a turn comes first. Until then only the folder is looked at, every
/// `FOLDER_LOOK`, one look after the other (a network drive slow to answer never piles them up):
/// no call is prepared and no program started for a wait that may last days.
fn wake_when_back(inner: &Arc<Inner>, chat: &Arc<Chat>, st: &mut ChatState, folder: PathBuf) {
    if let Some(old) = st.wake.take() {
        old.cancel();
    }
    let token = CancellationToken::new();
    // Cloned: the state keeps the token a stop or a turn cancels, the task the one it watches.
    st.wake = Some(token.clone());
    // Shared with the task: the engine and the conversation, handles only.
    let (engine, chat) = (Arc::clone(inner), Arc::clone(chat));
    inner.rt.spawn(async move {
        loop {
            tokio::select! {
                _ = tokio::time::sleep(FOLDER_LOOK) => {}
                _ = token.cancelled() => return,
            }
            // A stop or a turn that comes during the look wins over it, and lets the engine and
            // the conversation go at once (a network drive may take its time to answer).
            let back = tokio::select! {
                m = tokio::fs::metadata(&folder) => m.is_ok_and(|m| m.is_dir()),
                _ = token.cancelled() => return,
            };
            if back {
                break;
            }
        }
        kick(&engine, &chat);
    });
}

/// Stops everything at once: the call running, the wake-up armed, the replay of a refusal, the
/// approvals of a cut turn asked again. What waits and no model got goes back to the draft (the
/// turn's own end does it if one runs).
pub(crate) fn stop(inner: &Arc<Inner>, chat: &Arc<Chat>) {
    inner.python.stop(&chat.id, &inner.rt);
    crate::resume::withdraw(inner, chat, false);
    // The goal pauses, never cleared; its reviewer stops.
    inner.goal_stopped(chat);
    let mut drafted = {
        let mut st = chat.st.lock();
        if let Some(halt) = &st.halt {
            halt.cancel();
        }
        if let Some(wake) = st.wake.take() {
            wake.cancel();
        }
        st.wake_for = WakeFor::Retry;
        st.anyway = false;
        st.refused.clear();
        // A command's output no model got stays in the journal: the next turn reads it in its
        // view (`bang`).
        st.carry.clear();
        // A turn running gives back what it did not hand on when it ends; one waiting is waiting
        // no more (`waits`).
        (!st.busy).then(|| {
            let drafted = std::mem::take(&mut st.wait);
            inner.waits.waiting(&chat.id, &[], &inner.saver);
            inner.turn_state(&chat.id, TurnState::Idle);
            drafted
        })
    };
    inner.queue_to_draft(&chat.id, drafted.as_mut());
    // The queue goes back to the draft now; what waited and no model got, in front of it.
    if let Some(drafted) = drafted {
        to_draft(inner, chat, drafted);
    }
}

/// Logs a call's entries, after any a disk error kept back, in order. If the log fails, they are
/// kept and logged again a moment later (or with the next ones); the failure is shown once.
pub(super) fn log_entries(inner: &Arc<Inner>, chat: &Arc<Chat>, new: Vec<NewMsg>) {
    let _order = chat.log.lock();
    let mut msgs = std::mem::take(&mut chat.st.lock().unlogged);
    if msgs.is_empty() && new.is_empty() {
        return;
    }
    let first_failure = msgs.is_empty();
    msgs.extend(new);
    match chat.mem.push(msgs.clone()) {
        Ok(roots) => inner.emit(EngineEvent::Logged {
            id: chat.id.clone(),
            roots,
        }),
        Err(e) => {
            tracing::error!(
                "conversation {}: {} entries not logged: {e}",
                chat.id,
                msgs.len()
            );
            let arm = {
                let mut st = chat.st.lock();
                st.unlogged = msgs;
                !std::mem::replace(&mut st.relog, true)
            };
            if arm {
                let (inner, chat) = (inner.clone(), chat.clone());
                inner.clone().rt.spawn(async move {
                    tokio::time::sleep(RELOG).await;
                    chat.st.lock().relog = false;
                    log_entries(&inner, &chat, Vec::new());
                });
            }
            if first_failure {
                inner.emit(EngineEvent::Failure {
                    id: chat.id.clone(),
                    failure: Failure {
                        kind: FailureKind::Disk,
                        text: e.to_string(),
                        connector: None,
                        folder: None,
                    },
                });
            }
        }
    }
}
