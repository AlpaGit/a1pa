//! Smart-Compact as the window shows and changes it (docs/MEMORY.md §9 bis): the conversation's
//! own choice, which wins over the setting.

use alpaa_engine::smart::flipped;
use gpui::Context;

use super::{Change, Model};

impl Model {
    /// Whether conversation `id` summarizes, and whether that is its own choice (else the
    /// settings').
    pub fn smart_of(&self, id: &str) -> (bool, bool) {
        match self.meta(id).and_then(|m| m.smart.on) {
            Some(on) => (on, true),
            None => (self.engine.config().smart_compact(), false),
        }
    }

    /// Smart-Compact flipped for the conversation shown.
    pub fn flip_smart(&mut self, cx: &mut Context<Model>) {
        let Some(id) = self.current.as_deref() else {
            return;
        };
        let (on, _) = self.smart_of(id);
        let global = self.engine.config().smart_compact();
        self.set_compact(flipped(on, global), cx);
    }

    /// Smart-Compact for the conversation shown; None: as the settings say.
    pub fn set_compact(&mut self, on: Option<bool>, cx: &mut Context<Model>) {
        // Cloned: the id outlives the borrow of `self` the update below takes.
        let Some(id) = self.current.clone() else {
            return;
        };
        // The list's copy follows at once: the menu shows it before the engine tells it.
        if let Some(m) = self.list.iter_mut().find(|m| m.id == id) {
            m.smart.on = on;
        }
        self.engine.set_compact(&id, on);
        cx.emit(Change::List);
        cx.notify();
    }
}

impl Model {
    /// Conversation `id`'s adversarial review (the skill `adversarial-review`), where its agent
    /// takes a1pa's skills (an account's coding agent, in folders): whether it is on, and
    /// whether that is its own choice (else the settings'). None: its agent gets none.
    pub fn review_of(&self, id: &str) -> Option<(bool, bool)> {
        let meta = self.meta(id).filter(|m| !m.folders.is_empty())?;
        // Copied: the conversation's pick, else the settings', a few short names, read when a
        // menu opens.
        let pick = meta
            .pick
            .clone()
            .or_else(|| self.engine.config().default_pick)?;
        let account = self
            .connectors
            .iter()
            .find(|c| c.config.id == pick.connector)
            .is_some_and(|c| c.config.kind.is_account());
        account.then(|| match meta.review {
            Some(on) => (on, true),
            None => (self.engine.config().review(), false),
        })
    }

    /// The adversarial review flipped for the conversation shown: its own choice, unless the
    /// flip lands on the settings' value, which it then follows again.
    pub fn flip_review(&mut self, cx: &mut Context<Model>) {
        let Some((on, _)) = self.current.as_deref().and_then(|id| self.review_of(id)) else {
            return;
        };
        let global = self.engine.config().review();
        self.set_review(flipped(on, global), cx);
    }

    /// The adversarial review for the conversation shown; None: as the settings say.
    pub fn set_review(&mut self, on: Option<bool>, cx: &mut Context<Model>) {
        // Cloned: the id outlives the borrow of `self` the update below takes.
        let Some(id) = self.current.clone() else {
            return;
        };
        // The list's copy follows at once: the menu shows it before the engine tells it.
        if let Some(m) = self.list.iter_mut().find(|m| m.id == id) {
            m.review = on;
        }
        self.engine.set_review(&id, on);
        cx.emit(Change::List);
        cx.notify();
    }
}
