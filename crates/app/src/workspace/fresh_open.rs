//! "Start fresh with the key points" (`crate::fresh`), above the conversation shown: opened by the
//! palette and a row's menu, one dialog at a time. Once started, the new conversation opens with
//! the focus in its composer; closed otherwise, what the user typed in the brief stays with the
//! window, by conversation, until the dialog opens again.

use gpui::{AppContext, Context, Window};

use super::{Page, Workspace};
use crate::fresh::{FreshEvent, FreshView};

impl Workspace {
    /// Opens the dialog for the conversation shown (or closes it, open).
    pub(super) fn open_fresh(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.close_create(window, cx);
        if self.close_fresh(cx) {
            self.composer.read(cx).focus(window, cx);
            cx.notify();
            return;
        }
        let Some(id) = self.model.read(cx).current.clone() else {
            return;
        };
        // One dialog at a time, over the conversation.
        self.palette = None;
        self.close_side(cx);
        self.close_import();
        self.close_cli_agent();
        self.close_export();
        if self.page != Page::Thread {
            self.show(Page::Thread, window, cx);
        }
        let kept = self.fresh_typed.remove(&id);
        // A share of the model for the dialog's own reads.
        let model = self.model.clone();
        let fresh = cx.new(|cx| FreshView::new(model, id, kept, window, cx));
        let sub = cx.subscribe_in(
            &fresh,
            window,
            |this: &mut Workspace, _, ev: &FreshEvent, window, cx| match ev {
                FreshEvent::Dismiss => {
                    this.close_fresh(cx);
                    this.composer.read(cx).focus(window, cx);
                    cx.notify();
                }
                FreshEvent::Started(new) => {
                    // Started: nothing of its brief is kept, the dialog goes.
                    this.fresh = None;
                    this.select(new, window, cx);
                    this.composer.read(cx).focus(window, cx);
                    cx.notify();
                }
                FreshEvent::Settings => this.show(Page::Settings, window, cx),
            },
        );
        fresh.read(cx).focus(window, cx);
        self.fresh = Some((fresh, sub));
        cx.notify();
    }

    /// Closes the dialog, keeping what the user typed in its field, a brief being written stopped
    /// (whatever closes it: Escape, a click beside it, another conversation or page); whether it
    /// was open.
    pub(super) fn close_fresh(&mut self, cx: &mut Context<Self>) -> bool {
        let Some((fresh, _)) = self.fresh.take() else {
            return false;
        };
        let fresh = fresh.read(cx);
        if fresh.writing(cx) {
            self.model.read(cx).engine.fresh_stop(fresh.id());
        }
        match fresh.typed(cx) {
            // Owned: kept past the dialog (an id and the words typed).
            Some(text) => {
                self.fresh_typed
                    .insert(fresh.id().to_string(), text.to_string());
            }
            None => {
                self.fresh_typed.remove(fresh.id());
            }
        }
        true
    }
}
