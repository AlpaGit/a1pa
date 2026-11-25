//! A repository in the panel: its branch and where it stands against its remote, an operation
//! left halfway, the last failure, the changes, and at the bottom, always in the same place, the
//! one action it needs next with the others a quiet menu away.

use alpaa_engine::git::{Head, Next, Op, Operation, Phase, Probe, Status};
use alpaa_engine::git_sync::{Syncing, said};
use alpaa_engine::resolve::Resolving;
use alpaa_ui::Autoscroll;
use alpaa_ui::scrollbar::Scrollbars;
use alpaa_ui::{
    ActiveTheme, Button, ButtonVariant, Icon, IconButton, IconName, IconSize, MenuEntry, MenuItem,
    OneLine, StyledExt, TextSize, floating, floating_above, radius, space,
};
use gpui::{
    Context, InteractiveElement, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, Window, div, prelude::FluentBuilder, uniform_list,
};

use super::resolve::resolving_label;
use super::rows::{busy_label, change_row, error_text, next_hint, next_icon, next_label};
use super::{GitPanel, MenuKind};
use crate::model::{Repo, resolving};
use crate::strings as s;

impl GitPanel {
    /// Drawn from the repository as the model holds it, borrowed: nothing is copied per frame.
    pub(super) fn render_repo(
        &self,
        status: &Status,
        repo: &Repo,
        window: &mut Window,
        cx: &Context<Self>,
    ) -> gpui::AnyElement {
        let theme = cx.theme();
        // A background fetch never holds the actions.
        let busy = repo.busy.as_ref().filter(|op| **op != Op::Fetch);
        // A model resolving the conflicts holds the branch and the abort too: either would pull
        // the repository from under it.
        let resolve = repo.resolve.as_ref().filter(|r| resolving(r));
        // A sync at work holds them as well.
        let syncing = Self::syncing_label(repo);
        let blocked = busy.is_some() || resolve.is_some() || syncing.is_some();
        // A model or a sync at work: what a commit would carry gives way first. An operation the
        // user finishes by hand keeps its list: they need it.
        let under_way = resolve.is_some() || syncing.is_some();
        let changes = status.changes.len();
        let conflicts = status.conflicts();
        let staged = status.staged();
        let head = match &status.head {
            Head::Detached(sha) => format!("{} {sha}", s::git_detached()),
            h => h.name().to_string(),
        };
        let sync = match (status.ahead, status.behind) {
            _ if !status.remote => String::new(),
            (0, 0) if status.upstream.is_some() => s::git_up_to_date().to_string(),
            (a, b) => [
                (a > 0).then(|| s::git_ahead(a)),
                (b > 0).then(|| s::git_behind(b)),
            ]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join(", "),
        };
        let error = repo.error.as_ref().map(error_text);
        let operation = status.operation.map(|op| match op {
            Operation::Merge => s::git_merging(),
            Operation::Rebase => s::git_rebasing(),
            Operation::CherryPick => s::git_cherry_picking(),
            Operation::Revert => s::git_reverting(),
        });
        let branches_open = self.branches_open;
        let faint = |text: String| {
            div()
                .px(space::S2)
                .text_scale(TextSize::Xs)
                .text_color(theme.text_faint)
                .child(text)
        };
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .gap(space::S3)
            // The branch, and where it stands against its remote.
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(space::S1)
                    .child(
                        // A row, so the button keeps its own width and starts at the left.
                        div()
                            .relative()
                            .flex()
                            .child(
                                Button::new("git-branch", head)
                                    .ghost()
                                    .small()
                                    .icon(IconName::GitBranch)
                                    .disabled(blocked)
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.toggle_branches(window, cx)
                                    })),
                            )
                            .when(branches_open, |d| {
                                d.child(
                                    div()
                                        .absolute()
                                        .top_full()
                                        .left_0()
                                        .child(floating(self.render_branches(cx))),
                                )
                            }),
                    )
                    .when(!sync.is_empty(), |d| d.child(faint(sync))),
            )
            // A merge or rebase left halfway: say so, and offer to give it up.
            .when_some(operation, |d, what| {
                d.child(
                    div()
                        .flex()
                        .items_center()
                        .gap(space::S2)
                        .px(space::S3)
                        .py(space::S2)
                        .rounded(radius::MD)
                        .bg(theme.bg_surface)
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .child(
                                    div()
                                        .text_scale(TextSize::Sm)
                                        .text_color(theme.text)
                                        .child(what),
                                )
                                .when(conflicts > 0, |d| {
                                    d.child(
                                        div()
                                            .text_scale(TextSize::Xs)
                                            .text_color(theme.text_muted)
                                            .child(
                                                s::git_conflicts()
                                                    .replace("{n}", &conflicts.to_string()),
                                            ),
                                    )
                                }),
                        )
                        .child(
                            Button::new("git-abort", s::git_abort())
                                .variant(ButtonVariant::Secondary)
                                .small()
                                .disabled(blocked)
                                .on_click(cx.listener(|this, _, _, cx| this.run(Op::Abort, cx))),
                        ),
                )
            })
            // Git's words, whole. In a short window a long one scrolls in its place rather than
            // pushing the actions out of sight (a scroll container may shrink below its content).
            .when_some(error, |d, text| {
                d.child(
                    div()
                        .id("git-error")
                        .overflow_y_scroll()
                        .track_scroll(&self.error_scroll)
                        .autoscroll(&self.error_scroll)
                        .scrollbar("git-error-bar", &self.error_scroll)
                        .flex()
                        .items_start()
                        .gap(space::S2)
                        .px(space::S3)
                        .py(space::S2)
                        .rounded(radius::MD)
                        .bg(theme.bg_surface)
                        .child(
                            div().pt(space::S1).child(
                                Icon::new(IconName::AlertCircle)
                                    .size(IconSize::Sm)
                                    .color(theme.danger),
                            ),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .text_scale(TextSize::Xs)
                                .text_color(theme.text)
                                .child(text),
                        )
                        .child(
                            IconButton::new("git-error-dismiss", IconName::X, s::dismiss())
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.model.update(cx, |m, cx| m.clear_git_error(cx));
                                })),
                        ),
                )
            })
            // How a resolution of the conflicts by a model ended.
            .children(
                self.shown
                    .as_deref()
                    .and_then(|folder| self.render_resolved(repo, folder, cx)),
            )
            // What a commit would carry. While a model or a sync is at work, it gives way first in
            // a short panel, one row kept: the block that says the operation, its Stop and the main
            // action stay in sight.
            .child(
                div()
                    .flex_1()
                    .flex()
                    .flex_col()
                    .gap(space::S3)
                    .child(div().pt(space::S2).child(faint(if changes > 0 {
                        format!("{} ({changes})", s::git_changes())
                    } else {
                        s::git_clean().to_string()
                    })))
                    .child(if changes > 0 {
                        let list = uniform_list(
                            "git-changes",
                            changes,
                            cx.processor(
                                move |this: &mut GitPanel,
                                      range: std::ops::Range<usize>,
                                      window,
                                      cx| {
                                    let theme = cx.theme();
                                    let Some(Probe::Repo(status)) =
                                        this.model.read(cx).repo().and_then(|r| r.probe.as_ref())
                                    else {
                                        return Vec::new();
                                    };
                                    range
                                        .filter_map(|k| {
                                            let c = status.changes.get(k)?;
                                            // The press finds its file by its place in the list: nothing
                                            // is copied per frame.
                                            let row = div()
                                        .child(change_row(c, theme))
                                        // A click shows the file's lines beside the panel and
                                        // puts the cursor on it: the keys go on from there.
                                        .on_mouse_down(
                                            gpui::MouseButton::Left,
                                            cx.listener(move |this, _, _, cx| {
                                                this.set_change_cursor(k, cx);
                                                this.open_diff(k, cx);
                                                cx.notify();
                                            }),
                                        )
                                        .on_mouse_down(
                                            gpui::MouseButton::Right,
                                            cx.listener(
                                                move |this, e: &gpui::MouseDownEvent, w, cx| {
                                                    cx.stop_propagation();
                                                    alpaa_ui::focus::note_pointer(w, cx);
                                                    this.open_file_menu(k, Some(e.position), w, cx)
                                                },
                                            ),
                                        );
                                            let row =
                                                this.change_cursor_row(k, &c.path, row, window, cx);
                                            Some(row.into_any_element())
                                        })
                                        .collect::<Vec<_>>()
                                },
                            ),
                        )
                        // Shared: the list and the cursor's keys scroll the same list (a handle).
                        .track_scroll(self.changes_scroll.clone())
                        .autoscroll(&self.changes_scroll)
                        .scrollbar("git-changes-bar", &self.changes_scroll)
                        .flex_1()
                        .min_h_0()
                        .into_any_element();
                        // Three rows kept at least (fewer files, as many): what is left to do and the
                        // scripts below give way first when the panel lacks height; one while an
                        // operation is under way or a model or a sync is at work, so the block that
                        // says the operation and the main action stay in sight.
                        let kept = if under_way || status.operation.is_some() {
                            1
                        } else {
                            changes.min(3)
                        };
                        self.changes_keys(list, cx)
                            .min_h(alpaa_ui::size::CONTROL_SM * kept as f32)
                            .into_any_element()
                    } else {
                        // The actions stay at the bottom, where they are when there are changes.
                        div().flex_1().into_any_element()
                    }),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    // The foot's blocks give way when the panel lacks height: their column
                    // scrolls, the actions stay.
                    .min_h_0()
                    .gap(space::S2)
                    // What is left to do in the folder (its TEMP markers), what turns left
                    // heavy, the project's scripts, an unusual commit and how the last sync
                    // ended, over the actions: they grow upward, the list above stays where it
                    // is.
                    .children(self.render_foot(window, cx))
                    .when(
                        changes > 0 && staged > 0 && status.operation.is_none(),
                        |d| d.child(faint(s::git_staged_only(staged))),
                    )
                    // No commit is made while files are in conflict or a sync is at work: its field
                    // gives its place.
                    .when(changes > 0 && conflicts == 0 && syncing.is_none(), |d| {
                        d.children(self.render_message_failure(cx))
                            .child(self.render_field(window, cx))
                    })
                    // What git or the user's hooks write while it runs, line by line, over the
                    // button that says the phase: the block grows upward from the bottom, so the
                    // button just pressed never moves (AGENTS.md §3.5).
                    .when_some(busy.and(repo.said.clone()), |d, said| {
                        d.child(
                            div()
                                .flex()
                                .font_family(theme.font_mono.clone())
                                .text_scale(TextSize::Xs)
                                .text_color(theme.text_faint)
                                .child(OneLine::new(said)),
                        )
                    })
                    // A resolution going on: its Stop over the button, never beside it (the
                    // button keeps its width); once the operation goes on, nothing stops it,
                    // and the line git or a hook last wrote takes that place. A sync's
                    // resolution stops the same way.
                    .children(resolve.and_then(|r| self.render_resolving(r, cx)))
                    .when(self.syncing(cx), |d| {
                        let escape = matches!(repo.syncing, Some(Syncing::Resolving { .. }));
                        let stops = self.sync_stoppable(cx);
                        d.child(self.resolve_stop(said::stop(), escape, stops, cx))
                    })
                    // The branch's pull request, or why its forge could not be asked; over the
                    // actions, growing upward: the list above it stays where it is.
                    .children(self.render_pr(status, repo, cx))
                    .children(self.render_pr_field(cx))
                    .children(self.render_actions(
                        status,
                        busy,
                        repo.phase,
                        resolve,
                        syncing,
                        Self::rewritten_over(repo, &self.model.read(cx).repos),
                        window,
                        cx,
                    )),
            )
            .into_any_element()
    }

    /// Over the button while a model resolves: Stop at the right, while files are resolved; once
    /// the operation goes on, the line git or a hook last wrote.
    fn render_resolving(&self, r: &Resolving, cx: &Context<Self>) -> Option<gpui::AnyElement> {
        let theme = cx.theme();
        match r {
            Resolving::Continuing(said) => said.as_ref().map(|said| {
                div()
                    .flex()
                    .font_family(theme.font_mono.clone())
                    .text_scale(TextSize::Xs)
                    .text_color(theme.text_faint)
                    // A share of the line for this frame.
                    .child(OneLine::new(SharedString::from(said.clone())))
                    .into_any_element()
            }),
            Resolving::Done(_) => None,
            Resolving::Asked | Resolving::File { .. } => {
                Some(self.resolve_stop(s::git_resolve_stop(), true, true, cx))
            }
        }
    }

    /// The Stop of a resolution at work (the panel's), or of a sync at work, at the right over
    /// the button; Escape shown where it stops it too (a resolution); `stops`: whether it stops
    /// now (a sync going on with its operation does not, its Stop keeps its place).
    fn resolve_stop(
        &self,
        label: &'static str,
        escape: bool,
        stops: bool,
        cx: &Context<Self>,
    ) -> gpui::AnyElement {
        div()
            .flex()
            .justify_end()
            .child(
                Button::new("git-resolve-stop", label)
                    .ghost()
                    .small()
                    .icon(IconName::Stop)
                    .when(escape, |b| b.shortcut("escape"))
                    .disabled(!stops)
                    .on_click(cx.listener(|this, _, _, cx| this.stop_resolving(cx))),
            )
            .into_any_element()
    }

    /// The main action, full width, and a quiet menu with the others; while an action runs, its
    /// place says so. With nothing to propose, the others show as quiet buttons instead.
    #[allow(clippy::too_many_arguments)]
    fn render_actions(
        &self,
        status: &Status,
        busy: Option<&Op>,
        phase: Option<Phase>,
        resolving: Option<&Resolving>,
        syncing: Option<String>,
        over: Option<&str>,
        window: &mut Window,
        cx: &Context<Self>,
    ) -> Option<gpui::AnyElement> {
        // A branch the last sync held as rewritten: the push over the remote's is the main
        // action, the others (a Pull would bring back what was rewritten) a quiet menu away.
        let open_main = self.halfway_elsewhere(cx);
        let next = status.next().filter(|_| over.is_none() && !open_main);
        let others: Vec<Next> = status
            .actions()
            .into_iter()
            .filter(|a| Some(*a) != next)
            .filter(|a| !open_main || *a != Next::Integrate)
            .collect();
        let done = self.done_label();
        // The branch a copy's work goes into, named by Integrate.
        let into = self.model.read(cx).copy_into();
        let into = into.as_deref();
        let quiet_sync = syncing.is_none();
        let main = match (busy, next) {
            // A sync at work, with no gesture: the button says its step.
            (None, _) if let Some(label) = syncing => Some(
                Button::new("git-main", label)
                    .primary()
                    .small()
                    .full_width()
                    .busy(true),
            ),
            // A model resolves the conflicts: the button says where it is.
            _ if let Some(r) = resolving => Some(
                Button::new("git-main", resolving_label(r))
                    .primary()
                    .small()
                    .full_width()
                    .busy(true),
            ),
            // Its merge is already paused in the main repository: open that panel to finish it.
            (None, _) if open_main => Some(
                Button::new("git-main", s::git_open_main())
                    .primary()
                    .small()
                    .icon(IconName::GitBranch)
                    .full_width()
                    .on_click(cx.listener(|this, _, _, cx| {
                        // Owned only for navigation after the model's borrow ends.
                        let folder = this
                            .model
                            .read(cx)
                            .repo()
                            .and_then(|repo| repo.synced.as_ref())
                            .and_then(|end| end.folder.clone());
                        if let Some(folder) = folder {
                            this.show_folder(folder, cx);
                        }
                    })),
            ),
            // The user rewrote the branch: pushed over the remote's, on their gesture.
            (None, _) if let Some(expect) = over => {
                // Copied into the handler: the commit the remote's branch is expected at.
                let expect = expect.to_string();
                // Owned by the button: a copy's displayed result targets its main repository.
                let folder = self
                    .model
                    .read(cx)
                    .repo()
                    .and_then(|repo| repo.synced.as_ref())
                    .and_then(|end| end.folder.clone());
                Some(
                    Button::new("git-main", said::push_over())
                        .primary()
                        .small()
                        .icon(IconName::ArrowUp)
                        .tooltip(said::rewritten())
                        .full_width()
                        .disabled(self.model.read(cx).repo().is_some_and(|repo| {
                            Self::synced_busy(repo, &self.model.read(cx).repos)
                        }))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.run_synced(Op::PushOver(expect.clone()), folder.as_deref(), cx)
                        })),
                )
            }
            // What just went through says so a moment, in its place.
            (None, _) if let Some(label) = done => Some(
                Button::new("git-main", label)
                    .primary()
                    .small()
                    .icon(IconName::Check)
                    .full_width(),
            ),
            // A model writes the message: the commit waits for it, and says so.
            (None, Some(n)) if n.commits() && self.writing_message(cx) => Some(
                Button::new("git-main", self.writing_label(cx))
                    .primary()
                    .small()
                    .tooltip(s::git_writing_reason())
                    .full_width()
                    .disabled(true),
            ),
            // An action running where there is a main one (the push over a rewritten branch
            // too): it says so in its place, at its width.
            (Some(op), next) if next.is_some() || over.is_some() || open_main => Some(
                Button::new("git-main", busy_label(op, phase, status))
                    .primary()
                    .small()
                    .full_width()
                    .busy(true),
            ),
            (None, Some(n)) => Some(
                Button::new("git-main", next_label(n, into))
                    .primary()
                    .small()
                    .icon(next_icon(n))
                    .tooltip(next_hint(n))
                    .full_width()
                    .on_click(cx.listener(move |this, _, _, cx| this.act(n, cx))),
            ),
            // Conflicts left: a model resolves them, then the operation goes on (Undo puts
            // everything back as it was).
            (None, None) if status.conflicts() > 0 => Some(
                Button::new("git-main", s::git_resolve())
                    .primary()
                    .small()
                    .icon(IconName::Sparkles)
                    .tooltip(s::git_resolve_hint())
                    .full_width()
                    .on_click(cx.listener(|this, _, _, cx| this.resolve(cx))),
            ),
            // The pull request's field open: its Create, where "Create the PR" was.
            (None, None) if self.pr_open => Some(self.pr_create_button(cx)),
            // On its remote and level with it, with no pull request: one, written by a model.
            (None, None)
                if !self.pr_open
                    && self
                        .model
                        .read(cx)
                        .repo()
                        .is_some_and(|r| Self::pr_offered(status, r)) =>
            {
                Some(
                    Button::new("git-main", alpaa_engine::forge::said::pr_create())
                        .primary()
                        .small()
                        .icon(IconName::GitPullRequest)
                        .full_width()
                        .on_click(cx.listener(|this, _, window, cx| this.open_pr(window, cx))),
                )
            }
            _ => None,
        };
        // Nothing to propose but an action running (a pull, a branch switch): it says so where
        // the quiet buttons are, at their width.
        let running = match (busy, next) {
            (Some(op), None) if over.is_none() && !open_main => Some(
                Button::new("git-running", busy_label(op, phase, status))
                    .ghost()
                    .small()
                    .busy(true),
            ),
            _ => None,
        };
        if main.is_none() && running.is_none() && others.is_empty() {
            return None;
        }
        let quiet = next.is_none()
            && busy.is_none()
            && done.is_none()
            && resolving.is_none()
            && quiet_sync
            && over.is_none()
            && !open_main;
        let more = (next.is_some() || over.is_some() || open_main) && !others.is_empty();
        let menu = self.menu_of(MenuKind::Actions);
        Some(
            div()
                .flex()
                .items_center()
                .gap(space::S2)
                .when_some(main, |d, b| {
                    d.child(div().flex_1().min_w_0().flex().child(b))
                })
                .children(running)
                // Nothing to propose: what stays at hand shows plainly, as quiet buttons.
                .when(quiet, |d| {
                    d.children(others.iter().map(|&a| {
                        Button::new(
                            SharedString::from(format!("git-{a:?}")),
                            next_label(a, into),
                        )
                        .ghost()
                        .small()
                        .icon(next_icon(a))
                        .tooltip(next_hint(a))
                        .on_click(cx.listener(move |this, _, _, cx| this.act(a, cx)))
                    }))
                })
                .when(more, |d| {
                    d.child(
                        div()
                            .relative()
                            .flex_none()
                            .child(
                                self.menu_trigger(
                                    MenuKind::Actions,
                                    "git-more",
                                    &self.more,
                                    s::git_more(),
                                    busy.is_some() || !quiet_sync,
                                    window,
                                    cx,
                                )
                                .child(Self::trigger_icon(
                                    "git-more",
                                    IconName::MoreHorizontal,
                                    cx,
                                )),
                            )
                            .when_some(menu, |d, menu| {
                                d.child(
                                    div()
                                        .absolute()
                                        .top_0()
                                        .left_0()
                                        .child(floating_above(div().pb(space::S2).child(menu))),
                                )
                            }),
                    )
                })
                .into_any_element(),
        )
    }

    /// The actions beside the main one, as menu items.
    pub(super) fn action_entries(&self, cx: &mut Context<Self>) -> Vec<MenuEntry> {
        let weak = cx.weak_entity();
        let Some(Probe::Repo(status)) = self.model.read(cx).repo().and_then(|r| r.probe.as_ref())
        else {
            return Vec::new();
        };
        let m = self.model.read(cx);
        // As the actions' row: with a push over the remote's as the main action, every other.
        let open_main = self.halfway_elsewhere(cx);
        let next = status.next().filter(|_| {
            !open_main
                && m.repo()
                    .and_then(|repo| Self::rewritten_over(repo, &m.repos))
                    .is_none()
        });
        let into = m.copy_into();
        status
            .actions()
            .into_iter()
            .filter(|a| Some(*a) != next)
            .filter(|a| !open_main || *a != Next::Integrate)
            .map(|a| {
                let weak = weak.clone();
                MenuItem::new(next_label(a, into.as_deref()))
                    .icon(next_icon(a))
                    .on_select(move |_, cx| {
                        weak.update(cx, |this, cx| this.act(a, cx)).ok();
                    })
                    .into()
            })
            .collect()
    }
}
