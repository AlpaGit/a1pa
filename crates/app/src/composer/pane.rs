//! The composer's pane (`Model::panes`): what the user does in it acts on its conversation, the
//! pane made the active one first.

use gpui::Context;

use super::Composer;
use crate::model::Model;

impl Composer {
    /// Its pane closes: an edit under way waits aside with its conversation, back in whichever
    /// pane shows it next, and what was typed and not handed to the engine yet goes now (the
    /// waits that would have handed it go with the composer).
    pub fn set_aside(&mut self, cx: &mut Context<Self>) {
        if let (Some(id), Some((first, _))) = (self.draft_of.clone(), self.editing.take()) {
            let text = self.field_text(cx);
            self.model
                .update(cx, |m, _| m.edits_aside.insert(id, (first, text)));
        }
        // Every conversation it still waited to save for (it may have shown several), now.
        // Allocated: a few ids, once, as the pane goes.
        let waiting: Vec<String> = self
            .draft_saves
            .keys()
            .chain(self.edit_saves.keys())
            .cloned()
            .collect();
        // Shared: the engine takes them while the app's globals are borrowed.
        let engine = std::sync::Arc::clone(&self.model.read(cx).engine);
        for id in &waiting {
            super::draft::hand_over(id, &engine, cx);
        }
    }

    /// The model, this composer's pane made the active one first: what the user does here acts
    /// on "the conversation shown", which is then this pane's (a press in the pane already made
    /// it so; a key or a menu may not have yet).
    pub(super) fn act<R>(
        &self,
        cx: &mut Context<Self>,
        f: impl FnOnce(&mut Model, &mut Context<Model>) -> R,
    ) -> R {
        let pane = self.pane;
        self.model.update(cx, |m, cx| {
            m.activate_key(pane, cx);
            f(m, cx)
        })
    }
}
