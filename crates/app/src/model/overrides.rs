//! Per-conversation choices for adversarial review and web search.

use gpui::Context;

use super::{Change, ConnectorView, Meta, Model};

impl Model {
    /// The connector whose commands and choices apply to this conversation.
    pub(super) fn connector_for(&self, meta: &Meta) -> Option<&ConnectorView> {
        let fallback;
        let id = match &meta.pick {
            Some(pick) => &pick.connector,
            None => {
                // Only this id must outlive the settings lock. No copy of the complete pick.
                fallback = self.engine.default_connector()?;
                &fallback
            }
        };
        self.connectors.iter().find(|c| c.config.id == *id)
    }

    /// Conversation `id`'s adversarial review (the skill `adversarial-review`), where its agent
    /// takes a1pa's skills (an account's coding agent): whether it is on, and
    /// whether that is its own choice (else the settings'). None: its agent gets none.
    pub fn review_of(&self, id: &str) -> Option<(bool, bool)> {
        let meta = self.meta(id).filter(|m| m.room.is_none())?;
        let account = self.connector_for(meta)?.config.kind.is_account();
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
        self.set_review((on == global).then_some(!on), cx);
    }

    /// Whether conversation `id`'s turns offer its provider's own web search now, where its
    /// connector runs one (an API key's, `alpaa_engine::web_search`). None: none to offer.
    pub fn web_of(&self, id: &str) -> Option<bool> {
        let meta = self.meta(id)?;
        let kind = self.connector_for(meta)?.config.kind;
        alpaa_engine::web_search::offered_on(kind).then(|| self.engine.web_search_on(id))
    }

    /// The provider's own web search flipped for the conversation shown: its tools change once,
    /// from its next call on.
    pub fn flip_web(&mut self, cx: &mut Context<Model>) {
        let Some(id) = self.current.as_deref() else {
            return;
        };
        if self.web_of(id).is_none() {
            return;
        }
        let Some(meta) = self.meta(id) else {
            return;
        };
        // The other way, nothing written when that is the conversation's default; the palette
        // reads the engine, which holds it at once.
        self.engine
            .set_web(id, alpaa_engine::web_search::flipped(meta));
        cx.notify();
    }

    /// The adversarial review for the conversation shown; None: as the settings say.
    pub fn set_review(&mut self, on: Option<bool>, cx: &mut Context<Model>) {
        // Cloned: the id outlives the borrow of `self` the update below takes.
        let Some(id) = self.current.clone() else {
            return;
        };
        // The list's copy follows at once: the menu shows it before the engine tells it.
        if let Some(m) = self.meta_mut(&id) {
            m.review = on;
        }
        self.engine.set_review(&id, on);
        cx.emit(Change::List);
        cx.notify();
    }
}
