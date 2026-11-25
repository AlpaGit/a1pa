//! Smart-Compact as the window shows and changes it (docs/MEMORY.md §9 bis): the conversation's
//! own choice, which wins over the setting.

use alpaa_engine::smart::{Source, flipped, state};
use gpui::Context;

use super::{Change, Model};

impl Model {
    /// Whether conversation `id` summarizes, and where that comes from (its own choice, the
    /// settings, or its model, which manages its own context).
    pub fn smart_of(&self, id: &str) -> (bool, Source) {
        let d = self.engine.smart_defaults();
        match self.meta(id) {
            Some(m) => state(m, d),
            None => (d.global, Source::Settings),
        }
    }

    /// Smart-Compact flipped for the conversation shown.
    pub fn flip_smart(&mut self, cx: &mut Context<Model>) {
        let Some(m) = self.current.as_deref().and_then(|id| self.meta(id)) else {
            return;
        };
        let d = self.engine.smart_defaults();
        let (on, _) = state(m, d);
        let follows = d.on_for(m);
        self.set_compact(flipped(on, follows), cx);
    }

    /// Smart-Compact for the conversation shown; None: as the settings say.
    pub fn set_compact(&mut self, on: Option<bool>, cx: &mut Context<Model>) {
        if self
            .current
            .as_deref()
            .is_some_and(|id| self.python_only(id))
        {
            return;
        }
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
    /// takes a1pa's skills (an account's coding agent): whether it is on, and
    /// whether that is its own choice (else the settings'). None: its agent gets none.
    pub fn review_of(&self, id: &str) -> Option<(bool, bool)> {
        let meta = self.meta(id).filter(|m| m.room.is_none())?;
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

    /// Whether conversation `id`'s turns offer its provider's own web search now, where its
    /// connector runs one (an API key's, `alpaa_engine::web_search`). None: none to offer.
    pub fn web_of(&self, id: &str) -> Option<bool> {
        let meta = self.meta(id)?;
        // Copied: the conversation's pick (a few short names), else the settings' (a copy of them
        // all, only for a conversation without its own), read when the palette opens.
        let pick = meta
            .pick
            .clone()
            .or_else(|| self.engine.config().default_pick)?;
        let kind = self
            .connectors
            .iter()
            .find(|c| c.config.id == pick.connector)?
            .config
            .kind;
        alpaa_engine::web_search::offered_on(kind).then(|| self.engine.web_search_on(id))
    }

    /// The provider's own web search flipped for the conversation shown: its tools change once,
    /// from its next call on.
    pub fn flip_web(&mut self, cx: &mut Context<Model>) {
        // Cloned: the id outlives the borrow of `self` the update below takes.
        let Some(id) = self.current.clone() else {
            return;
        };
        if self.web_of(&id).is_none() {
            return;
        }
        let Some(meta) = self.meta(&id) else {
            return;
        };
        // The other way, nothing written when that is the conversation's default; the palette
        // reads the engine, which holds it at once.
        self.engine
            .set_web(&id, alpaa_engine::web_search::flipped(meta));
        cx.notify();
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
