//! A CLI's own subagent's thread, read only, in a dialog above the conversation
//! (`crate::cli_agent_view`): opened from the track's menu, one dialog at a time.

use gpui::{AppContext, Context, Window};

use super::{Page, Workspace};
use crate::cli_agent_view::{CliAgentEvent, CliAgentView};

impl Workspace {
    /// Opens the thread of subagent `call` of conversation `id`.
    pub(super) fn open_cli_agent(
        &mut self,
        id: String,
        call: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.close_create(window, cx);
        // One dialog at a time, over the conversation.
        self.palette = None;
        self.close_side(cx);
        self.close_fresh(cx);
        self.close_export();
        self.close_import();
        if self.page != Page::Thread {
            self.show(Page::Thread, window, cx);
        }
        // A share of the model for the dialog's own reads.
        let model = self.model.clone();
        let view = cx.new(|cx| CliAgentView::new(model, id, call, cx));
        let sub = cx.subscribe_in(
            &view,
            window,
            |this: &mut Workspace, _, ev: &CliAgentEvent, window, cx| match ev {
                CliAgentEvent::Dismiss => {
                    this.close_cli_agent();
                    this.composer.read(cx).focus(window, cx);
                    cx.notify();
                }
            },
        );
        view.read(cx).focus(window);
        self.cli_agent = Some((view, sub));
        cx.notify();
    }

    /// Closes the dialog; whether it was open.
    pub(super) fn close_cli_agent(&mut self) -> bool {
        self.cli_agent.take().is_some()
    }
}
