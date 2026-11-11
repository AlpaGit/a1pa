//! Sending what the field holds: Enter (to the turn, or to its queue while one runs; an edit
//! on a branch), and Cmd/Ctrl+Enter, which sends now even during a turn. Kept apart from
//! `composer` only for the file's length.

use gpui::{Context, Window};

use super::Composer;

impl Composer {
    /// Sends what the field holds (Enter): to the turn, or to its queue during one; an edit
    /// goes on a branch.
    pub(super) fn send(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // The `/` commands' list or the `@` list open: the main button does what Enter does.
        if self.slash_button(window, cx) || self.mention_button(cx) {
            return;
        }
        // Listening: what was said is written, nothing is sent. Being written: the message goes
        // once the words are in.
        if self.finish_dictation(cx) || self.send_when_written(cx) {
            return;
        }
        self.send_field(window, cx);
    }

    /// Sends what the field holds, as Enter does once no dictation holds it back; also when
    /// the words of a dictation asked to go come in, so that a dictation started meanwhile
    /// goes on listening.
    pub(super) fn send_field(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.sent_text(cx);
        if text.is_empty() && !self.has_files(cx) {
            // Nothing to send: an approval that came while the user was not typing takes Enter.
            self.act(cx, |m, _| m.allow_on_enter());
            return;
        }
        // An edit waits for its chips too, read from its message.
        if self.hold_for_files(false, cx) {
            return;
        }
        // A `/` command of a1pa's runs instead, a template goes expanded (`slash`).
        let shown = self.draft_of.clone();
        let Some(text) = self.slash_take(shown.as_deref(), text, window, cx) else {
            return;
        };
        // Other models picked to get it too (`also`): each answers on a branch of its own.
        let also = self.take_also(cx);
        let Some(id) = shown else {
            self.input.update(cx, |i, cx| i.clear(cx));
            // A new conversation, in this pane: made the active one first.
            self.act(cx, |m, cx| m.send_to(None, text, also, false, cx));
            return;
        };
        match self.editing.take() {
            Some((first, stash)) => {
                // The draft that waited aside comes back in its conversation; the edit, sent,
                // is kept no more.
                self.show(stash, cx);
                let files = self.forget_edit(&id, cx);
                let out = alpaa_engine::conversations::Out { text, files };
                // The window makes the edit's branch, then one per other model picked.
                if let Some(f) = &self.on_branch {
                    f(id, first, out, also, window, cx);
                }
            }
            None => {
                let rest = self.leave_field(&id, cx);
                // Copied: the message goes to its conversation, the field keeps the id.
                let to = Some(id.clone());
                self.model
                    .update(cx, |m, cx| m.send_to(to, text, also, false, cx));
                self.after_send(&id, rest, cx);
            }
        }
        cx.notify();
    }

    /// What a send takes of the field: its words as typed, its pastes unfolded, less the blank
    /// ends (`as_sent`, the same in every interface). Owned: it leaves the field.
    fn sent_text(&self, cx: &gpui::App) -> String {
        alpaa_engine::conversations::as_sent(&self.field_text(cx)).to_string()
    }

    /// The message goes now, even during a turn (Ctrl/Cmd+Enter): not to the queue.
    pub(super) fn send_now(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.editing.is_some() {
            self.send(window, cx);
            return;
        }
        let text = self.sent_text(cx);
        if text.is_empty() && !self.has_files(cx) {
            return;
        }
        if self.hold_for_files(true, cx) {
            return;
        }
        let shown = self.draft_of.clone();
        let Some(text) = self.slash_take(shown.as_deref(), text, window, cx) else {
            return;
        };
        let also = self.take_also(cx);
        match shown {
            Some(id) => {
                let rest = self.leave_field(&id, cx);
                // Copied: the message goes to its conversation, the field keeps the id.
                let to = Some(id.clone());
                self.model
                    .update(cx, |m, cx| m.send_to(to, text, also, true, cx));
                self.after_send(&id, rest, cx);
            }
            None => {
                self.input.update(cx, |i, cx| i.clear(cx));
                // A new conversation, in this pane: made the active one first.
                self.act(cx, |m, cx| m.send_to(None, text, also, true, cx));
            }
        }
        cx.notify();
    }
}
