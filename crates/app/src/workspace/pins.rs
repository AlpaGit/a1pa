//! Pinning (Cmd/Ctrl+Shift+P, the row's pin, its menu, the palette): a conversation pinned goes to
//! the "Pinned" section at the top of the list; unpinned, it goes back among the others, and the
//! notice can pin it again where it was (AGENTS.md §3: undo rather than confirm).

use gpui::Context;

use super::Workspace;
use super::notice::Undoable;
use crate::strings as s;

impl Workspace {
    /// When the family of root `root` was pinned, if it is.
    pub(super) fn pinned_at(&self, root: &str, cx: &gpui::App) -> Option<i64> {
        self.model.read(cx).meta(root).and_then(|m| m.pinned)
    }

    /// Pins the family of root `root`, or unpins it (the notice can take that back).
    pub(super) fn toggle_pin(&mut self, root: String, cx: &mut Context<Self>) {
        let engine = self.model.read(cx).engine.clone();
        match self.pinned_at(&root, cx) {
            Some(at) => {
                engine.set_pinned(&root, None);
                self.notify(s::unpinned(), Some(Undoable::Unpin { id: root, at }), cx);
            }
            None => engine.pin(&root, true),
        }
        self.relist(cx);
        cx.notify();
    }

    /// Cmd/Ctrl+Shift+P: the family of the list's cursor if the list has the focus, else the
    /// conversation shown.
    pub(super) fn pin_key(&mut self, window: &gpui::Window, cx: &mut Context<Self>) {
        let in_list = self.zones.list.contains_focused(window, cx);
        // On a project's row: the project, among the projects.
        if in_list && let Some(key) = self.cursor_project_row(cx) {
            self.toggle_project_pin(key, cx);
            return;
        }
        let root = if in_list {
            // The section's own row is no conversation.
            self.side_cursor_root(cx)
                .filter(|r| super::side_section::is_root(r))
        } else {
            let model = self.model.read(cx);
            model
                .current
                .as_deref()
                .and_then(|id| model.family_of(id))
                .map(|f| f.root)
        };
        if let Some(root) = root {
            self.toggle_pin(root, cx);
        }
    }
}
