//! "Run the plan" (the same in every interface): once a turn in Plan mode has answered without
//! carrying anything out, the conversation offers to carry its plan out, in the mode it had
//! before Plan, with one message of the user's, journaled as such.
//!
//! What it needs lives with the conversation (`Meta::plan`), so every interface offers the same,
//! after a restart too: the mode Plan goes back to, written when the user turns Plan on, and the
//! reply that is the plan, written when such a turn ends. A conversation in Plan because the
//! settings' mode is Plan (its own mode none) gets one when such a turn ends, with no mode to go
//! back to: its plan runs supervised (the user's choice, 2026-11-11). Any other mode the agent
//! works in may be asked instead (the interfaces' menu). A conversation put in Plan by a1pa itself
//! (a reviewer, the other models of a message sent to several, a scheduled task's run) has none:
//! nothing to run.

use std::path::PathBuf;

use alpaa_core::{Kind, Mode};
use alpaa_memory::Memory;
use serde::{Deserialize, Serialize};

use crate::activity::{Act, act};
use crate::config::ConnectorKind;
use crate::conversations::{Meta, Out};
use crate::review::turn::Turn;
use crate::timing::Part;
use crate::{Engine, Inner};

/// Plan mode as the user turned it on (`Meta::plan`): the mode it goes back to (None: the
/// settings'), and the reply of a turn in Plan that is the plan (its last page), while it is the
/// conversation's last message. Written `[back, ready]`.
// Copy: two small values.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    from = "(Option<Mode>, Option<u64>)",
    into = "(Option<Mode>, Option<u64>)"
)]
pub struct PlanWait {
    pub back: Option<Mode>,
    pub ready: Option<u64>,
}

impl From<(Option<Mode>, Option<u64>)> for PlanWait {
    fn from((back, ready): (Option<Mode>, Option<u64>)) -> PlanWait {
        PlanWait { back, ready }
    }
}

impl From<PlanWait> for (Option<Mode>, Option<u64>) {
    fn from(p: PlanWait) -> (Option<Mode>, Option<u64>) {
        (p.back, p.ready)
    }
}

/// Whether a conversation shows "Run the plan": in Plan as the user turned it on (or as the
/// settings say, its own mode none: the engine writes its plan only then), no turn at work, and
/// its last message (of `count`) the plan a turn answered.
pub fn offered(meta: &Meta, at_work: bool, count: Option<u64>) -> bool {
    meta.mode.is_none_or(|m| m == Mode::Plan)
        && !at_work
        && meta
            .plan
            .and_then(|p| p.ready)
            .is_some_and(|r| count == Some(r + 1))
}

/// The mode Plan goes back to when it is turned off (None: the settings').
pub fn back(meta: &Meta) -> Option<Mode> {
    meta.plan.and_then(|p| p.back)
}

/// The mode a plan runs in: the one asked (`asked`, from the interfaces' menu), else the one the
/// conversation had before Plan (`before`, None: the settings'), never Plan itself (a settings'
/// mode of Plan runs supervised).
pub fn run_mode(asked: Option<Mode>, before: Option<Mode>, settings: Mode) -> Option<Mode> {
    if let Some(mode) = asked.filter(|m| *m != Mode::Plan) {
        return Some(mode);
    }
    match before.unwrap_or(settings) {
        Mode::Plan => Some(Mode::Supervised),
        _ => before,
    }
}

/// The mode a plan of `meta` runs in when none is asked, as the interfaces show it: the mode
/// before Plan, else the settings' (`settings`), supervised for Plan.
pub fn runs_in(meta: &Meta, settings: Mode) -> Mode {
    run_mode(None, back(meta), settings).unwrap_or(settings)
}

/// The plan's record once the mode changes from `was` to `now`: kept while it stays in Plan,
/// made when Plan comes on (with the mode it goes back to), gone when Plan goes. A record with no
/// mode of the conversation's own (`was` none) is one the settings' Plan made: Plan chosen over
/// it stays the same Plan, and keeps it. The interfaces follow it on their copy of the list,
/// before the engine tells it.
pub fn on_mode(plan: Option<PlanWait>, was: Option<Mode>, now: Option<Mode>) -> Option<PlanWait> {
    match (was == Some(Mode::Plan), now == Some(Mode::Plan)) {
        (true, true) => plan,
        (false, true) if was.is_none() && plan.is_some() => plan,
        (false, true) => Some(PlanWait {
            back: was,
            ready: None,
        }),
        _ => None,
    }
}

/// What a turn in Plan did, read in its calls, each gone through (one refused or failed did
/// nothing).
#[derive(Debug, PartialEq)]
enum Did {
    /// It read and proposed: its reply is the plan.
    Planned,
    /// It left its plan mode with the user's leave (Claude Code's `ExitPlanMode`), and carried
    /// the plan out within the turn.
    Exited,
    /// It changed a file (other than the plan its CLI keeps in a folder of its own) or ran a
    /// command that does more than read: there is no plan left to run.
    Worked,
}

fn did(turn: &Turn, plans: &[PathBuf]) -> Did {
    let mut did = Did::Planned;
    for (call, result) in &turn.calls {
        if !result.as_deref().is_none_or(crate::changes::went_through) {
            continue;
        }
        match act(call) {
            Act::Other(name) if name == "ExitPlanMode" => return Did::Exited,
            Act::Change(files) if files.iter().any(|f| !within(f, plans)) => did = Did::Worked,
            Act::Command(line) if crate::timing::command::part(&line) != Part::Read => {
                did = Did::Worked
            }
            _ => {}
        }
    }
    did
}

/// Whether `path` (as a call names it) lies in one of `dirs`: letters in any case and either
/// slash on Windows, as written elsewhere. A relative path lies in none.
fn within(path: &str, dirs: &[PathBuf]) -> bool {
    // Allocated: each path in one form, a few per turn in Plan.
    let norm = |s: &str| {
        let s = s.replace('\\', "/");
        let s = s.trim_end_matches('/');
        if cfg!(windows) {
            s.to_lowercase()
        } else {
            s.to_string()
        }
    };
    let p = norm(path);
    dirs.iter().any(|d| {
        let d = norm(&d.to_string_lossy());
        p.strip_prefix(&d).is_some_and(|rest| rest.starts_with('/'))
    })
}

/// The first page of the message whose last page is `last`.
fn first_page(mem: &Memory, last: u64) -> u64 {
    let mut first = last;
    while first > 0 && mem.message(first - 1).is_some_and(|r| r.more) {
        first -= 1;
    }
    first
}

impl Inner {
    /// The folders where the CLI of conversation `id` keeps the plans it writes in its plan
    /// mode: Claude Code's, in its account's folder.
    fn plans_of(&self, id: &str) -> Vec<PathBuf> {
        let Some(pick) = self.pick_of(id) else {
            return Vec::new();
        };
        let config = self.config.read();
        match config.connector(&pick.connector) {
            // Allocated: one path, once per turn in Plan.
            Some(c) if c.kind == ConnectorKind::AnthropicAccount => {
                vec![crate::connect::account_dir(c, &self.paths).join("plans")]
            }
            _ => Vec::new(),
        }
    }

    /// A turn of conversation `id` ended well (`from..end`), what it queued sent already: in Plan
    /// as the user turned it on, a last reply of its agent's after a turn that carried nothing
    /// out is the plan; a turn that left its plan mode with the user's leave carried it out, and
    /// the conversation goes back to the mode before Plan.
    pub(crate) fn plan_turn_ended(
        self: &std::sync::Arc<Self>,
        id: &str,
        mem: &Memory,
        from: Option<u64>,
        end: u64,
    ) {
        // A turn that began before Plan came on did not run in Plan.
        let late = self.plan_late.lock().remove(id);
        let settings = self.config.read().default_mode;
        let by_settings = settings == Mode::Plan && self.plans_here(id);
        let record = match self.convs.lock().get(id) {
            Some(m) if m.mode == Some(Mode::Plan) => m.plan.map(|p| (p, false)),
            // In Plan as the settings say: a record of its own, with no mode to go back to.
            Some(m) if m.mode.is_none() && by_settings => Some((
                m.plan.unwrap_or(PlanWait {
                    back: None,
                    ready: None,
                }),
                true,
            )),
            _ => None,
        };
        let Some((record, settings_made)) = record else {
            return;
        };
        // Something already goes after the reply (the queue, answers to questions): it is not
        // the conversation's last message; nothing is offered to vanish a moment later.
        if late || self.at_work(id) {
            return;
        }
        // The turn's calls and results, read once as it ends (a turn in Plan reads and proposes:
        // a few dozen calls at most).
        let turn = from.and_then(|from| crate::review::turn::read_turn(mem, from, end, |_| false));
        let did = turn
            .as_ref()
            .map_or(Did::Worked, |t| did(t, &self.plans_of(id)));
        let ready = match did {
            Did::Exited => {
                self.put_mode(id, run_mode(None, record.back, settings));
                return;
            }
            Did::Worked => None,
            Did::Planned => end
                .checked_sub(1)
                .filter(|&i| mem.message(i).is_some_and(|r| r.kind == Kind::Agent)),
        };
        // The settings' Plan keeps a record only for a plan: none written for nothing to run.
        let next = match (settings_made, ready) {
            (true, None) => None,
            _ => Some(PlanWait {
                back: record.back,
                ready,
            }),
        };
        let kept = self.convs.lock().get(id).and_then(|m| m.plan);
        if kept == next {
            return;
        }
        self.convs.lock().update(id, |m| m.plan = next);
        self.emit_conversations();
    }

    /// Whether conversation `id` works in Plan when the settings say Plan: on a
    /// coding agent that works in Plan with its model (an API's turns never plan).
    /// One a1pa runs for itself (a sub-conversation, a reviewer, a scheduled run) has no plan to
    /// offer: its work goes back to who launched it.
    fn plans_here(&self, id: &str) -> bool {
        if self.python_only(id) {
            return false;
        }
        let Some(pick) = self.pick_of(id) else {
            return false;
        };
        let users = self.convs.lock().get(id).is_some_and(|m| {
            m.room.is_none() && m.launched_by.is_none() && !m.reviewer && m.run.is_none()
        });
        users
            && self
                .provider(&pick.connector)
                .is_some_and(|p| p.modes(&pick.model).contains(&Mode::Plan))
    }

    /// The settings' mode is now `settings`. Plan: a turn of a conversation that follows it,
    /// at work now, began before Plan and is no plan. Another: the plans of the conversations
    /// that followed it in Plan go (nothing to run in a mode they are no longer in).
    pub(crate) fn plans_follow_settings(self: &std::sync::Arc<Self>, settings: Mode) {
        if settings == Mode::Plan {
            // Allocated: the ids of those that follow the settings, once per change of them.
            let following: Vec<String> = self
                .convs
                .lock()
                .list()
                .into_iter()
                .filter(|m| m.mode.is_none())
                .map(|m| m.id)
                .collect();
            // Allocated: those at work among them, a few.
            let at_work: Vec<String> = following
                .into_iter()
                .filter(|id| self.at_work(id))
                .collect();
            self.plan_late.lock().extend(at_work);
            return;
        }
        let changed = {
            let mut convs = self.convs.lock();
            // Allocated: every meta copied by the list, then the ids of those that followed the
            // settings in Plan, a few; once per change of the settings' mode.
            let ids: Vec<String> = convs
                .list()
                .into_iter()
                .filter(|m| m.mode.is_none() && m.plan.is_some())
                .map(|m| m.id)
                .collect();
            for id in &ids {
                convs.update(id, |m| m.plan = None);
            }
            !ids.is_empty()
        };
        if changed {
            self.emit_conversations();
        }
    }
}

impl Engine {
    /// Carries out the plan of conversation `id`: in `mode` when one is asked (the interfaces'
    /// menu), else the mode before Plan (supervised when Plan is the settings'), then the message
    /// that asks for it, the user's, in `words` (the interface's own, `plan_run_message`: its
    /// `{id}` names the plan's message, which the model may zoom into). The draft stays as it is
    /// (the message was never typed there). Checked and taken in one hold of the list: a second
    /// gesture, here or in another interface, finds nothing to run.
    pub fn run_plan(&self, id: &str, words: &str, mode: Option<Mode>) -> bool {
        let Some(chat) = self.snapshot(id) else {
            return false;
        };
        let at_work = self.inner.at_work(id);
        let back = {
            let mut convs = self.inner.convs.lock();
            let Some(meta) = convs.get(id) else {
                return false;
            };
            if !offered(meta, at_work, Some(chat.count)) {
                return false;
            }
            let back = back(meta);
            convs.update(id, |m| {
                if let Some(p) = m.plan.as_mut() {
                    p.ready = None;
                }
            });
            back
        };
        let settings = self.inner.config.read().default_mode;
        self.inner.put_mode(id, run_mode(mode, back, settings));
        self.inner.subchats.unhold(id);
        self.inner.run_taken(id);
        // The plan's message by its first page, what `zoom(id, 1)` opens whole: read in the
        // conversation's memory, opened for it if it is not (the message goes there anyway).
        let inner = std::sync::Arc::clone(&self.inner);
        // Owned: past the call, into the task.
        let (id, words, last) = (id.to_string(), words.to_string(), chat.count - 1);
        self.inner.rt.spawn(async move {
            let first = match inner.chat(&id).await {
                Some(c) => first_page(&c.mem, last),
                None => last,
            };
            // Owned: the message, the user's.
            let out = Out::text(words.replace("{id}", &first.to_string()));
            inner.send_or_queue(&id, out, None, Vec::new(), Vec::new());
        });
        true
    }
}

#[cfg(test)]
mod tests;
