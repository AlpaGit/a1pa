//! A conversation's goal: an objective that keeps its agent working across turns until a
//! reviewer confirms it is met. The engine runs the same loop for all connectors.
//!
//! - Set by the user (`/goal`, the palette, the panel; logged as the user's `/goal …`), or by the
//!   agent at the user's request, through the `goal` tool (`prompt::spec`).
//! - Each turn reads it in the block after the view, never in the system prompt
//!   (`prompt::block`).
//! - When a turn ends with the goal on, a fresh reviewer with no tool reads the chat and decides
//!   (`judge`): met, not yet (a report `[Goal] Not met yet: …` is logged, kind `work`, and starts
//!   the next turn), blocked, or paused.
//! - Nothing caps it but the user: Stop pauses it, the reviewer ends it, and a limit the user may
//!   set (rounds or minutes) pauses it, never told to the agent. Limits, outages and restarts
//!   resume on their own; no error clears it.
//!
//! It lives in the conversation's meta (`Meta::goal`, absent while there is none): every front
//! end reads it from the list.

mod judge;
pub mod prompt;
pub mod said;

use std::sync::Arc;

use alpaa_core::Kind;
use alpaa_memory::NewMsg;
use serde::{Deserialize, Serialize};

use crate::chat::Chat;
use crate::conversations::{Out, now_ms};
use crate::drafts::Writer;
use crate::{Engine, Inner};

pub(crate) use judge::{Said, review_after};

/// How long a met goal stays in the meta, for the front ends to say so, before it goes.
const MET_SHOWN_MS: u64 = 6_000;

/// A conversation's goal, as its meta keeps it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Goal {
    /// Names this goal (when it was set, ms since the epoch): a late verdict on an older one
    /// never touches a newer one.
    pub id: i64,
    pub by: By,
    pub text: String,
    pub state: GoalState,
    /// The rounds the reviewer asked for since it was set.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub round: u32,
    /// When its state last changed (ms): a met goal is said a few seconds after.
    pub at: i64,
    /// The reviewer reads the chat now.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub checking: bool,
    /// The reviewer's last reason, and the next step it gave (shown to the user).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub why: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next: Option<String>,
    /// The user's own limit, if any (none by default).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<Limit>,
    /// Where that limit counts from: the round and the time it was set or resumed (None without
    /// a limit).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<(u32, i64)>,
    /// Paused by the user's limit (said so), not by the user.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub limited: bool,
}

fn is_zero(n: &u32) -> bool {
    *n == 0
}

/// Who set the goal's text. Copied: a tag.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum By {
    User,
    Agent,
}

/// Where a goal stands. Copied: a tag.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum GoalState {
    On,
    Paused,
    Blocked,
    Done,
}

/// The user's limit: the goal pauses after so many rounds, or so many minutes. Copied: two
/// numbers.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Limit {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rounds: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub minutes: Option<u32>,
}

impl Goal {
    fn new(text: String, by: By) -> Goal {
        let now = now_ms();
        Goal {
            id: now,
            by,
            text,
            state: GoalState::On,
            round: 0,
            at: now,
            checking: false,
            why: None,
            next: None,
            limit: None,
            from: None,
            limited: false,
        }
    }

    /// Whether the user's limit is reached at `now`.
    pub fn limit_reached(&self, now: i64) -> bool {
        let Some(l) = self.limit else {
            return false;
        };
        let from = self.from.unwrap_or((0, self.id));
        let rounds = l
            .rounds
            .is_some_and(|r| self.round.saturating_sub(from.0) >= r);
        let minutes = l
            .minutes
            .is_some_and(|m| now.saturating_sub(from.1) >= i64::from(m) * 60_000);
        rounds || minutes
    }
}

/// Whether a conversation's goal waits for the user: blocked, the agent needs their answer. The
/// list counts it with the conversations that wait (never snoozed or put away out of sight),
/// in every interface.
pub fn waits_for_user(goal: Option<&Goal>) -> bool {
    goal.is_some_and(|g| g.state == GoalState::Blocked)
}

/// Whether `new` is a goal the agent set in place of the user's `old` one (not met): the front
/// ends offer the user's back (Undo).
pub fn replaced_by_agent(old: &Goal, new: &Goal) -> bool {
    new.id != old.id && new.by == By::Agent && old.by == By::User && old.state != GoalState::Done
}

/// What words after `/goal` ask: the panel, a state, or a new objective.
#[derive(Debug, PartialEq, Eq)]
pub enum Asked<'a> {
    /// `/goal` alone: the front end opens its panel.
    Panel,
    Pause,
    Resume,
    Clear,
    /// `/goal edit`: the objective back in the field, to change it.
    Edit,
    Set(&'a str),
}

/// What `/goal <words>` asks, in either language.
pub fn asked(words: &str) -> Asked<'_> {
    let w = words.trim();
    match crate::search::fold(w).as_str() {
        "" => Asked::Panel,
        "pause" => Asked::Pause,
        "resume" | "reprendre" => Asked::Resume,
        "clear" | "effacer" => Asked::Clear,
        "edit" | "modifier" => Asked::Edit,
        _ => Asked::Set(w),
    }
}

impl Engine {
    /// `/goal <words>` from front end `w` (the palette's and the panel's gestures say the same):
    /// sets the objective (logged as the user's `/goal …`, given to the turn at work if one
    /// runs), pauses, resumes or clears it. The panel and the field are the front end's own.
    /// `from`: a client's call; sent again to the next host, it acts once.
    pub(crate) fn goal_as(&self, w: Writer, id: &str, words: &str, from: Option<(u64, u64)>) {
        let inner = &self.inner;
        if from.is_some_and(|f| inner.reached(id, f)) {
            tracing::info!("conversation {id}: a goal command sent again had already reached it");
            return;
        }
        match asked(words) {
            Asked::Panel | Asked::Edit => {}
            Asked::Set(text) => {
                // Owned: the meta keeps the objective.
                set(inner, id, Some(Goal::new(text.to_string(), By::User)));
                // Allocated: the user's words as they go to the journal.
                let out = Out::text(format!("/goal {text}"));
                // To the turn at work if one runs (its block holds the old goal), else at once.
                self.send_now_as(w, id, out, from);
            }
            Asked::Pause => pause(inner, id, false),
            Asked::Resume => resume(inner, id),
            Asked::Clear => {
                if inner.goal_of(id).is_some() {
                    set(inner, id, None);
                    log_user(inner, id, "/goal clear");
                }
            }
        }
    }

    /// `/goal <words>`, as the window types it.
    pub fn goal(&self, id: &str, words: String) {
        self.goal_as(crate::drafts::LOCAL, id, &words, None);
    }

    /// Puts back a goal as it was (Undo after a clear or a replace); None clears it. Nothing is
    /// logged: the undo takes back the gesture, not the words.
    pub fn goal_restore(&self, id: &str, goal: Option<Goal>) {
        let inner = &self.inner;
        let was_on = goal.as_ref().is_some_and(|g| g.state == GoalState::On);
        set(
            inner,
            id,
            goal.map(|g| Goal {
                checking: false,
                ..g
            }),
        );
        if was_on {
            // An active goal comes back to work, as it would after a restart.
            spawn_review(inner, id);
        }
    }

    /// The user's limit on the goal (None: none). Counted from now.
    pub fn goal_limit(&self, id: &str, limit: Option<Limit>) {
        let now = now_ms();
        edit(&self.inner, id, |g| {
            g.limit = limit.filter(|l| l.rounds.is_some() || l.minutes.is_some());
            g.from = g.limit.map(|_| (g.round, now));
        });
    }
}

impl Inner {
    /// Conversation `id`'s goal, if it has one.
    pub(crate) fn goal_of(&self, id: &str) -> Option<Goal> {
        // Cloned: the goal leaves the list's lock (an objective, a few hundred bytes).
        self.convs.lock().get(id).and_then(|m| m.goal.clone())
    }

    /// What the turn about to run reads of the goal, after the view; `tool`: its model can call
    /// `goal`. None: no goal to tell.
    pub(crate) fn goal_block(&self, id: &str, tool: bool) -> Option<String> {
        let convs = self.convs.lock();
        prompt::block(convs.get(id)?.goal.as_ref()?, tool)
    }

    /// The user wrote: a blocked goal is back at work (their message may give what was missing);
    /// a met one is gone. Read and changed in one hold of the list.
    pub(crate) fn goal_user_wrote(&self, id: &str) {
        let changed = {
            let mut convs = self.convs.lock();
            let state = convs.get(id).and_then(|m| m.goal.as_ref()).map(|g| g.state);
            match state {
                Some(GoalState::Blocked) => {
                    convs.update(id, |m| {
                        if let Some(g) = m.goal.as_mut() {
                            g.state = GoalState::On;
                            g.at = now_ms();
                        }
                    });
                    true
                }
                Some(GoalState::Done) => {
                    convs.update(id, |m| m.goal = None);
                    true
                }
                _ => false,
            }
        };
        if changed {
            self.emit_conversations();
        }
    }

    /// A stop: the goal pauses (never cleared), and its reviewer stops.
    pub(crate) fn goal_stopped(&self, chat: &Chat) {
        judge::cancel(chat);
        if self
            .goal_of(&chat.id)
            .is_some_and(|g| g.state == GoalState::On)
        {
            pause(self, &chat.id, false);
        } else {
            edit(self, &chat.id, |g| g.checking = false);
        }
    }

    /// The engine lets the folder go (`leave`): the reviewer stops; its verdict would act on a
    /// conversation the next engine holds, which reviews again when it opens it. The same while the
    /// work is held for a move (`moving`).
    pub(crate) fn goal_leave(&self, chat: &Chat) {
        judge::cancel(chat);
    }

    /// The `goal` tool, called by conversation `id`'s agent: what it answers.
    pub(crate) fn goal_tool(&self, id: &str, input: &serde_json::Value) -> String {
        // Cloned: the repair owns what it mends (a call's few fields).
        let input = alpaa_core::repair_input(input.clone(), &prompt::spec().schema);
        let field = |k: &str| {
            input
                .get(k)
                .and_then(serde_json::Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
        };
        if let Some(objective) = field("objective") {
            // Owned: the meta keeps the objective.
            set(self, id, Some(Goal::new(objective.to_string(), By::Agent)));
            return prompt::SET.into();
        }
        let Some(status) = field("status") else {
            return prompt::HOW.into();
        };
        let Some(goal) = self.goal_of(id) else {
            return prompt::NONE.into();
        };
        // Owned: the reason outlives the input, kept for the reviewer's fallback.
        let reason = field("reason").map(str::to_string);
        match status {
            "paused" => {
                pause(self, id, false);
                prompt::PAUSED.into()
            }
            "complete" | "blocked" => {
                let declared = if status == "complete" {
                    judge::Said::Complete
                } else {
                    judge::Said::Blocked(reason.unwrap_or_default())
                };
                if let Some(chat) = self.chats.lock().get(id) {
                    chat.st.lock().declared = Some((goal.id, declared));
                }
                prompt::NOTED.into()
            }
            _ => prompt::HOW.into(),
        }
    }
}

/// Sets conversation `id`'s goal (None clears it), in place of any (no confirmation: the front
/// ends offer Undo); its reviewer, if one ran, stops.
fn set(inner: &Inner, id: &str, goal: Option<Goal>) {
    if let Some(chat) = inner.chats.lock().get(id) {
        judge::cancel(chat);
    }
    inner.convs.lock().update(id, |m| m.goal = goal);
    inner.emit_conversations();
}

/// Changes the goal in place, if there is one and `f` alters it, then tells the front ends.
pub(crate) fn edit(inner: &Inner, id: &str, f: impl FnOnce(&mut Goal)) {
    let changed = {
        let mut convs = inner.convs.lock();
        let next = convs.get(id).and_then(|m| m.goal.as_ref()).and_then(|old| {
            // Cloned: one small Goal so a no-op edit skips both disk persistence and full-list emit.
            let mut next = old.clone();
            f(&mut next);
            (next != *old).then_some(next)
        });
        match next {
            Some(next) => {
                convs.update(id, |m| m.goal = Some(next));
                true
            }
            None => false,
        }
    };
    if changed {
        inner.emit_conversations();
    }
}

/// Pauses an active or blocked goal; `limited`: the user's limit did it.
fn pause(inner: &Inner, id: &str, limited: bool) {
    if let Some(chat) = inner.chats.lock().get(id) {
        judge::cancel(chat);
    }
    // Its turns from now on are reviewed each as they end: the work its rounds did so far is
    // not read again when it is met.
    inner.goal_work.lock().remove(id);
    edit(inner, id, |g| {
        if matches!(g.state, GoalState::On | GoalState::Blocked) {
            g.state = GoalState::Paused;
            g.at = now_ms();
            g.limited = limited;
        }
        g.checking = false;
    });
}

/// Resumes a paused or blocked goal at once: a report says so and starts the turn, whose end the
/// reviewer reads. The user's limit counts anew. Checked and changed in one hold of the list: two
/// front ends resuming at once relaunch once.
fn resume(inner: &Arc<Inner>, id: &str) {
    let now = now_ms();
    let resumed = {
        let mut convs = inner.convs.lock();
        let paused = convs
            .get(id)
            .and_then(|m| m.goal.as_ref())
            .is_some_and(|g| matches!(g.state, GoalState::Paused | GoalState::Blocked));
        if paused {
            convs.update(id, |m| {
                if let Some(g) = m.goal.as_mut() {
                    g.state = GoalState::On;
                    g.at = now;
                    g.limited = false;
                    g.from = g.limit.map(|_| (g.round, now));
                }
            });
        }
        paused
    };
    if !resumed {
        return;
    }
    inner.emit_conversations();
    // Shared with the task that opens the conversation; the id copied for it.
    let (shared, id) = (Arc::clone(inner), id.to_string());
    inner.rt.spawn(async move {
        if let Some(chat) = shared.chat(&id).await {
            relaunch(&shared, &chat, prompt::RESUMED.to_string());
        }
    });
}

/// How long a relaunch the disk refused waits before its review is asked again.
const RELOG: std::time::Duration = std::time::Duration::from_secs(20);

/// Logs a report of the goal's reviewer (`work`) and makes it the next turn's message: it goes
/// after anything waiting, and a stop never gives it to the draft (not the user's words,
/// `chat::send::to_draft`). Not while the engine lets the folder go. A disk error asks the
/// review again a moment later.
pub(crate) fn relaunch(inner: &Arc<Inner>, chat: &Arc<Chat>, text: String) {
    if inner.leaving() {
        return;
    }
    let Some(range) = log(inner, chat, Kind::Work, text) else {
        edit(inner, &chat.id, |g| g.checking = false);
        // Shared with the task that tries again; the chat too.
        let (shared, chat) = (Arc::clone(inner), Arc::clone(chat));
        inner.rt.spawn(async move {
            tokio::time::sleep(RELOG).await;
            review_after(&shared, &chat);
        });
        return;
    };
    chat.st.lock().wait.push(range);
    crate::chat::kick(inner, chat);
}

/// Logs one entry outside any turn, in order with what calls log (`Chat::logged`); its pages,
/// if it was logged.
fn log(inner: &Inner, chat: &Chat, kind: Kind, text: String) -> Option<(u64, u64)> {
    match chat.logged(|mem| mem.push(vec![NewMsg::new(kind, text)])) {
        Ok(roots) => {
            let first = roots.first()?.i;
            let end = roots.last().map_or(first, |r| r.i + 1);
            inner.emit(crate::EngineEvent::Logged {
                // Owned: the event outlives the chat's borrow.
                id: chat.id.clone(),
                roots,
            });
            Some((first, end))
        }
        Err(e) => {
            tracing::warn!(
                "conversation {}: a goal's entry was not logged: {e}",
                chat.id
            );
            None
        }
    }
}

/// Logs the user's goal command that starts no turn (`/goal clear`).
fn log_user(inner: &Arc<Inner>, id: &str, text: &'static str) {
    // Shared with the task that opens the conversation; the id copied for it.
    let (shared, id) = (Arc::clone(inner), id.to_string());
    inner.rt.spawn(async move {
        if let Some(chat) = shared.chat(&id).await {
            // Allocated: the entry owns its words.
            log(&shared, &chat, Kind::User, text.to_string());
        }
    });
}

/// A met goal is said a few seconds, then goes from the meta (the journal keeps its story).
fn forget_met(inner: &Arc<Inner>, id: &str, goal: i64) {
    // Shared with the task that waits; the id copied for it.
    let (shared, id) = (Arc::clone(inner), id.to_string());
    inner.rt.spawn(async move {
        tokio::time::sleep(std::time::Duration::from_millis(MET_SHOWN_MS)).await;
        let met = shared
            .goal_of(&id)
            .is_some_and(|g| g.id == goal && g.state == GoalState::Done);
        if met {
            set(&shared, &id, None);
        }
    });
}

/// After an undo or a change of mode: an active goal is reviewed again (unless a turn runs,
/// whose end does it).
pub(crate) fn spawn_review(inner: &Arc<Inner>, id: &str) {
    // Shared with the task that opens the conversation; the id copied for it.
    let (shared, id) = (Arc::clone(inner), id.to_string());
    inner.rt.spawn(async move {
        if let Some(chat) = shared.chat(&id).await {
            review_after(&shared, &chat);
        }
    });
}

#[cfg(test)]
mod tests;
