//! The branch's pull request in the git panel, through the forge's own CLI (`alpaa_engine::forge`):
//! its number and title (its page a click away), its state and its checks, the failed ones first;
//! with none, "Create the PR" once the branch is on its remote and level with it, a field its
//! title and description stream into, editable before it is made. Without the forge's CLI, one
//! sentence and the command that installs it.

use alpaa_engine::forge::{CheckState, ForgeError, PrLook, said};
use alpaa_engine::git::{Draft, Failure, Head, Status};
use alpaa_ui::{
    ActiveTheme, Button, ButtonVariant, IconButton, IconName, OneLine, StyledExt, TextAreaEvent,
    TextSize, radius, space,
};
use gpui::{
    AnyElement, ClipboardItem, Context, IntoElement, ParentElement, SharedString, Styled, Window,
    div, prelude::FluentBuilder,
};

use super::GitPanel;
use crate::model::Repo;

/// Checks shown by name under the pull request, the failed and running ones (the others are
/// counted in its line).
const CHECKS: usize = 6;

impl GitPanel {
    /// Asks the forge of the folder shown for its branch's pull request (the network): with each
    /// fetch, on Refresh, after a push.
    pub(super) fn look_pr(&self, cx: &mut Context<Self>) {
        self.model.update(cx, |m, _| m.forge_look());
    }

    /// Whether "Create the PR" is offered: a branch that follows its remote and is level with
    /// it, nothing to commit and nothing running, and the forge says it has no pull request.
    pub(crate) fn pr_offered(status: &Status, repo: &Repo) -> bool {
        status.upstream.is_some()
            && status.ahead == 0
            && status.behind == 0
            && status.changes.is_empty()
            && status.operation.is_none()
            && repo.busy.is_none()
            && matches!(pr_of(status, repo), Some(PrLook::None(_)))
    }

    /// The field of a new pull request opens, and a model writes in it.
    /// What the field held when it closed comes back as it was, and the model writes only into
    /// an empty field.
    pub(super) fn open_pr(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.pr_open = true;
        self.pr_written = None;
        let kept = self.shown.as_ref().and_then(|f| self.pr_texts.remove(f));
        let write = kept.is_none();
        self.pr_field
            .update(cx, |f, cx| f.set_text(kept.unwrap_or_default(), cx));
        self.pr_field.read(cx).focus(window);
        if write {
            self.model.update(cx, |m, cx| m.write_pr(cx));
        }
        cx.notify();
    }

    /// From the palette: the field opens when the panel offers it (nothing else would make sense).
    pub(crate) fn open_pr_offered(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let offered = self.model.read(cx).repo().is_some_and(|r| match &r.probe {
            Some(alpaa_engine::git::Probe::Repo(status)) => Self::pr_offered(status, r),
            _ => false,
        });
        if offered && !self.pr_open {
            self.open_pr(window, cx);
        }
    }

    /// The field closes; what it holds is kept for the folder (AGENTS.md §3.6), unless the pull
    /// request was made from it.
    pub(super) fn close_pr(&mut self, cx: &mut Context<Self>) {
        // Owned: kept past the field, which is emptied.
        let typed = self.pr_field.read(cx).text().to_string();
        // Copied: the map keeps the folder it is for.
        if let Some(folder) = self.shown.clone()
            && !typed.trim().is_empty()
        {
            self.pr_texts.insert(folder, typed);
        }
        self.pr_field.update(cx, |f, cx| f.set_text("", cx));
        self.pr_open = false;
        self.pr_sent = false;
        self.model.update(cx, |m, cx| m.close_pr(cx));
        cx.notify();
    }

    /// "Create": the pull request is made from what the field holds.
    fn send_pr(&mut self, cx: &mut Context<Self>) {
        // Not while the model writes it, nor twice: as the button.
        if self.pr_busy(cx) {
            return;
        }
        // Owned: the engine's task makes it from this text.
        let text = self.pr_field.read(cx).text().trim().to_string();
        if text.is_empty() {
            return;
        }
        self.pr_sent = true;
        self.model.update(cx, |m, cx| m.create_pr(text, cx));
        cx.notify();
    }

    /// The field's own events: what the user types stops the model, Escape stops it first and
    /// closes the field next, Cmd/Ctrl+Enter makes the pull request.
    pub(super) fn on_pr_field(&mut self, ev: &TextAreaEvent, cx: &mut Context<Self>) {
        let writing = self
            .model
            .read(cx)
            .repo()
            .and_then(|r| r.pr_draft.as_ref())
            .is_some_and(crate::model::writing);
        match ev {
            TextAreaEvent::Changed if writing => {
                let now = self.pr_field.read(cx).text();
                if self.pr_written.as_deref() != Some(now) {
                    self.model.update(cx, |m, cx| m.stop_pr(cx));
                }
            }
            TextAreaEvent::Cancel if writing => self.model.update(cx, |m, cx| m.stop_pr(cx)),
            // While it is made, as its Cancel: nothing.
            TextAreaEvent::Cancel if self.pr_busy(cx) => {}
            TextAreaEvent::Cancel => self.close_pr(cx),
            TextAreaEvent::Submit => self.send_pr(cx),
            _ => {}
        }
    }

    /// The folder shown changed in the engine: what the model writes goes in the field while
    /// the user has not typed over it, and a pull request made closes it.
    pub(super) fn on_pr(&mut self, cx: &mut Context<Self>) {
        if !self.pr_open {
            return;
        }
        let (draft, creating, failed) = match self.model.read(cx).repo() {
            // Copied: the text goes in the field and is kept to tell it from the user's.
            Some(r) => (r.pr_draft.clone(), r.pr_creating, r.pr_error.is_some()),
            None => return,
        };
        if self.pr_sent && !creating {
            self.pr_sent = false;
            if !failed {
                self.pr_open = false;
                self.pr_field.update(cx, |f, cx| f.set_text("", cx));
                if let Some(folder) = &self.shown {
                    self.pr_texts.remove(folder);
                }
            }
            return;
        }
        if let Some(Draft::Text(text) | Draft::Done(text)) = draft {
            let typed = self.pr_field.read(cx).text();
            if typed.is_empty() || self.pr_written.as_deref() == Some(typed) {
                self.pr_field.update(cx, |f, cx| f.set_text(&text, cx));
                self.pr_written = Some(text);
            }
        }
    }

    /// The pull request's block, over the changes: its line, its state and checks, its failed
    /// checks by name; or why the forge could not be asked, once the branch is on its remote.
    pub(super) fn render_pr(
        &self,
        status: &Status,
        repo: &Repo,
        cx: &Context<Self>,
    ) -> Option<AnyElement> {
        let theme = cx.theme();
        let faint = |text: String| {
            div()
                .px(space::S2)
                .text_scale(TextSize::Xs)
                .text_color(theme.text_faint)
                .child(text)
        };
        match pr_of(status, repo)? {
            PrLook::Pr(_, pr) => {
                // Owned: each button keeps the page it opens.
                let url = pr.url.clone();
                let mut block = div()
                    .flex()
                    .flex_col()
                    .gap(space::S1)
                    .py(space::S1)
                    .rounded(radius::MD)
                    .bg(theme.bg_surface)
                    .child(
                        div().flex().min_w_0().child(
                            Button::new("git-pr", said::line(pr))
                                .ghost()
                                .small()
                                .icon(IconName::GitPullRequest)
                                .tooltip(said::pr_open_page())
                                .on_click(move |_, _, cx| cx.open_url(&url)),
                        ),
                    )
                    .child(faint(said::summary(pr)));
                let shown = pr
                    .checks
                    .iter()
                    .filter(|c| matches!(c.state, CheckState::Failed | CheckState::Running))
                    .take(CHECKS);
                for c in shown {
                    // Owned: the button keeps the page it opens, and its words.
                    let url = c.url.clone();
                    let label = said::check_line(c);
                    // Allocated: an id that stays with the check, never its place in the list.
                    let id = SharedString::from(format!("git-check-{}", c.name));
                    block = block.child(
                        div().flex().min_w_0().pl(space::S4).child(
                            Button::new(id, label)
                                .ghost()
                                .small()
                                .disabled(url.is_empty())
                                .on_click(move |_, _, cx| cx.open_url(&url)),
                        ),
                    );
                }
                Some(block.into_any_element())
            }
            PrLook::Error(_, e) if status.upstream.is_some() => {
                Some(self.forge_note(e, cx).into_any_element())
            }
            _ => None,
        }
    }

    /// Why the forge could not be asked, in one quiet line; the command that repairs it a click
    /// from the clipboard.
    fn forge_note(&self, e: &ForgeError, cx: &Context<Self>) -> gpui::Div {
        let theme = cx.theme();
        let command = match e {
            ForgeError::Missing(kind) => kind.install(),
            ForgeError::SignedOut(kind) => Some(kind.sign_in()),
            _ => None,
        };
        div()
            .flex()
            .items_start()
            .gap(space::S2)
            .px(space::S2)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_scale(TextSize::Xs)
                    .text_color(theme.text_muted)
                    .child(said::error(e)),
            )
            .when_some(command, |d, command| {
                d.child(
                    IconButton::new("git-forge-copy", IconName::Copy, said::forge_copy()).on_click(
                        move |_, _, cx| {
                            cx.write_to_clipboard(ClipboardItem::new_string(command.to_string()))
                        },
                    ),
                )
            })
    }

    /// The new pull request's field, over the actions, while it is open: its head, the field,
    /// Create and Cancel, and why the last one was not made.
    pub(super) fn render_pr_field(&self, cx: &Context<Self>) -> Option<AnyElement> {
        if !self.pr_open {
            return None;
        }
        let theme = cx.theme();
        let repo = self.model.read(cx).repo();
        let creating = repo.is_some_and(|r| r.pr_creating);
        let writing = repo
            .and_then(|r| r.pr_draft.as_ref())
            .is_some_and(crate::model::writing);
        // Why it was not made, else why the model wrote nothing.
        let error = repo
            .and_then(|r| r.pr_error.as_ref())
            .map(said::error)
            .or_else(|| match repo.and_then(|r| r.pr_draft.as_ref()) {
                Some(Draft::Failed(Failure::Nothing)) => Some(said::pr_nothing().to_string()),
                Some(Draft::Failed(f)) => Some(super::message::failure_line(
                    f,
                    chrono::Utc::now().timestamp_millis(),
                )),
                _ => None,
            });
        let head = if writing {
            said::pr_writing()
        } else {
            said::pr_new()
        };
        Some(
            div()
                .flex()
                .flex_col()
                .gap(space::S2)
                // Its words, and Cancel at their end; Create takes the main button's place
                // (`pr_create_button`), where "Create the PR" was.
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(space::S2)
                        .pl(space::S2)
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .text_scale(TextSize::Xs)
                                .text_color(theme.text_faint)
                                .child(OneLine::new(SharedString::from(head))),
                        )
                        .child(
                            Button::new("git-pr-cancel", said::pr_cancel())
                                .variant(ButtonVariant::Ghost)
                                .small()
                                .disabled(creating)
                                .on_click(cx.listener(|this, _, _, cx| this.close_pr(cx))),
                        ),
                )
                .child(
                    div()
                        .rounded(radius::MD)
                        .bg(theme.bg_surface)
                        .px(space::S3)
                        .py(space::S2)
                        .child(self.pr_field.clone()),
                )
                .when_some(error, |d, text| {
                    d.child(
                        div()
                            .px(space::S2)
                            .text_scale(TextSize::Xs)
                            .text_color(theme.text_muted)
                            .child(text),
                    )
                })
                .into_any_element(),
        )
    }

    /// Whether the field's Create does nothing now: the model writes, or it is being made.
    fn pr_busy(&self, cx: &Context<Self>) -> bool {
        self.model.read(cx).repo().is_some_and(|r| {
            r.pr_creating || r.pr_draft.as_ref().is_some_and(crate::model::writing)
        })
    }

    /// "Create", in the main button's place while the field is open.
    pub(super) fn pr_create_button(&self, cx: &Context<Self>) -> Button {
        let creating = self.model.read(cx).repo().is_some_and(|r| r.pr_creating);
        let empty = self.pr_field.read(cx).text().trim().is_empty();
        Button::new(
            "git-main",
            if creating {
                said::pr_creating()
            } else {
                said::pr_send()
            },
        )
        .primary()
        .small()
        .full_width()
        .icon(IconName::GitPullRequest)
        .shortcut("secondary-enter")
        .busy(creating)
        .disabled(empty || self.pr_busy(cx) && !creating)
        .on_click(cx.listener(|this, _, _, cx| this.send_pr(cx)))
    }
}

/// The pull request the forge last said of the branch checked out: none while another branch is
/// (a look of the new one is on its way).
fn pr_of<'a>(status: &Status, repo: &'a Repo) -> Option<&'a PrLook> {
    match &status.head {
        Head::Branch(b) if repo.pr_branch.as_deref() == Some(b.as_str()) => repo.pr.as_ref(),
        _ => None,
    }
}

/// Whether the forge was last asked about another branch than the one checked out: it is asked
/// again (after a switch, a new branch).
pub(super) fn pr_moved(repo: &Repo) -> bool {
    let Some(alpaa_engine::git::Probe::Repo(status)) = &repo.probe else {
        return false;
    };
    match &status.head {
        Head::Branch(b) => repo.pr.is_some() && repo.pr_branch.as_deref() != Some(b.as_str()),
        _ => false,
    }
}
