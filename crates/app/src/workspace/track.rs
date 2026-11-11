//! The track of the conversation shown (`alpaa_engine::subchats::track`), from the palette and
//! the composer: its finished children tidied, a child detached (each with Undo), it and its
//! children stopped, the conversation that started it shown. One path for each, whoever asks.
//! The track's menu itself lives in the composer.

use gpui::Context;

use super::Workspace;
use super::undoable::Undoable;

impl Workspace {
    /// The finished children of the conversation shown tidied (the palette).
    pub(super) fn tidy_children(&mut self, cx: &mut Context<Self>) {
        // Owned: the notice keeps the conversation its children go back to.
        if let Some(parent) = self.model.read(cx).current.clone() {
            self.tidy_children_of(parent, cx);
        }
    }

    /// The finished children of `parent` tidied, offered back for a moment.
    pub(super) fn tidy_children_of(&mut self, parent: String, cx: &mut Context<Self>) {
        let ids = self.model.read(cx).engine.tidy(&parent);
        if ids.is_empty() {
            return;
        }
        let text = alpaa_engine::subchats::track::tidied(ids.len());
        self.notify(&text, Some(Undoable::Tidied { parent, ids }), cx);
    }

    pub(super) fn stop_children(&mut self, cx: &mut Context<Self>) {
        let m = self.model.read(cx);
        if let Some(id) = m.current.as_deref() {
            m.engine.stop_all(id);
        }
    }

    /// The conversation shown detached (the palette).
    pub(super) fn detach_shown(&mut self, cx: &mut Context<Self>) {
        // Owned: the notice keeps the child it puts back.
        if let Some(id) = self.model.read(cx).current.clone() {
            self.detach_child(id, cx);
        }
    }

    /// Child `id` detached, a conversation like any other from now on; offered back for a moment
    /// (back in the track of the one that started it).
    pub(super) fn detach_child(&mut self, id: String, cx: &mut Context<Self>) {
        let model = self.model.read(cx);
        // The family's root is what was started, and what is detached (`id` may be a branch of
        // it). Owned: the notice keeps the child and the conversation it goes back under.
        let Some((root, from)) = alpaa_engine::subchats::track::launcher(&model.list, &id)
            .map(|(root, by)| (root.id.clone(), by.id.clone()))
        else {
            return;
        };
        model.engine.detach(&root);
        let text = alpaa_engine::subchats::track::track_detached();
        self.notify(text, Some(Undoable::Detached { id: root, from }), cx);
    }

    pub(super) fn open_parent(&mut self, cx: &mut Context<Self>) {
        // Owned: the selection takes the id past the model's borrow.
        let parent = {
            let m = self.model.read(cx);
            m.current
                .as_deref()
                .and_then(|id| alpaa_engine::subchats::track::launcher(&m.list, id))
                .map(|(_, by)| by.id.clone())
        };
        if let Some(parent) = parent {
            self.model.update(cx, |m, cx| m.select(&parent, cx));
        }
    }
}
