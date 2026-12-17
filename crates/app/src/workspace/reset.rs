//! "Use a reset" (docs/CONNECTORS.md §3): one of a ChatGPT account's banked resets, never spent
//! on its own. The click puts the notice up with "Undo" for its 5 s (AGENTS.md §3.7: undo rather
//! than confirm, no dialog); once it goes unused, the engine spends one, reads the windows again,
//! and whatever waited on the limit goes on. What it came to is said in the notice.

use gpui::Context;

use super::Workspace;
use super::notice::Undoable;
use alpaa_engine::usage::said;

impl Workspace {
    /// The countdown of a reset of `connector`'s, in the notice.
    pub(super) fn ask_reset(&mut self, connector: String, cx: &mut Context<Self>) {
        // One countdown per account: clicked again, the reset waits as it was.
        if self
            .notice
            .as_ref()
            .is_some_and(|n| n.holds_reset(&connector))
        {
            return;
        }
        let line = said::reset_soon().replace("{name}", &self.connector_name(&connector, cx));
        self.notify(&line, Some(Undoable::Reset { connector }), cx);
    }

    /// The notice went unused: the resets it held are spent now, and the trash it emptied is
    /// deleted for good.
    pub(super) fn spend_resets(
        &mut self,
        undos: Vec<(gpui::SharedString, Undoable)>,
        cx: &mut Context<Self>,
    ) {
        let engine = &self.model.read(cx).engine;
        for (_, undo) in undos {
            match undo {
                Undoable::Reset { connector } => engine.use_reset(&connector),
                Undoable::EmptyTrash { ids } => engine.empty_trash(ids),
                _ => {}
            }
        }
    }

    /// What spending a reset came to, in the notice.
    pub(super) fn reset_said(
        &mut self,
        connector: &str,
        said: &alpaa_engine::resets::ResetSaid,
        cx: &mut Context<Self>,
    ) {
        let line = said::reset_said(&self.connector_name(connector, cx), said);
        self.notify(&line, None, cx);
    }

    /// A connector's name, by its id (its id when it is gone).
    fn connector_name(&self, id: &str, cx: &Context<Self>) -> String {
        self.model
            .read(cx)
            .connectors
            .iter()
            .find(|v| v.config.id == id)
            // Owned: the notice's line is built from it.
            .map_or_else(|| id.to_string(), |v| v.config.name.clone())
    }
}
