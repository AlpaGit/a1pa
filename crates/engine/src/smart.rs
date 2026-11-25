//! Smart-Compact (docs/MEMORY.md §9 bis): a1pa's summaries, off by default, on by a setting
//! (`Config::smart_compact`) but on a GPT model (`suits`), or by the conversation's own choice,
//! which wins.
//!
//! On, nothing changes: the memory's summaries and views, a fresh call each turn. Off, the
//! conversation's agent manages its own context (`native`): its own session, resumed each turn
//! and compacting itself, or the chat replayed as messages to an API. The journal keeps
//! everything in both. Where it went on or off is kept with the conversation (`Smart::turned`)
//! and said in a quiet line of the thread, as a change of model is; back on, the summaries it
//! left out build in the background, and no turn waits for them.

use std::sync::Arc;

use alpaa_memory::Summaries;
use serde::{Deserialize, Serialize};

use alpaa_core::Pick;

use crate::config::Config;
use crate::conversations::Meta;
use crate::{Engine, Inner};

/// A conversation's Smart-Compact: its own choice, where it changed, its agent's session. Not
/// written while it holds nothing (a conversation that follows the settings and never changed).
// Clone: a part of `Meta`, which the list hands to every front end.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Smart {
    /// The conversation's choice; None: as the settings say.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on: Option<bool>,
    /// Where it went on or off, in order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub turned: Vec<Turned>,
    /// The agent's own session while it is off (`native`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session: Option<Session>,
}

impl Smart {
    pub fn is_empty(&self) -> bool {
        *self == Smart::default()
    }

    /// Whether it was on when it last changed (on if it never did).
    pub fn last_on(&self) -> bool {
        self.turned.last().is_none_or(|t| t.on)
    }
}

/// Smart-Compact went on or off before message `at` (the messages logged then). Written as
/// `[at, on]`: a dozen bytes, only where it changed.
// Clone, Copy: two numbers.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "(u64, bool)", into = "(u64, bool)")]
pub struct Turned {
    pub at: u64,
    pub on: bool,
}

impl From<(u64, bool)> for Turned {
    fn from((at, on): (u64, bool)) -> Turned {
        Turned { at, on }
    }
}

impl From<Turned> for (u64, bool) {
    fn from(t: Turned) -> (u64, bool) {
        (t.at, t.on)
    }
}

/// The agent's own session a conversation goes on with while Smart-Compact is off: the
/// connector it lives in, its id, the messages it holds (`upto`: the count when its last call
/// ended), and the folder it works in (a CLI keeps its sessions by folder; empty: a chat's).
/// Written as `[connector, id, upto, folder]`, about 80 bytes: what resuming it takes.
// Clone: a part of `Meta`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    from = "(String, String, u64, String)",
    into = "(String, String, u64, String)"
)]
pub struct Session {
    pub connector: String,
    pub id: String,
    pub upto: u64,
    pub folder: String,
}

impl From<(String, String, u64, String)> for Session {
    fn from((connector, id, upto, folder): (String, String, u64, String)) -> Session {
        Session {
            connector,
            id,
            upto,
            folder,
        }
    }
}

impl From<Session> for (String, String, u64, String) {
    fn from(s: Session) -> (String, String, u64, String) {
        (s.connector, s.id, s.upto, s.folder)
    }
}

/// The choice a conversation keeps when the user flips Smart-Compact from `on`, `follows` being
/// what it would be following the settings (`Defaults::on_for`): its own choice, or none when it
/// lands there (it follows them from then on). Every interface flips it so.
pub fn flipped(on: bool, follows: bool) -> Option<bool> {
    let next = !on;
    (next != follows).then_some(next)
}

/// Where the thread says each change, as both interfaces place it: the user's message it goes
/// before, and whether it went on. `next_user(at)` finds the user's first message at or after
/// `at` among those loaded (from `from` on). None before what is loaded, none with no message
/// after it yet, and two that fall before one message undo each other (they alternate).
pub fn placed(
    turned: &[Turned],
    from: u64,
    next_user: impl Fn(u64) -> Option<u64>,
) -> Vec<(u64, bool)> {
    // Allocated: a handful of lines at most, one per change shown.
    let mut out: Vec<(u64, bool)> = Vec::new();
    for t in shown(turned).into_iter().filter(|t| t.at >= from) {
        let Some(next) = next_user(t.at) else {
            continue;
        };
        match out.last() {
            Some(&(at, _)) if at == next => {
                out.pop();
            }
            _ => out.push((next, t.on)),
        }
    }
    out
}

/// The changes the thread says, in order, each in a quiet line before the message sent next:
/// one per place (where several fell before one message, what they came to), none that ends as
/// it was, none before the first message (a conversation that started off has nothing to tell
/// apart). `placed` finds where.
pub fn shown(turned: &[Turned]) -> Vec<Turned> {
    // Allocated: a handful of changes, each with the state before it.
    let mut out: Vec<(Turned, bool)> = Vec::new();
    let mut was = true;
    for &t in turned {
        let before = was;
        was = t.on;
        match out.last_mut() {
            Some((last, _)) if last.at == t.at => last.on = t.on,
            _ => out.push((t, before)),
        }
    }
    out.into_iter()
        .filter(|(t, before)| t.at > 0 && t.on != *before)
        .map(|(t, _)| t)
        .collect()
}

/// Whether Smart-Compact is on by default for `model`, the settings' switch on: not for a GPT
/// model (`gpt-…`, also behind a provider's prefix such as `openai/gpt-…`), which works poorly
/// with a view of summaries and manages its own context better (the user's choice of
/// 2026-11-19). Told by the model's own name, so a key's, a server's or an agent's GPT model
/// follows it too.
pub fn suits(model: &str) -> bool {
    let name = model.rsplit_once('/').map_or(model, |(_, name)| name);
    !name
        .get(..4)
        .is_some_and(|start| start.eq_ignore_ascii_case("gpt-"))
}

/// Where a conversation's Smart-Compact comes from, as the interfaces say it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    /// The conversation's own choice (or its single Python tool, which always summarizes).
    Own,
    /// The settings' switch.
    Settings,
    /// The settings' switch is on, but the model it runs on manages its own context (`suits`).
    Model,
}

/// What the settings say of Smart-Compact for a conversation that follows them: their switch,
/// and whether it suits the model of their pick (what a conversation without its own runs on).
/// Two booleans, so the settings' lock is not held while the conversations' is taken.
// Clone, Copy: two booleans.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Defaults {
    pub global: bool,
    pub default_suits: bool,
}

impl Defaults {
    /// The settings' switch `global` and their pick `default`.
    pub fn new(global: bool, default: Option<&Pick>) -> Defaults {
        Defaults {
            global,
            default_suits: default.is_none_or(|p| suits(&p.model)),
        }
    }

    /// The settings' switch, and the model a conversation without its own pick runs on: their
    /// pick, else their first connector's default model, as a turn takes it (`crate::new_pick`).
    pub fn of(cfg: &Config) -> Defaults {
        let default_suits = match &cfg.default_pick {
            Some(p) => suits(&p.model),
            // No pick saved yet (a connector just added): its offering lists its ids, an
            // allocation made only in this rare case.
            None => cfg
                .connectors
                .first()
                .and_then(|k| crate::connect::Offering::settings(k).default_model())
                .is_none_or(suits),
        };
        Defaults {
            global: cfg.smart_compact(),
            default_suits,
        }
    }

    /// Whether a conversation of meta `m` summarizes when it follows the settings: the value a
    /// flip lands on to follow them again (`flipped`).
    pub fn on_for(self, m: &Meta) -> bool {
        self.global && self.model_suits(m)
    }

    fn model_suits(self, m: &Meta) -> bool {
        m.pick
            .as_ref()
            .map_or(self.default_suits, |p| suits(&p.model))
    }
}

/// Whether a conversation of meta `m` summarizes, and why (`Defaults`: what the settings say).
pub fn state(m: &Meta, d: Defaults) -> (bool, Source) {
    if m.python_only {
        return (true, Source::Own);
    }
    if let Some(on) = m.smart.on {
        return (on, Source::Own);
    }
    if !d.global {
        return (false, Source::Settings);
    }
    if d.model_suits(m) {
        (true, Source::Settings)
    } else {
        (false, Source::Model)
    }
}

/// Whether a conversation of meta `m` summarizes (`state`).
pub fn compacts(m: &Meta, d: Defaults) -> bool {
    state(m, d).0
}

/// How a conversation's memory opens: off if it is off, or was when it last changed (the
/// change is told once it is open, `Inner::smart_check`); on, the messages before its last
/// switch back on build in the background.
fn summaries(m: &Meta, d: Defaults) -> Summaries {
    if !compacts(m, d) || !m.smart.last_on() {
        return Summaries::Off;
    }
    Summaries::On {
        behind: m.smart.turned.last().map_or(0, |t| t.at),
    }
}

impl Engine {
    /// Smart-Compact for every conversation that follows the settings; off is the default, never
    /// written (an earlier version's `false` goes too).
    /// The conversations that follow it look again (`Inner::set_config`).
    pub fn set_smart_compact(&self, on: bool) {
        self.inner
            .set_config(|c| c.smart_compact = on.then_some(true));
    }

    /// Smart-Compact for conversation `id`; None: as the settings say. From the next turn on;
    /// back on, what it left out starts building now, in the background.
    pub fn set_compact(&self, id: &str, on: Option<bool>) {
        self.inner.convs.lock().update(id, |m| m.smart.on = on);
        // Off, its CLI's commands are offered at `/`: those of its folders are read.
        self.inner.read_commands_of(id);
        self.inner.smart_check(id);
        self.inner.emit_conversations();
    }
}

impl Inner {
    /// Whether conversation `id` summarizes now.
    pub(crate) fn compacts(&self, id: &str) -> bool {
        let d = self.smart_defaults();
        self.convs.lock().get(id).is_none_or(|m| compacts(m, d))
    }

    /// What the settings say of Smart-Compact (`Defaults`), read out of their lock.
    pub(crate) fn smart_defaults(&self) -> Defaults {
        Defaults::of(&self.config.read())
    }

    /// How conversation `id`'s memory opens (`summaries`).
    pub(crate) fn summaries_of(&self, id: &str) -> Summaries {
        let d = self.smart_defaults();
        self.convs
            .lock()
            .get(id)
            .map_or(Summaries::default(), |m| summaries(m, d))
    }

    /// Every open conversation looks again at its Smart-Compact (the settings changed what those
    /// that follow them summarize by).
    pub(crate) fn smart_check_all(self: &Arc<Self>) {
        // Allocated: the ids are taken out of the lock, as each check takes it again.
        let ids: Vec<String> = self.chats.lock().keys().cloned().collect();
        for id in ids {
            self.smart_check(&id);
        }
        self.emit_conversations();
    }

    /// Conversation `id`, if its memory is open here, follows its Smart-Compact: a change since
    /// it last looked is kept where it falls (its count) and told to its memory. Off, its memory
    /// summarizes nothing; back on, what it left out builds in the background, and a session
    /// kept from before goes (it misses what was said meanwhile: the next time off starts a new
    /// one, with what it should know).
    pub(crate) fn smart_check(self: &Arc<Self>, id: &str) {
        // Shared: the chat outlives the lock taken to find it.
        let Some(chat) = self.chats.lock().get(id).map(Arc::clone) else {
            return;
        };
        let on = self.compacts(id);
        let count = chat.mem.count();
        let changed = self
            .convs
            .lock()
            .get(id)
            .is_some_and(|m| m.smart.last_on() != on);
        if !changed {
            return;
        }
        self.convs.lock().update(id, |m| {
            let turned = &mut m.smart.turned;
            // Changed again before any message: one change there, or none if it came back.
            if turned.last().is_some_and(|t| t.at == count) {
                turned.pop();
            }
            if turned.last().is_none_or(|t| t.on) != on {
                turned.push(Turned { at: count, on });
            }
            if on {
                m.smart.session = None;
            }
        });
        // Off the caller's thread (the window's, for a choice made there): turning the
        // summaries on builds the free nodes at once, on disk. The memory takes the state the
        // meta holds when it runs, so two quick changes end as the last one.
        // Allocated: the id moves to the task that runs later.
        let (inner, id) = (Arc::downgrade(self), id.to_string());
        self.rt.spawn_blocking(move || {
            if let Some(inner) = inner.upgrade() {
                chat.mem.set_summaries(inner.summaries_of(&id));
            }
        });
    }

    /// A branch cut before message `at` (its meta just made): its parent's choice, and the
    /// changes before the cut (a session stays its parent's).
    pub(crate) fn inherit_smart(&self, branch: Meta, parent: &Meta, at: u64) -> Meta {
        let smart = Smart {
            on: parent.smart.on,
            turned: parent
                .smart
                .turned
                .iter()
                .filter(|t| t.at < at)
                .copied()
                // Allocated: the branch's own list, written with its meta.
                .collect(),
            session: None,
        };
        if smart.is_empty() {
            return branch;
        }
        let updated = self.convs.lock().update(&branch.id, |m| m.smart = smart);
        updated.unwrap_or(branch)
    }
}

#[cfg(test)]
mod tests;
