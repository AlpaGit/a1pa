//! Exporting the conversation shown (`crate::export`), in a dialog above it: opened by the palette
//! and a row's menu, one dialog at a time; what it did goes to the notice.

use gpui::{AppContext, Context, Window};

use super::{Page, Workspace};
use crate::export::{ExportEvent, ExportView};

impl Workspace {
    /// Opens the dialog for the conversation shown (or closes it, open).
    pub(super) fn open_export(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.close_create(window, cx);
        if self.close_export() {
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
        self.close_fresh(cx);
        self.close_import();
        self.close_cli_agent();
        if self.page != Page::Thread {
            self.show(Page::Thread, window, cx);
        }
        // A share of the model for the dialog's own reads.
        let model = self.model.clone();
        let export = cx.new(|cx| ExportView::new(model, id, cx));
        let sub = cx.subscribe_in(
            &export,
            window,
            |this: &mut Workspace, _, ev: &ExportEvent, window, cx| {
                this.close_export();
                if let ExportEvent::Done(said) = ev {
                    this.notify(said, None, cx);
                }
                this.composer.read(cx).focus(window, cx);
                cx.notify();
            },
        );
        export.read(cx).focus(window);
        self.export = Some((export, sub));
        cx.notify();
    }

    /// Closes the dialog; whether it was open.
    pub(super) fn close_export(&mut self) -> bool {
        self.export.take().is_some()
    }
}
