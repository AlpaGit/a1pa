//! A changed file's lines as a page beside the git panel (`git_panel::DiffView`): opened from the
//! panel (a click on a file, Enter on its cursor), the panel's arrows change the file shown, and
//! Escape, the page's button or a conversation picked in the list go back to the conversation,
//! where it was read. The panel marks the file shown; the view reads only while it shows.

use std::path::PathBuf;

use gpui::{Context, Div, InteractiveElement, Stateful, Window};

use super::{Page, Workspace};
use crate::actions::{
    ConfirmItem, ExtendNextItem, ExtendPreviousItem, ScrollLeft, ScrollRight, ScrollToEnd,
    ScrollToStart, SelectNextItem, SelectPreviousItem,
};

impl Workspace {
    /// Shows the lines of `path`, a file of `folder`'s repository (against the commit
    /// `against`, a file a model resolved). The focus stays in the git panel when it is there:
    /// its arrows change the file shown.
    pub(super) fn show_diff(
        &mut self,
        folder: PathBuf,
        path: String,
        against: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.diff
            .update(cx, |d, cx| d.show(folder, path, against, cx));
        // Text chosen in the thread hidden under the page would take Escape and Cmd/Ctrl+C.
        alpaa_ui::markdown::clear_selection(cx);
        if self.page != Page::Diff {
            let kept = window
                .focused(cx)
                .filter(|f| self.zones.git.contains(f, window));
            self.show(Page::Diff, window, cx);
            if let Some(f) = kept {
                window.focus(&f);
            }
        }
        self.follow_diff(cx);
    }

    /// The panel marks the file whose lines show, and the view stops reading once they no
    /// longer show. Called whenever the window is notified: it does nothing when nothing changed.
    pub(super) fn follow_diff(&mut self, cx: &mut Context<Self>) {
        let on_page = self.page == Page::Diff;
        let (same, hide, mark) = {
            let file = self.diff.read(cx).file();
            let shown = file.filter(|_| on_page);
            let same = shown == self.git.read(cx).diff_mark();
            // Owned: the panel keeps them while the lines show (a path and a file's), made only
            // when the mark changes.
            let mark = (!same).then(|| shown.map(|(f, p)| (f.to_path_buf(), p.to_string())));
            (same, !on_page && file.is_some(), mark.flatten())
        };
        if !same {
            self.git.update(cx, |g, cx| g.set_diff_mark(mark, cx));
        }
        if hide {
            self.diff.update(cx, |d, cx| d.hidden(cx));
        }
    }

    /// The page's keys, while the lines show: the line cursor up or down (with Shift, the lines
    /// picked grow), Enter to comment them (the page's own focus only: Enter on a button presses
    /// it), Cmd/Ctrl+C to copy them, sideways, either end (Page Up and Page Down are the
    /// window's, `bindings`).
    pub(super) fn diff_keys(&self, page: Stateful<Div>, cx: &mut Context<Self>) -> Stateful<Div> {
        page.on_action(cx.listener(|this, _: &SelectPreviousItem, _, cx| {
            this.diff.update(cx, |d, cx| d.step_line(true, false, cx))
        }))
        .on_action(cx.listener(|this, _: &SelectNextItem, _, cx| {
            this.diff.update(cx, |d, cx| d.step_line(false, false, cx))
        }))
        .on_action(cx.listener(|this, _: &ExtendPreviousItem, _, cx| {
            this.diff.update(cx, |d, cx| d.step_line(true, true, cx))
        }))
        .on_action(cx.listener(|this, _: &ExtendNextItem, _, cx| {
            this.diff.update(cx, |d, cx| d.step_line(false, true, cx))
        }))
        // Enter on the line cursor: its comment, or a new one on the lines picked.
        .on_action(cx.listener(|this, _: &ConfirmItem, window, cx| {
            if this.page_focus.is_focused(window) {
                this.diff.update(cx, |d, cx| d.comment_cursor(window, cx))
            } else {
                cx.propagate();
            }
        }))
        .on_action(
            cx.listener(|this, _: &alpaa_ui::markdown::CopySelection, _, cx| {
                if !this.diff.update(cx, |d, cx| d.copy_picked(cx)) {
                    cx.propagate();
                }
            }),
        )
        .on_action(cx.listener(|this, _: &ScrollLeft, _, cx| {
            this.diff.update(cx, |d, cx| d.sideways(true, cx))
        }))
        .on_action(cx.listener(|this, _: &ScrollRight, _, cx| {
            this.diff.update(cx, |d, cx| d.sideways(false, cx))
        }))
        .on_action(cx.listener(|this, _: &ScrollToStart, _, cx| {
            this.diff.update(cx, |d, cx| d.jump(false, cx))
        }))
        .on_action(cx.listener(|this, _: &ScrollToEnd, _, cx| {
            this.diff.update(cx, |d, cx| d.jump(true, cx))
        }))
    }
}
