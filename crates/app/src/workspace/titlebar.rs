//! The title bar: the conversation's title (renamed in place), the repository at a glance, and
//! the window's own buttons where the platform draws none.

use alpaa_engine::git::Probe;
use alpaa_ui::{
    ActiveTheme, Button, IconButton, IconName, IconSize, OneLine, StyledExt, TextSize, Tooltip,
    radius, size, space,
};
use gpui::{
    Context, InteractiveElement, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, Window, div, prelude::FluentBuilder, svg,
};

use super::chrome::{self, MovesWindow};
use super::{Page, Workspace};
use crate::git_panel::{counts, counts_row};
use crate::strings as s;

impl Workspace {
    pub(super) fn render_titlebar(
        &self,
        sidebar: bool,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        // Two colors, copied out of the theme: no copy of the theme itself.
        let (surface, muted) = {
            let theme = cx.theme();
            (theme.bg_surface, theme.text_muted)
        };
        let title: SharedString = {
            let m = self.model.read(cx);
            match self.page {
                Page::Settings => s::settings().into(),
                Page::Trash => s::trash().into(),
                Page::Phone => s::connect_phone().into(),
                Page::Analytics => alpaa_engine::tally::said::title().into(),
                Page::Usage => alpaa_engine::usage::said::title().into(),
                Page::Machine => alpaa_engine::machine::said::title().into(),
                // Copied: the title belongs to the model, read under its borrow; none without a
                // conversation. A file's lines are the conversation's repository's: its title.
                Page::Thread | Page::Diff => m
                    .current
                    .as_ref()
                    .and_then(|id| m.meta(id))
                    .map(|m| SharedString::from(m.title.clone()))
                    .unwrap_or_default(),
            }
        };
        // A handle to the field (a count, not a copy of it), for the element to hold.
        let renaming = self.renaming.as_ref().map(|(_, field, _)| field.clone());
        // Where no button follows (Linux on X11, macOS), the bar keeps its own margin on the
        // right, and the repository's chip none of its own.
        let buttons = chrome::buttons_drawn(window);
        div()
            .id("titlebar")
            .h(size::TITLEBAR)
            .flex_none()
            .flex()
            .items_center()
            .gap(space::S1)
            .pl(space::S3)
            .when(!buttons, |d| d.pr(space::S3))
            .when(!sidebar, |d| {
                d.child(
                    IconButton::new("show-sidebar", IconName::PanelLeft, s::toggle_sidebar())
                        .shortcut("secondary-b")
                        .on_click(
                            cx.listener(|this, _, window, cx| this.set_sidebar(true, window, cx)),
                        ),
                )
                .child(
                    IconButton::new("new-top", IconName::Plus, s::create_choice_action())
                        .menu_open(self.create_choice.is_some())
                        .on_click(cx.listener(|this, _, window, cx| this.open_create(window, cx))),
                )
            })
            // The title's place keeps its width while renaming: nothing to its right moves.
            .child(match renaming {
                // A field, plainly: the title's own place, on a surface.
                Some(field) => div()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .max_w(size::TITLE_FIELD)
                            .px(space::S2)
                            .py(space::S1)
                            .rounded(radius::SM)
                            .bg(surface)
                            .child(field),
                    )
                    .into_any_element(),
                None => div()
                    .id("title")
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .flex()
                    .items_center()
                    .px(space::S2)
                    .moves_window()
                    .on_drop(
                        cx.listener(|this, paths: &gpui::ExternalPaths, window, cx| {
                            // Copied: the paths are the drop's, the join reads them on another thread.
                            this.drop_files(paths.paths().to_vec(), window, cx)
                        }),
                    )
                    .text_scale(TextSize::Sm)
                    .text_color(muted)
                    .child(OneLine::new(title))
                    .into_any_element(),
            })
            .when(self.page == Page::Thread && self.has_branches(cx), |d| {
                d.child(
                    Button::new("conversation-branches", s::branches())
                        .ghost()
                        .small()
                        .tooltip(s::show_branches())
                        .on_click(
                            cx.listener(|this, _, window, cx| this.open_branches(window, cx)),
                        ),
                )
            })
            // A newer version in place, once its notice went: the restart at hand, discreetly.
            .when(
                self.page == Page::Thread
                    && self.update_shown == super::update_notice::UpdateShown::Button,
                |d| {
                    d.child(
                        Button::new("update-ready", alpaa_engine::update::said::ready_short())
                            .ghost()
                            .small()
                            .tooltip(alpaa_engine::update::said::restart_to_update())
                            .on_click(cx.listener(|this, _, _, cx| this.restart_to_update(cx))),
                    )
                },
            )
            .children(self.render_git_chip(buttons, cx))
            .when(self.bench.read(cx).waiting, |d| {
                d.child(
                    alpaa_ui::Button::new("bench-waiting", alpaa_engine::bench::said::waiting())
                        .variant(alpaa_ui::ButtonVariant::Ghost)
                        .on_click(cx.listener(|this, _, window, cx| this.toggle_bench(window, cx))),
                )
            })
            // The room of the conversation shown, only when it has one: opened beside it.
            .when_some(self.room_beside.as_ref(), |d, room| {
                d.child(
                    IconButton::new(
                        "room-toggle",
                        IconName::Users,
                        alpaa_engine::rooms::said::room_beside(),
                    )
                    .selected(room.open)
                    .on_click(cx.listener(|this, _, window, cx| this.toggle_room(window, cx))),
                )
            })
            .child(
                IconButton::new("progress-toggle", IconName::Eye, s::progress_title())
                    .shortcut(crate::progress_panel::TOGGLE_KEYS)
                    .on_click(cx.listener(|this, _, window, cx| this.toggle_progress(window, cx))),
            )
            .child(
                IconButton::new("browser-toggle", IconName::Link, s::browser_toggle())
                    .shortcut(crate::browser_panel::TOGGLE_KEYS)
                    .on_click(cx.listener(|this, _, window, cx| this.toggle_browser(window, cx))),
            )
            .children(chrome::window_buttons(window, cx))
    }

    /// The repository at a glance (the one the git panel shows, when the conversation has
    /// several folders): the branch, what is left to commit, to pull and to push; the tooltip
    /// tells every folder's. Without one, a quiet icon that opens the panel and its proposal.
    /// `buttons`: the window's buttons follow it, kept at a distance.
    fn render_git_chip(&self, buttons: bool, cx: &mut Context<Self>) -> Option<gpui::AnyElement> {
        // Borrowed, as the model and the repository's state: nothing here needs them to last.
        let theme = cx.theme();
        let m = self.model.read(cx);
        m.current.as_ref()?;
        let toggle = cx.listener(|this: &mut Workspace, _: &gpui::ClickEvent, window, cx| {
            this.toggle_git(window, cx)
        });
        let status = m.repo().and_then(|r| match &r.probe {
            Some(Probe::Repo(st)) => Some(st),
            _ => None,
        });
        let Some(st) = status else {
            return Some(
                IconButton::new("git-chip", IconName::GitBranch, s::git())
                    .shortcut("secondary-shift-g")
                    .on_click(toggle)
                    .into_any_element(),
            );
        };
        // Owned by the model's own list (a new one each time it is asked).
        let folders = m.folders();
        let open = self.git.read(cx).is_open();
        // The few counts the chip shows, in their order.
        let todo = counts(st);
        // The tooltip's words, which it keeps: every folder's line when there are several.
        let tooltip = if folders.len() > 1 {
            folders
                .iter()
                .filter_map(|f| {
                    // The folder's name and its line, written once each.
                    let name = m.folder_shown_name(f);
                    match m.repos.get(f).and_then(|r| r.probe.as_ref())? {
                        Probe::Repo(st) => Some(
                            s::git_chip_line()
                                .replace("{folder}", &name)
                                .replace("{branch}", st.head.name())
                                .replace(
                                    "{summary}",
                                    &s::git_summary(st.changes.len(), st.behind, st.ahead),
                                ),
                        ),
                        _ => Some(s::git_chip_no_repo().replace("{folder}", &name)),
                    }
                })
                .collect::<Vec<String>>()
                .join("\n")
        } else {
            s::git_chip().replace("{branch}", st.head.name()).replace(
                "{summary}",
                &s::git_summary(st.changes.len(), st.behind, st.ahead),
            )
        };
        // The whole chip answers the pointer: its icons and counts brighten with its name.
        let group = "git-chip";
        Some(
            div()
                .id("git-chip")
                .group(group)
                .flex()
                .items_center()
                .gap(space::S1)
                .h(size::CONTROL_SM)
                .px(space::S2)
                .when(buttons, |d| d.mr(space::S2))
                .rounded(radius::SM)
                .cursor_pointer()
                .text_scale(TextSize::Xs)
                .text_color(theme.text_muted)
                .when(open, |d| d.bg(theme.bg_active))
                .hover(|d| d.bg(theme.bg_hover).text_color(theme.text))
                .tooltip(Tooltip::with_shortcut(tooltip, "secondary-shift-g"))
                .child(
                    svg()
                        .path(IconName::GitBranch.path())
                        .size(IconSize::Sm.pixels())
                        .flex_none()
                        .text_color(theme.text_faint)
                        .group_hover(group, |s| s.text_color(theme.text)),
                )
                .child(
                    div()
                        .flex()
                        .min_w_0()
                        .max_w(size::MENU_WIDTH)
                        // The branch's name, kept by the line past the model's borrow.
                        .child(OneLine::new(st.head.name().to_string())),
                )
                .when(!todo.is_empty(), |d| {
                    d.child(
                        div()
                            .ml(space::S1)
                            .child(counts_row(&todo, theme, Some(group))),
                    )
                })
                .on_click(toggle)
                .into_any_element(),
        )
    }
}
