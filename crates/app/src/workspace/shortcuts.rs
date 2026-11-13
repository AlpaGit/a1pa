//! The Shortcuts section's changes, made by the window (`user_keys::write`), with the notice
//! that undoes them; a change, or an undo, the keys file did not take is said under its row.

use gpui::Context;

use super::Workspace;
use super::notice::Undoable;
use crate::strings as s;

impl Workspace {
    /// Gives an action new keys at once (the Shortcuts section); the notice can put the keys
    /// file back as it was.
    pub(super) fn set_keys(
        &mut self,
        action: &'static str,
        label: &gpui::SharedString,
        keys: Option<Vec<String>>,
        cx: &mut Context<Self>,
    ) {
        let this = cx.entity().downgrade();
        let settings = self.settings.downgrade();
        // Allocated: the notice's words, once per change.
        let text = s::shortcut_changed().replace("{action}", label);
        crate::user_keys::write::set(
            action,
            keys,
            cx,
            move |before, cx| {
                let _ = this.update(cx, |this, cx| {
                    this.notify(&text, Some(Undoable::Keys { action, before }), cx);
                });
            },
            move |why, cx| {
                let _ =
                    settings.update(cx, |settings, cx| settings.keys_unwritten(action, why, cx));
            },
        );
    }

    /// The notice's Undo of a change of action `action`'s keys: the file as it was `before`.
    pub(super) fn restore_keys(
        &mut self,
        action: &'static str,
        before: Option<String>,
        cx: &mut Context<Self>,
    ) {
        let (this, settings) = (cx.entity().downgrade(), self.settings.downgrade());
        crate::user_keys::write::restore(before, cx, move |why, cx| {
            // Said where it was asked (Cmd/Ctrl+Z from a conversation too), and under the row.
            if let crate::user_keys::write::Unwritten::Io(e) = &why {
                // Allocated: the notice's words, once per failure.
                let text = s::shortcuts_not_written().replace("{why}", e);
                let _ = this.update(cx, |this, cx| this.notify(&text, None, cx));
            }
            let _ = settings.update(cx, |settings, cx| settings.keys_unwritten(action, why, cx));
        });
    }
}
