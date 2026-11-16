//! The sync with no gesture in the panel (`alpaa_engine::git_sync`): while it works, the main
//! button says its step (Stop above it while a model resolves its conflicts); once it ends, one
//! calm line over the actions says what it came to, its detail a click or a key away (the model
//! that resolved and the files it resolved, which open in the changed lines' view, the files kept
//! both ways, git's or a hook's words), with what acts on it: Undo, the user's own push when the
//! remote asks to sign in. A branch the user rewrote makes the push over the remote's the main
//! action. The setting lives in the folders' menu and the palette.

use alpaa_engine::git::{Op, Probe};
use alpaa_engine::git_sync::{SyncEnd, SyncSaid, Syncing, said};
use alpaa_ui::{
    ActiveTheme, Button, Icon, IconButton, IconName, IconSize, MenuEntry, MenuItem, StyledExt,
    TextSize, radius, space,
};
use gpui::{
    Context, InteractiveElement, IntoElement, ParentElement, SharedString, Styled, div,
    prelude::FluentBuilder,
};

use super::GitPanel;
use crate::model::Repo;
use crate::strings as s;

impl GitPanel {
    /// A copy's paused integration is finished in its main repository's panel.
    pub(super) fn halfway_elsewhere(&self, cx: &Context<Self>) -> bool {
        self.model
            .read(cx)
            .repo()
            .and_then(|repo| repo.synced.as_ref())
            .is_some_and(|end| {
                end.said == SyncSaid::Halfway
                    && end
                        .folder
                        .as_deref()
                        .is_some_and(|folder| Some(folder) != self.shown.as_deref())
            })
    }
    /// A result displayed in a copy still belongs to its main repository. Both panels' work
    /// holds its actions, so an Undo never queues behind an integration it cannot undo yet.
    pub(crate) fn synced_busy(
        repo: &Repo,
        repos: &std::collections::HashMap<std::path::PathBuf, Repo>,
    ) -> bool {
        let busy = |repo: &Repo| {
            repo.busy.as_ref().is_some_and(|op| *op != Op::Fetch)
                || repo.syncing.is_some()
                || repo.resolve.as_ref().is_some_and(crate::model::resolving)
        };
        busy(repo)
            || repo
                .synced
                .as_ref()
                .and_then(|end| end.folder.as_ref())
                .and_then(|folder| repos.get(folder))
                .is_some_and(busy)
    }
    /// What the main button says while a sync works (None: none works).
    pub(super) fn syncing_label(repo: &Repo) -> Option<String> {
        // Allocated: the button's label, once per frame drawn while a sync works (a few words).
        match repo.syncing.as_ref()? {
            Syncing::Phase(alpaa_engine::git::Phase::Pushing) => Some(said::pushing().into()),
            Syncing::Phase(alpaa_engine::git::Phase::Integrating) => {
                Some(said::integrating().into())
            }
            Syncing::Phase(alpaa_engine::git::Phase::Committing) => {
                Some(s::git_resolve_continuing().into())
            }
            Syncing::Phase(_) => Some(said::fetching().into()),
            Syncing::Resolving { at, of, path } => Some(
                said::resolving()
                    .replace("{file}", path.rsplit('/').next().unwrap_or(path))
                    .replace("{at}", &at.to_string())
                    .replace("{of}", &of.to_string()),
            ),
            Syncing::Done(_) | Syncing::Idle => None,
        }
    }

    /// The commit the remote's branch is expected at, when the last sync held the branch as
    /// rewritten: the push over it is then the main action.
    pub fn rewritten_over<'a>(
        repo: &'a Repo,
        repos: &std::collections::HashMap<std::path::PathBuf, Repo>,
    ) -> Option<&'a str> {
        let end = repo.synced.as_deref()?;
        let target = match &end.folder {
            Some(folder) => repos.get(folder)?,
            None => repo,
        };
        // Still apart from the remote's branch: a pull or a reset of the user's since ends it.
        let apart = matches!(
            target.probe.as_ref(),
            Some(alpaa_engine::git::Probe::Repo(st)) if st.ahead > 0 && st.behind > 0
        );
        Some(end)
            .filter(|_| apart)
            .filter(|end| end.said == SyncSaid::Rewritten)
            .and_then(|end| end.over.as_deref())
    }

    /// The folders' menu's entry for the setting, checked while it is on: only for a repository
    /// with a remote that syncs by itself (not a working copy of a1pa's, whose work goes by
    /// Integrate, nor the home folder).
    pub(super) fn sync_entry(&self, cx: &mut Context<Self>) -> Option<MenuEntry> {
        let m = self.model.read(cx);
        let folder = m.folder()?;
        let syncs = matches!(
            m.repos.get(&folder).and_then(|r| r.probe.as_ref()),
            Some(Probe::Repo(st)) if st.remote && !alpaa_engine::git_sync::is_home(&st.root)
        );
        let copy_shown = m
            .current
            .as_deref()
            .and_then(|id| m.meta(id))
            .and_then(|meta| meta.in_copy())
            .is_some_and(|copy| folder.starts_with(&copy.path));
        if !syncs || copy_shown {
            return None;
        }
        let on = m.sync_on(&folder);
        let weak = cx.weak_entity();
        Some(
            MenuItem::new(said::setting())
                .checked(on)
                .on_select(move |_, cx| {
                    weak.update(cx, |this, cx| {
                        // Copied: the menu may live past one choice.
                        let folder = folder.clone();
                        this.model.update(cx, |m, cx| m.set_sync(&folder, !on, cx));
                    })
                    .ok();
                })
                .into(),
        )
    }

    /// A sync's end the panel did not show yet comes with its detail folded.
    pub(super) fn on_synced(&mut self, cx: &Context<Self>) {
        let now = self.model.read(cx).repo().and_then(|r| r.synced.as_ref());
        let seen = self.synced_seen.as_ref().and_then(std::sync::Weak::upgrade);
        if now.map(std::sync::Arc::as_ptr) != seen.as_ref().map(std::sync::Arc::as_ptr) {
            // Shared, weakly: only to know this end again, never to keep it.
            self.synced_seen = now.map(std::sync::Arc::downgrade);
            self.sync_open = false;
        }
    }

    /// How the last sync ended, the last block of the foot (`foot`: over the actions, growing
    /// upward, its column scrolling when the panel lacks height): its line, its detail unfolded
    /// by the chevron, and what acts on it; dismissed by its X.
    pub(super) fn render_synced(&self, cx: &Context<Self>) -> Option<gpui::AnyElement> {
        let folder = self.shown.as_deref()?;
        let repo = self.model.read(cx).repo()?;
        let end = repo.synced.as_deref()?;
        let folder = end.folder.as_deref().unwrap_or(folder);
        let theme = cx.theme();
        let detail = Detail::of(end);
        let unfolds = !detail.is_empty();
        let open = self.sync_open && unfolds;
        let line = said::line(&end.said);
        let busy = Self::synced_busy(repo, &self.model.read(cx).repos);
        let icon = match &end.said {
            s if s.asks() => (IconName::AlertCircle, theme.danger),
            SyncSaid::Changes | SyncSaid::Offline(_) => (IconName::Clock, theme.text_muted),
            _ => (IconName::RefreshCw, theme.text_muted),
        };
        // The files a model resolved, opened against HEAD before the sync: copied into each
        // button's handler (a path and a commit's id).
        let files = open.then(|| {
            end.resolved.iter().map(|path| {
                let (folder, file, against) =
                    (folder.to_path_buf(), path.clone(), end.before.clone());
                // Owned: the button's label (a file's name).
                let name = path.rsplit('/').next().unwrap_or(path).to_string();
                Button::new(SharedString::from(format!("git-synced-{path}")), name)
                    .ghost()
                    .small()
                    .tooltip(s::git_resolved_open().replace("{file}", path))
                    .on_click(cx.listener(move |_, _, _, cx| {
                        cx.emit(super::GitPanelEvent::Diff {
                            folder: folder.clone(),
                            path: file.clone(),
                            against: against.clone(),
                        })
                    }))
            })
        });
        let actions = self.synced_actions(end, busy, cx);
        let line_of = |text: String, mono: bool| {
            div()
                .text_scale(TextSize::Xs)
                .text_color(theme.text_muted)
                // Shared: the theme's font name (a reference count).
                .when(mono, |d| d.font_family(theme.font_mono.clone()))
                .child(text)
        };
        let Detail { by, rest } = detail;
        let chevron = unfolds.then(|| {
            let (chevron, label) = match open {
                true => (IconName::ChevronDown, s::git_synced_less()),
                false => (IconName::ChevronRight, s::git_synced_more()),
            };
            IconButton::new("git-synced-more", chevron, label).on_click(cx.listener(
                |this, _, _, cx| {
                    this.sync_open = !this.sync_open;
                    cx.notify();
                },
            ))
        });
        Some(
            div()
                // Its buttons are in it: one the keyboard reaches brings the block into sight.
                .track_focus(&self.sync_focus)
                .flex()
                .flex_col()
                .gap(space::S1)
                .px(space::S3)
                .py(space::S2)
                .rounded(radius::MD)
                .bg(theme.bg_surface)
                .child(
                    div()
                        .flex()
                        .items_start()
                        .gap(space::S2)
                        .child(
                            div()
                                .pt(space::S1)
                                .child(Icon::new(icon.0).size(IconSize::Sm).color(icon.1)),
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
                                        .pt(space::S1)
                                        .text_scale(TextSize::Sm)
                                        .text_color(theme.text)
                                        .child(line),
                                )
                                .when(open, |d| d.children(by.map(|b| line_of(b, false))))
                                .children(files.map(|files| {
                                    div()
                                        .ml(-space::S3)
                                        .flex()
                                        .flex_wrap()
                                        .gap(space::S1)
                                        .children(files)
                                }))
                                .when(open, |d| {
                                    d.children(rest.into_iter().map(|(t, mono)| line_of(t, mono)))
                                }),
                        )
                        // The detail a click or a key away, when there is one.
                        .children(chevron)
                        .child(
                            IconButton::new("git-synced-dismiss", IconName::X, s::dismiss())
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.sync_open = false;
                                    this.model.update(cx, |m, cx| m.clear_synced(cx));
                                })),
                        ),
                )
                // What acts on it, the box's whole width under the words (a long label stays
                // whole), its icon under their start.
                .when(!actions.is_empty(), |d| {
                    d.child(
                        div()
                            .pl(space::S3)
                            .flex()
                            .flex_wrap()
                            .gap(space::S1)
                            .children(actions),
                    )
                })
                .into_any_element(),
        )
    }

    /// What acts on how a sync ended: Undo (what it does once pushed, said by its tooltip); the
    /// user's own push, which signs in; the settings, when no model could resolve. The push over
    /// a branch the user rewrote is the main action (`rewritten_over`).
    fn synced_actions(&self, end: &SyncEnd, busy: bool, cx: &Context<Self>) -> Vec<Button> {
        // A few buttons, once per frame drawn.
        let mut out = Vec::new();
        if let Some(op) = end.undo.clone() {
            // Owned: the handler keeps the outcome's target after this frame.
            let folder = end.folder.clone();
            let pushed = matches!(&op, Op::Unsync(done) if done.pushed && !done.published);
            out.push(
                Button::new("git-synced-undo", said::undo())
                    .ghost()
                    .small()
                    .icon(IconName::Undo)
                    .when(pushed, |b| b.tooltip(said::undo_pushed()))
                    .disabled(busy)
                    // Shared: the outcome keeps its own (an `Arc` inside).
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.run_synced(op.clone(), folder.as_deref(), cx)
                    })),
            );
        }
        match &end.said {
            SyncSaid::SignIn | SyncSaid::Signs | SyncSaid::Unusual | SyncSaid::Markers => {
                // Owned: the handler keeps the outcome's target after this frame.
                let folder = end.folder.clone();
                // The user's own gesture does what the sync would not: their Pull where commits
                // are signed, their Push otherwise (it signs in, or sends what they saw).
                let (label, op) = match end.said {
                    SyncSaid::Signs => (s::git_pull(), Op::Pull),
                    _ => (s::git_push(), Op::Push),
                };
                out.push(
                    Button::new("git-synced-act", label)
                        .ghost()
                        .small()
                        .icon(match op {
                            Op::Pull => IconName::ArrowDown,
                            _ => IconName::ArrowUp,
                        })
                        .disabled(busy)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.run_synced(op.clone(), folder.as_deref(), cx)
                        })),
                );
            }
            SyncSaid::Unsettled(_) => out.push(
                Button::new("git-synced-settings", s::settings())
                    .ghost()
                    .small()
                    .on_click(|_, window, cx| {
                        window.dispatch_action(Box::new(crate::actions::ShowSettings), cx)
                    }),
            ),
            _ => {}
        }
        out
    }

    /// Every action attached to an outcome targets that outcome's repository explicitly.
    pub(super) fn run_synced(
        &mut self,
        op: Op,
        folder: Option<&std::path::Path>,
        cx: &mut Context<Self>,
    ) {
        match folder {
            Some(folder) => {
                // Owned: the engine's task keeps the target after the click handler ends.
                let folder = folder.to_path_buf();
                self.model.update(cx, |m, cx| m.git_run_at(folder, op, cx));
            }
            None => self.run(op, cx),
        }
    }
}

/// The detail of a sync, in its order: the model that resolved (its files' buttons right
/// under it), then the files kept both ways and git's or a hook's words (in monospace).
struct Detail {
    by: Option<String>,
    rest: Vec<(String, bool)>,
}

impl Detail {
    /// Built once per frame drawn, a few lines.
    fn of(end: &SyncEnd) -> Detail {
        let by = end
            .pick
            .as_ref()
            .filter(|_| !end.resolved.is_empty())
            .map(|p| {
                said::resolved_by().replace("{model}", &crate::connect::model_label(&p.model))
            });
        let mut rest = Vec::with_capacity(end.both.len() + 1);
        for (file, beside) in &end.both {
            rest.push((said::kept(file, beside.as_deref()), false));
        }
        if let Some(words) = &end.words {
            // Owned: the detail keeps git's words, plainly.
            rest.push((alpaa_engine::words::plain(words), true));
        }
        Detail { by, rest }
    }

    fn is_empty(&self) -> bool {
        self.by.is_none() && self.rest.is_empty()
    }
}
