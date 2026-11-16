//! How freely a conversation's coding agent acts (docs/CONNECTORS.md §6): the modes its agent
//! offers, the one it works in, and the one Plan goes back to when the "+" menu turns it off
//! (`alpaa_engine::plus::plan::back`).

use alpaa_core::Mode;
use gpui::Context;

use super::{Change, Model};

impl Model {
    /// The modes conversation `id`'s agent works in, the most supervised first; none where the
    /// mode has no effect (a chat, a connector that only chats).
    pub fn modes_offered(&self, id: &str) -> Vec<Mode> {
        if self.python_only(id) {
            return Vec::new();
        }
        let Some(meta) = self.meta(id).filter(|m| !m.folders.is_empty()) else {
            return Vec::new();
        };
        // Copied: a pick is a few short names, read when a menu opens.
        let pick = meta
            .pick
            .clone()
            .or_else(|| self.engine.config().default_pick);
        // Copied: a few modes, read when a menu opens or the palette lists them.
        pick.and_then(|p| {
            self.connectors
                .iter()
                .find(|c| c.config.id == p.connector)
                .map(|c| c.modes.clone())
        })
        .unwrap_or_default()
    }

    /// The mode conversation `id` works in, and whether it picked it (else the settings').
    pub fn mode_of(&self, id: &str) -> (Mode, bool) {
        if self.python_only(id) {
            return (Mode::Full, false);
        }
        match self.meta(id).and_then(|m| m.mode) {
            Some(mode) => (mode, true),
            None => (self.engine.config().default_mode, false),
        }
    }

    /// How freely the shown conversation's agent acts; None: as the settings say.
    pub fn set_mode(&mut self, mode: Option<Mode>, cx: &mut Context<Model>) {
        if self
            .current
            .as_deref()
            .is_some_and(|id| self.python_only(id))
        {
            return;
        }
        // Copied: the list, the engine and the mode Plan goes back to each name it.
        let Some(id) = self.current.clone() else {
            return;
        };
        // The list's copy follows at once, Plan's record with it: the picker shows it before the
        // engine tells it.
        if let Some(m) = self.list.iter_mut().find(|m| m.id == id) {
            m.plan = alpaa_engine::plus::plan::on_mode(m.plan, m.mode, mode);
            m.mode = mode;
        }
        self.engine.set_mode(&id, mode);
        cx.emit(Change::List);
        cx.notify();
    }

    /// The "+" menu's Plan: on, or off to the mode the conversation had before it (supervised
    /// when it had none and the settings' mode is Plan: following them would stay in Plan).
    pub fn toggle_plan(&mut self, cx: &mut Context<Model>) {
        let Some(id) = self.current.as_deref() else {
            return;
        };
        let settings = self.engine.config().default_mode;
        let mode = match self.mode_of(id).0 {
            Mode::Plan => alpaa_engine::plus::plan::run_mode(
                None,
                self.meta(id).and_then(alpaa_engine::plus::plan::back),
                settings,
            ),
            _ => Some(Mode::Plan),
        };
        self.set_mode(mode, cx);
    }

    /// Whether conversation `id` offers "Run the plan": the plan a turn in Plan answered is its
    /// last message (`alpaa_engine::plus::plan`).
    pub fn plan_offered(&self, id: &str) -> bool {
        if self.python_only(id) {
            return false;
        }
        match (self.meta(id), self.threads.get(id)) {
            (Some(meta), Some(t)) => alpaa_engine::plus::plan::offered(meta, t.running(), t.count),
            _ => false,
        }
    }

    /// The mode the plan of conversation `id` runs in when none is asked: the mode before Plan,
    /// supervised when Plan is the settings'.
    pub fn plan_runs_in(&self, id: &str) -> Mode {
        let settings = self.engine.config().default_mode;
        self.meta(id).map_or(Mode::Supervised, |m| {
            alpaa_engine::plus::plan::runs_in(m, settings)
        })
    }

    /// Carries out the plan of the conversation shown, in `mode` when one is asked (else the one
    /// it runs in): the engine sets the mode and sends the message, the user's; the draft stays
    /// as it is. The turn it opens shows as one sent from here.
    pub fn run_plan(&mut self, mode: Option<Mode>, cx: &mut Context<Model>) {
        // Owned: the conversation outlives the borrow of `self`.
        let Some(id) = self.current.clone().filter(|id| self.plan_offered(id)) else {
            return;
        };
        if let Some(t) = self.threads.get_mut(&id) {
            t.failure = None;
        }
        self.back_to_end(Some(&id));
        // Copied: the maps keep the conversation's id past the send.
        self.sent.insert(id.clone(), std::time::Instant::now());
        self.sent_here.insert(id.clone());
        self.seen.clear(&id);
        self.engine
            .run_plan(&id, alpaa_engine::plus::plan_run_message(), mode);
        cx.emit(Change::List);
        cx.notify();
    }
}
