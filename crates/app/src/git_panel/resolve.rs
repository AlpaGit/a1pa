//! Conflicts a model resolves from the panel: while the repository is in conflict, the main
//! action is "Resolve conflicts"; while it runs, the button says the file it is at, and Escape,
//! typing in the commit field or Stop (just above the button) end it (what is resolved stays);
//! once it ends, a calm line says how, each file resolved opens in the changed lines' view, each
//! file left says why, and Undo (there, and in the window's notice) puts back what the resolution
//! changed, conflicts and markers included; refused (a branch moved since), the outcome stays for
//! Undo to be tried again. Nothing goes in the conversation.

use std::path::Path;

use alpaa_engine::git::{Failure, Op};
use alpaa_engine::resolve::{Left, Resolved, Resolving};
use alpaa_ui::{
    ActiveTheme, Button, Icon, IconButton, IconName, IconSize, StyledExt, TextSize, radius, space,
};
use gpui::{
    App, Context, IntoElement, ParentElement, SharedString, Styled, div, prelude::FluentBuilder,
};

use super::message::failure_line;
use super::{GitPanel, GitPanelEvent};
use crate::model::{Repo, resolving};
use crate::strings as s;

/// The files left that are named, each with why; the others are counted.
const LEFT_NAMED: usize = 5;

impl GitPanel {
    /// Whether a model resolves the conflicts of the folder shown now, from the panel.
    pub fn resolving(&self, cx: &App) -> bool {
        self.model
            .read(cx)
            .repo()
            .and_then(|r| r.resolve.as_ref())
            .is_some_and(resolving)
    }

    /// Whether a model resolves them, from the panel or for a sync: what a Stop of the user's
    /// (its button, Escape, the palette) stops. Typing in the commit field stops only the
    /// panel's own: nobody waits on a sync's, and the user's message is no stop of it.
    pub fn any_resolving(&self, cx: &App) -> bool {
        self.resolving(cx)
            || self.model.read(cx).repo().is_some_and(|r| {
                matches!(
                    r.syncing,
                    Some(alpaa_engine::git_sync::Syncing::Resolving { .. })
                )
            })
    }

    /// Whether a sync works in the repository shown at a step its Stop reaches: fetching,
    /// pushing (a long pre-push hook), resolving; not while it integrates or its operation goes
    /// on, which nothing stops halfway. Escape stops only its resolution: a sync runs by itself, and Escape is the
    /// composer's Stop too.
    pub fn sync_stoppable(&self, cx: &App) -> bool {
        use alpaa_engine::git::Phase;
        use alpaa_engine::git_sync::Syncing;
        self.model.read(cx).repo().is_some_and(|r| {
            (r.busy.as_ref() == Some(&Op::Integrate) && r.syncing.is_none())
                || matches!(
                    r.syncing,
                    Some(
                        Syncing::Phase(Phase::Pulling | Phase::Pushing) | Syncing::Resolving { .. }
                    )
                )
        })
    }

    /// Whether a sync works in the repository shown, at any step: its Stop keeps its place all
    /// along (disabled while the operation goes on), nothing above it moves between steps.
    pub fn syncing(&self, cx: &App) -> bool {
        use alpaa_engine::git_sync::Syncing;
        self.model.read(cx).repo().is_some_and(|r| {
            (r.busy.as_ref() == Some(&Op::Integrate) && r.syncing.is_none())
                || matches!(
                    r.syncing,
                    Some(Syncing::Phase(_) | Syncing::Resolving { .. })
                )
        })
    }

    /// Stops the resolution running: what is resolved stays (Undo takes it back); a sync's,
    /// at any step it is at, takes its integration back.
    pub fn stop_resolving(&mut self, cx: &mut Context<Self>) {
        if self.any_resolving(cx) || self.sync_stoppable(cx) {
            self.model.update(cx, |m, cx| m.stop_resolving(cx));
        }
    }

    /// Whether "Resolve conflicts" can run now: the repository shown is in conflict and nothing
    /// else runs on it (a sync resolves its own).
    pub fn can_resolve(&self, cx: &App) -> bool {
        self.model.read(cx).repo().is_some_and(|r| {
            r.busy
                .as_ref()
                .is_none_or(|op| *op == Op::Fetch)
                && r.syncing.is_none()
                && !r.resolve.as_ref().is_some_and(resolving)
                && matches!(&r.probe, Some(alpaa_engine::git::Probe::Repo(st)) if st.conflicts() > 0)
        })
    }

    /// The main action in conflict: a model resolves them.
    pub fn resolve(&mut self, cx: &mut Context<Self>) {
        if self.can_resolve(cx) {
            self.model.update(cx, |m, cx| m.resolve_conflicts(cx));
        }
    }

    /// A resolution just ended in `folder`: said once by the window's notice, with Undo when it
    /// changed something.
    pub(super) fn on_resolved(&mut self, folder: &Path, cx: &mut Context<Self>) {
        let said = {
            let m = self.model.read(cx);
            match m.repos.get(folder) {
                Some(Repo {
                    resolve: Some(Resolving::Done(done)),
                    resolve_at: Some(at),
                    ..
                }) if self.announced != Some(*at) => {
                    // Shared, not copied: the undo holds the kept state (an `Arc`).
                    Some((*at, summary(done), done.undo.clone()))
                }
                _ => None,
            }
        };
        let Some((at, text, undo)) = said else {
            return;
        };
        self.announced = Some(at);
        if let Some(undo) = undo {
            cx.emit(GitPanelEvent::Undoable {
                text,
                // Owned: the window's notice keeps the folder for its Undo.
                folder: folder.to_path_buf(),
                undo,
            });
        }
    }

    /// An Undo of a resolution just refused in `folder` while the panel is closed: said once by
    /// the window's notice (open, the panel says it above the outcome).
    pub(super) fn on_refused(&mut self, folder: &Path, cx: &mut Context<Self>) {
        let said = {
            let m = self.model.read(cx);
            match m.repos.get(folder) {
                Some(Repo {
                    refused_at: Some(at),
                    error: Some(e),
                    ..
                }) if self.refusal_said.is_none_or(|said| said < *at) => {
                    Some((*at, super::rows::error_text(e)))
                }
                _ => None,
            }
        };
        let Some((at, text)) = said else {
            return;
        };
        self.refusal_said = Some(at);
        if !self.open {
            cx.emit(GitPanelEvent::Refused {
                text,
                // Owned: the window's notice keeps the folder.
                folder: folder.to_path_buf(),
            });
        }
    }

    /// How the last resolution ended, under the operation: what was resolved and by which model,
    /// what is left and why, each file resolved a button that opens its lines, and Undo.
    pub(super) fn render_resolved(
        &self,
        repo: &Repo,
        folder: &Path,
        cx: &Context<Self>,
    ) -> Option<gpui::AnyElement> {
        let Some(Resolving::Done(done)) = &repo.resolve else {
            return None;
        };
        let theme = cx.theme();
        let more = details(done);
        // The files opened against the side they were resolved from: shares of what the
        // outcome holds, copied into each button's handler (a path and a commit's id).
        let files = done.files.iter().map(|path| {
            let (folder, file, against) = (folder.to_path_buf(), path.clone(), done.before.clone());
            // Owned: the button's label (a file's name).
            let name = path.rsplit('/').next().unwrap_or(path).to_string();
            Button::new(SharedString::from(format!("git-resolved-{path}")), name)
                .ghost()
                .small()
                .tooltip(s::git_resolved_open().replace("{file}", path))
                .on_click(cx.listener(move |_, _, _, cx| {
                    cx.emit(GitPanelEvent::Diff {
                        folder: folder.clone(),
                        path: file.clone(),
                        against: against.clone(),
                    })
                }))
        });
        // Shared, not copied: the undo holds the kept state (an `Arc`). Not twice at once: it
        // waits while an action runs (its own, until it went through or was refused).
        let busy = repo.busy.as_ref().is_some_and(|op| *op != Op::Fetch);
        let undo = done.undo.clone().map(|op| {
            Button::new("git-resolved-undo", s::undo())
                .ghost()
                .small()
                .icon(IconName::Undo)
                .disabled(busy)
                .on_click(cx.listener(move |this, _, _, cx| {
                    // Shared again for the notice, which no longer offers it.
                    cx.emit(GitPanelEvent::Undone(op.clone()));
                    this.run(op.clone(), cx);
                }))
        });
        // What only the user can repair has its action at hand: the settings.
        let settings = matches!(
            done.failure,
            Some(Failure::NoConnector | Failure::SignedOut(_) | Failure::Credit(_))
        )
        .then(|| {
            Button::new("git-resolved-settings", s::settings())
                .ghost()
                .small()
                .on_click(|_, window, cx| {
                    window.dispatch_action(Box::new(crate::actions::ShowSettings), cx)
                })
        });
        let actions = undo.is_some() || settings.is_some();
        Some(
            div()
                .flex()
                .items_start()
                .gap(space::S2)
                .px(space::S3)
                .py(space::S2)
                .rounded(radius::MD)
                .bg(theme.bg_surface)
                .child(
                    div().pt(space::S1).child(
                        Icon::new(IconName::Sparkles)
                            .size(IconSize::Sm)
                            .color(theme.text_muted),
                    ),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(space::S1)
                        .child(
                            div()
                                .text_scale(TextSize::Sm)
                                .text_color(theme.text)
                                .child(summary(done)),
                        )
                        .children(more.into_iter().map(|m| {
                            div()
                                .text_scale(TextSize::Xs)
                                .text_color(theme.text_muted)
                                .child(m)
                        }))
                        // The files, then what acts on the outcome, each on its own row. The
                        // buttons' own padding hangs into the margin: their words line up with
                        // the lines above.
                        .when(!done.files.is_empty(), |d| {
                            d.child(
                                div()
                                    .ml(-space::S3)
                                    .flex()
                                    .flex_wrap()
                                    .gap(space::S1)
                                    .children(files),
                            )
                        })
                        .when(actions, |d| {
                            d.child(
                                div()
                                    .ml(-space::S3)
                                    .flex()
                                    .flex_wrap()
                                    .gap(space::S1)
                                    .children(undo)
                                    .children(settings),
                            )
                        }),
                )
                .child(
                    IconButton::new("git-resolved-dismiss", IconName::X, s::dismiss()).on_click(
                        cx.listener(|this, _, _, cx| {
                            this.model.update(cx, |m, cx| m.clear_resolved(cx));
                        }),
                    ),
                )
                .into_any_element(),
        )
    }
}

/// What the main button says while a model resolves.
pub(super) fn resolving_label(r: &Resolving) -> String {
    match r {
        Resolving::File { at, of, path, .. } => s::git_resolving_file()
            .replace("{file}", path.rsplit('/').next().unwrap_or(path))
            .replace("{at}", &at.to_string())
            .replace("{of}", &of.to_string()),
        Resolving::Continuing(_) => s::git_resolve_continuing().to_string(),
        Resolving::Asked | Resolving::Done(_) => s::git_resolving().to_string(),
    }
}

/// The first line of how it ended: the conflicts resolved and by which model; nothing resolved,
/// why.
pub(super) fn summary(done: &Resolved) -> String {
    if !done.files.is_empty() {
        let model = done
            .pick
            .as_ref()
            .map_or_else(String::new, |p| crate::connect::model_label(&p.model));
        let line = match done.conflicts {
            1 => s::git_resolved_one().to_string(),
            n => s::git_resolved_many().replace("{n}", &n.to_string()),
        };
        return line.replace("{model}", &model);
    }
    match &done.failure {
        Some(f) => failure_text(f),
        None if done.stopped => s::git_resolve_stopped().to_string(),
        None => s::git_resolve_none().to_string(),
    }
}

/// The lines that follow the first: why it stopped, what is left and why, git's words if the
/// operation did not go on; none when all went through.
fn details(done: &Resolved) -> Vec<String> {
    // A few lines, built once per frame drawn.
    let mut out: Vec<String> = Vec::new();
    if !done.files.is_empty() {
        if let Some(f) = &done.failure {
            out.push(failure_text(f));
        } else if done.stopped {
            out.push(s::git_resolve_stopped().to_string());
        }
    }
    let left = done.left.len();
    if left > 0 {
        out.push(match left {
            1 => s::git_resolve_left_one().to_string(),
            n => s::git_resolve_left_many().replace("{n}", &n.to_string()),
        });
        for (path, why) in done.left.iter().take(LEFT_NAMED) {
            out.push(
                s::git_resolve_left_file()
                    .replace("{file}", path)
                    .replace("{why}", &left_text(why)),
            );
        }
        if left > LEFT_NAMED {
            out.push(s::git_resolve_left_more().replace("{n}", &(left - LEFT_NAMED).to_string()));
        }
    }
    if let Some(Err(e)) = &done.continued {
        out.push(super::rows::error_text(e));
    }
    out
}

/// Why a file stays in conflict, in a few words.
fn left_text(why: &Left) -> String {
    match why {
        Left::Binary => s::git_left_binary().to_string(),
        Left::Encoding => s::git_left_encoding().to_string(),
        Left::Unreadable => s::git_left_unreadable().to_string(),
        Left::NoBlocks => s::git_left_no_blocks().to_string(),
        Left::TooLarge => s::git_left_too_large().to_string(),
        Left::Unresolved => s::git_left_unresolved().to_string(),
        Left::Changed => s::git_left_changed().to_string(),
        Left::Stopped => s::git_left_stopped().to_string(),
        // Git's words and the model's, plainly.
        Left::Git(e) => alpaa_engine::words::plain(e),
        Left::Refused(why) if why.is_empty() => s::git_left_refused_plain().to_string(),
        Left::Refused(why) => {
            s::git_left_refused().replace("{why}", &alpaa_engine::words::plain(why))
        }
    }
}

/// Why it could not go on, in the user's words: the commit message's, except where they name it.
fn failure_text(f: &Failure) -> String {
    match f {
        Failure::NoConnector => s::git_resolve_no_connector().to_string(),
        Failure::SignedOut(name) => s::git_resolve_signed_out().replace("{account}", name),
        f => failure_line(f, chrono::Utc::now().timestamp_millis()),
    }
}
