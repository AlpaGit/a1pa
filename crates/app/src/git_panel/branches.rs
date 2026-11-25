//! The branch picker: the branches matching what is typed, best first, then the one typed to
//! create, a step away. The arrows move through them and Enter takes the one selected, so it
//! works from the keyboard as from the mouse. A branch just created can be taken back for a few
//! seconds, like every action that changes something (AGENTS.md §3: undo rather than confirm).

use alpaa_ui::Autoscroll;
use alpaa_ui::scrollbar::Scrollbars;
use std::time::Instant;

use alpaa_engine::git::{Branch, Op, Probe};
use alpaa_ui::{
    ActiveTheme, Icon, IconName, IconSize, OneLine, Popover, StyledExt, TextSize, radius, size,
    space,
};
use gpui::{
    App, Context, Focusable, InteractiveElement, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, Window, div, prelude::FluentBuilder,
};

use super::{GitPanel, GitPanelEvent, REOPEN_AFTER};
use crate::actions::{ConfirmItem, SelectNextItem, SelectPreviousItem};
use crate::strings as s;

/// A row of the picker.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum BranchChoice {
    /// An existing branch; `remote`: only there so far (switching to it makes the local one).
    Switch {
        name: String,
        remote: Option<String>,
    },
    /// The branch typed, made from HEAD and switched to.
    Create(String),
}

/// How well a branch name matches what is typed (lower is better), or not at all: the whole
/// name, its start, the start of one of its words, anywhere in it.
fn rank(name: &str, typed: &str) -> Option<u8> {
    let name = name.to_lowercase();
    if typed.is_empty() || name == typed {
        Some(0)
    } else if name.starts_with(typed) {
        Some(1)
    } else if name
        .split(['/', '-', '_', '.'])
        .skip(1)
        .any(|word| word.starts_with(typed))
    {
        Some(2)
    } else if name.contains(typed) {
        Some(3)
    } else {
        None
    }
}

/// The branches matching `typed`, best first (the current one aside: there is nowhere to go),
/// then creating it when no branch has that name. Enter takes the first row: a branch when one
/// matches, the new one only when none does. A name differing only in case is that branch: on a
/// case-insensitive disk (Windows, macOS by default) git could not make the other one.
pub(super) fn branch_choices(branches: &[Branch], typed: &str) -> Vec<BranchChoice> {
    let typed = typed.trim();
    let q = typed.to_lowercase();
    let mut matching: Vec<(u8, &Branch)> = branches
        .iter()
        .filter(|b| !b.current)
        .filter_map(|b| rank(&b.name, &q).map(|r| (r, b)))
        .collect();
    // Stable: within a rank, git's order stays (local branches, then the remote's).
    matching.sort_by_key(|(r, _)| *r);
    let mut out: Vec<BranchChoice> = matching
        .into_iter()
        .map(|(_, b)| BranchChoice::Switch {
            name: b.name.clone(),
            remote: b.remote.clone(),
        })
        .collect();
    if !typed.is_empty() && !branches.iter().any(|b| b.name.to_lowercase() == q) {
        out.push(BranchChoice::Create(typed.to_string()));
    }
    out
}

impl GitPanel {
    /// Opens the picker on an empty filter, or closes it.
    pub(super) fn toggle_branches(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.branches_open {
            self.close_branches(window, cx);
            return;
        }
        if self
            .branches_closed
            .take()
            .is_some_and(|at| at.elapsed() < REOPEN_AFTER)
        {
            return;
        }
        self.menu = None;
        self.branches_open = true;
        self.branch_sel = 0;
        self.branch_scroll.scroll_to_item(0);
        // Where the focus goes back when the picker closes: the branch button when it was
        // opened from the keyboard; after a click, the field that had it (buttons keep none).
        self.branches_restore = window.focused(cx);
        self.branch_filter.update(cx, |f, cx| f.clear(cx));
        self.branch_filter.read(cx).focus(window);
        cx.notify();
    }

    /// Closes the picker; the focus goes back where it was, unless the user put it elsewhere.
    pub(super) fn close_branches(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.branches_open {
            return;
        }
        self.branches_open = false;
        self.branches_closed = Some(Instant::now());
        let restore = self.branches_restore.take();
        if self
            .branch_filter
            .read(cx)
            .focus_handle(cx)
            .is_focused(window)
            && let Some(f) = restore
        {
            window.focus(&f);
        }
        cx.notify();
    }

    /// The filter changed: the best match is selected again.
    pub(super) fn filter_changed(&mut self, cx: &mut Context<Self>) {
        self.branch_sel = 0;
        self.branch_scroll.scroll_to_item(0);
        cx.notify();
    }

    fn choices(&self, cx: &App) -> Vec<BranchChoice> {
        match self.model.read(cx).repo().and_then(|r| r.probe.as_ref()) {
            Some(Probe::Repo(status)) => {
                branch_choices(&status.branches, self.branch_filter.read(cx).text())
            }
            _ => Vec::new(),
        }
    }

    /// The row selected, kept inside the list (it may have shrunk since).
    fn selected(&self, len: usize) -> usize {
        self.branch_sel.min(len.saturating_sub(1))
    }

    /// Up or Down: the previous or next row, scrolled into view.
    fn step_branch(&mut self, down: bool, cx: &mut Context<Self>) {
        let len = self.choices(cx).len();
        let at = self.selected(len);
        self.branch_sel = if down {
            (at + 1).min(len.saturating_sub(1))
        } else {
            at.saturating_sub(1)
        };
        self.branch_scroll.scroll_to_item(self.branch_sel);
        cx.notify();
    }

    /// Enter: the row selected. With nothing to take (no branch, nothing typed), the picker
    /// stays and says what to do.
    pub(super) fn confirm_branch(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let choices = self.choices(cx);
        if let Some(choice) = choices.get(self.selected(choices.len())).cloned() {
            self.pick_branch(choice, window, cx);
        }
    }

    fn pick_branch(&mut self, choice: BranchChoice, window: &mut Window, cx: &mut Context<Self>) {
        self.close_branches(window, cx);
        let op = match choice {
            BranchChoice::Switch { name, .. } => Op::Switch(name),
            BranchChoice::Create(name) => {
                // Where HEAD is now: the undo goes back there.
                let back = {
                    let m = self.model.read(cx);
                    match (m.folder(), m.repo().and_then(|r| r.probe.as_ref())) {
                        (Some(folder), Some(Probe::Repo(st))) => Some((folder, st.head.clone())),
                        _ => None,
                    }
                };
                self.creating = back.map(|(folder, head)| (folder, name.clone(), head));
                Op::Create(name)
            }
        };
        self.run(op, cx);
    }

    /// A branch creation ended: once it went through, the window offers to take it back.
    pub(super) fn on_created(&mut self, cx: &mut Context<Self>) {
        let Some((folder, name, _)) = self.creating.as_ref() else {
            return;
        };
        let went = match self.model.read(cx).repos.get(folder) {
            Some(repo) if repo.busy.is_none() && repo.last == Some(Op::Create(name.clone())) => {
                repo.error.is_none()
            }
            _ => return,
        };
        let Some((folder, name, back)) = self.creating.take() else {
            return;
        };
        if went {
            cx.emit(GitPanelEvent::Undoable {
                text: s::git_branch_created().replace("{name}", &name),
                folder,
                undo: Op::UndoCreate { name, back },
            });
        }
    }

    pub(super) fn render_branches(&self, cx: &Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let choices = self.choices(cx);
        let selected = self.selected(choices.len());
        let matches = choices
            .iter()
            .any(|c| matches!(c, BranchChoice::Switch { .. }));
        // The field's arrows and Enter drive the list (bound in the keymap for "Picking").
        div()
            .key_context("Picking")
            .on_action(cx.listener(|this, _: &SelectNextItem, _, cx| this.step_branch(true, cx)))
            .on_action(
                cx.listener(|this, _: &SelectPreviousItem, _, cx| this.step_branch(false, cx)),
            )
            .on_action(
                cx.listener(|this, _: &ConfirmItem, window, cx| this.confirm_branch(window, cx)),
            )
            .child(
                Popover::new()
                    .width(size::PICKER_WIDTH)
                    .child(
                        div()
                            .px(space::S2)
                            .py(space::S2)
                            .child(self.branch_filter.clone()),
                    )
                    .when(choices.is_empty(), |d| {
                        d.child(
                            div()
                                .px(space::S3)
                                .pb(space::S2)
                                .text_scale(TextSize::Xs)
                                .text_color(theme.text_faint)
                                .child(s::git_no_branch_match()),
                        )
                    })
                    .child(
                        div()
                            .id("git-branch-list")
                            .max_h(size::PALETTE_HEIGHT)
                            .overflow_y_scroll()
                            .track_scroll(&self.branch_scroll)
                            .autoscroll(&self.branch_scroll)
                            .scrollbar("git-branches-bar", &self.branch_scroll)
                            .children(choices.into_iter().enumerate().map(|(k, choice)| {
                                let (id, icon, label, remote) = match &choice {
                                    BranchChoice::Switch { name, remote } => (
                                        format!("git-branch-row-{name}"),
                                        IconName::GitBranch,
                                        name.clone(),
                                        remote.clone(),
                                    ),
                                    BranchChoice::Create(name) => (
                                        "git-branch-create".to_string(),
                                        IconName::Plus,
                                        s::git_create_branch().replace("{name}", name),
                                        None,
                                    ),
                                };
                                // Creating stands a little apart from the branches found.
                                let apart = matches && matches!(choice, BranchChoice::Create(_));
                                div()
                                    .id(SharedString::from(id))
                                    .flex()
                                    .items_center()
                                    .gap(space::S2)
                                    .h(size::CONTROL_MD)
                                    .px(space::S3)
                                    .rounded(radius::SM)
                                    .cursor_pointer()
                                    .text_scale(TextSize::Sm)
                                    .text_color(theme.text)
                                    .when(apart, |d| d.mt(space::S1))
                                    .when(k == selected, |d| d.bg(theme.bg_active))
                                    .hover(|d| d.bg(theme.bg_hover))
                                    .child(
                                        Icon::new(icon).size(IconSize::Sm).color(theme.text_faint),
                                    )
                                    .child(
                                        div().flex().flex_1().min_w_0().child(OneLine::new(label)),
                                    )
                                    .when_some(remote, |d, r| {
                                        d.child(
                                            div()
                                                .text_scale(TextSize::Xs)
                                                .text_color(theme.text_faint)
                                                .child(r),
                                        )
                                    })
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        this.pick_branch(choice.clone(), window, cx)
                                    }))
                            })),
                    ),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn branch(name: &str, current: bool) -> Branch {
        Branch {
            name: name.into(),
            remote: None,
            current,
        }
    }

    fn switch(name: &str) -> BranchChoice {
        BranchChoice::Switch {
            name: name.into(),
            remote: None,
        }
    }

    /// Typing the start of a branch and pressing Enter switches to it: creating comes after the
    /// branches found, and first only when none matches.
    #[test]
    fn enter_takes_the_branch_that_matches_before_creating_one() {
        let all = [
            branch("main", true),
            branch("feature-x", false),
            branch("fix/feat-old", false),
            branch("defeat", false),
        ];
        assert_eq!(
            branch_choices(&all, "feat"),
            vec![
                switch("feature-x"),
                switch("fix/feat-old"),
                switch("defeat"),
                BranchChoice::Create("feat".into()),
            ]
        );
        assert_eq!(
            branch_choices(&all, "nothing-like-it"),
            vec![BranchChoice::Create("nothing-like-it".into())]
        );
    }

    #[test]
    fn the_whole_name_comes_first_and_is_not_offered_again() {
        let all = [
            branch("main", false),
            branch("dev-tools", false),
            branch("Dev", false),
            branch("work", true),
        ];
        // The name typed in another case is that branch: first, and never offered again in
        // that case (a case-insensitive disk could not hold both).
        assert_eq!(
            branch_choices(&all, "dev"),
            vec![switch("Dev"), switch("dev-tools")]
        );
        assert_eq!(branch_choices(&all, "DEV-TOOLS"), vec![switch("dev-tools")]);
        assert_eq!(
            branch_choices(&all, " Dev "),
            vec![switch("Dev"), switch("dev-tools")]
        );
        // The current branch is nowhere to go, and nothing to create.
        assert_eq!(branch_choices(&all, "work"), vec![]);
        assert_eq!(branch_choices(&all, "Work"), vec![]);
        // Nothing typed: every other branch, in git's order.
        assert_eq!(
            branch_choices(&all, ""),
            vec![switch("main"), switch("dev-tools"), switch("Dev")]
        );
    }

    #[test]
    fn a_branch_only_on_the_remote_is_found_with_its_remote() {
        let all = [
            branch("main", true),
            Branch {
                name: "release".into(),
                remote: Some("origin".into()),
                current: false,
            },
        ];
        assert_eq!(
            branch_choices(&all, "rel"),
            vec![
                BranchChoice::Switch {
                    name: "release".into(),
                    remote: Some("origin".into()),
                },
                BranchChoice::Create("rel".into()),
            ]
        );
    }
}
