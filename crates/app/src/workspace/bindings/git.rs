//! The git panel's actions, as the keymap and the palette run them: one that shows something in
//! the panel opens it beside the conversation when it was closed.

use gpui::{Context, Div, InteractiveElement, Stateful};

use crate::actions::*;
use crate::workspace::{Page, Workspace};

impl Workspace {
    /// The commit message, the conflicts, the pull request, the heavy files and the commit to
    /// undo, in the panel of the conversation shown.
    pub(super) fn bind_git(&self, root: Stateful<Div>, cx: &mut Context<Self>) -> Stateful<Div> {
        root.on_action(cx.listener(|this, _: &WriteCommitMessage, window, cx| {
            // The panel opens if it was closed, on the conversation shown.
            this.show(Page::Thread, window, cx);
            if !this.git.read(cx).is_open() {
                this.set_git(true, cx);
            }
            this.git.update(cx, |g, cx| g.write_message(cx));
        }))
        .on_action(cx.listener(|this, _: &ResolveConflicts, window, cx| {
            // The panel opens if it was closed, beside the conversation or the lines shown.
            if !matches!(this.page, Page::Thread | Page::Diff) {
                this.show(Page::Thread, window, cx);
            }
            if !this.git.read(cx).is_open() {
                this.set_git(true, cx);
            }
            this.git.update(cx, |g, cx| g.resolve(cx));
        }))
        .on_action(cx.listener(|this, _: &ToggleGitSync, _, cx| {
            this.model.update(cx, |m, cx| {
                if let Some(folder) = m.folder() {
                    let on = m.sync_on(&folder);
                    m.set_sync(&folder, !on, cx);
                }
            });
        }))
        .on_action(cx.listener(|this, _: &UndoGitSync, _, cx| {
            this.model.update(cx, |m, cx| {
                // Shared: the outcome's Undo (an `Arc` inside).
                let undo = m
                    .repo()
                    .and_then(|r| r.synced.as_deref())
                    .and_then(|end| end.undo.clone());
                if let Some(undo) = undo {
                    m.git_run(undo, cx);
                }
            });
        }))
        .on_action(cx.listener(|this, _: &PushOverGitSync, _, cx| {
            this.model.update(cx, |m, cx| {
                // Owned: the commit the remote's branch is expected at, for the action.
                let over = m
                    .repo()
                    .and_then(crate::git_panel::GitPanel::rewritten_over)
                    .map(str::to_string);
                if let Some(expect) = over {
                    m.git_run(alpaa_engine::git::Op::PushOver(expect), cx);
                }
            });
        }))
        .on_action(cx.listener(|this, _: &CreatePullRequest, window, cx| {
            // As resolving: the panel opens beside the conversation if it was closed.
            if !matches!(this.page, Page::Thread | Page::Diff) {
                this.show(Page::Thread, window, cx);
            }
            if !this.git.read(cx).is_open() {
                this.set_git(true, cx);
            }
            this.git.update(cx, |g, cx| g.open_pr_offered(window, cx));
        }))
        .on_action(cx.listener(|this, _: &ShowHeavy, window, cx| {
            // As resolving: the panel opens beside the conversation if it was closed.
            if !matches!(this.page, Page::Thread | Page::Diff) {
                this.show(Page::Thread, window, cx);
            }
            if !this.git.read(cx).is_open() {
                this.set_git(true, cx);
            }
            this.git.update(cx, |g, cx| g.show_heavy(window, cx));
        }))
        .on_action(cx.listener(|this, _: &UndoUnusualCommit, _, cx| {
            let unusual = this
                .model
                .read(cx)
                .repo()
                .and_then(|r| r.weighed.as_ref())
                // Cloned: the panel acts on it past the borrow of the model.
                .and_then(|w| w.unusual.clone());
            if let Some(u) = unusual {
                this.git.update(cx, |g, cx| g.uncommit(&u, cx));
            }
        }))
        .on_action(cx.listener(|this, _: &StopResolving, _, cx| {
            this.git.update(cx, |g, cx| g.stop_resolving(cx));
        }))
    }
}
