//! What the git panel shows: the folder shown, a menu away from the conversation's others, then
//! its repository; or, without one, a sentence and its action.

use std::path::PathBuf;

use alpaa_engine::git::{Op, Probe};
use alpaa_ui::focus::{focus_ring, note_pointer};
use alpaa_ui::{
    ActiveTheme, Button, ButtonVariant, IconButton, IconName, IconSize, OneLine, StyledExt,
    TextSize, Tooltip, floating, focus_visible, radius, size, space,
};
use gpui::{
    Context, Div, FocusHandle, InteractiveElement, IntoElement, MouseButton, ParentElement, Render,
    Stateful, StatefulInteractiveElement, Styled, Svg, Window, div, prelude::FluentBuilder, svg,
};

use super::{GitPanel, GitPanelEvent, MenuKind};
use crate::model::Repo;
use crate::strings as s;

impl GitPanel {
    fn render_body(
        &self,
        repo: Option<&Repo>,
        folder: Option<&PathBuf>,
        window: &mut Window,
        cx: &Context<Self>,
    ) -> gpui::AnyElement {
        let theme = cx.theme();
        let note = |text: String| {
            div()
                .text_scale(TextSize::Sm)
                .text_color(theme.text_muted)
                .child(text)
        };
        let button = |id: &'static str,
                      label: &'static str,
                      action: fn(&mut GitPanel, &mut Context<GitPanel>),
                      cx: &Context<Self>| {
            div().flex().child(
                Button::new(id, label)
                    .variant(ButtonVariant::Secondary)
                    .small()
                    .on_click(cx.listener(move |this, _, _, cx| action(this, cx))),
            )
        };
        let column = || div().flex().flex_col().gap(space::S3);
        if folder.is_none() {
            let has_conversation = self.model.read(cx).current.is_some();
            return column()
                .child(note(s::git_no_folder().into()))
                .when(has_conversation, |d| {
                    d.child(button(
                        "git-choose-folder",
                        s::git_choose_folder(),
                        |this, cx| this.add_folders(cx),
                        cx,
                    ))
                })
                .into_any_element();
        }
        let change = |cx: &Context<Self>| {
            button(
                "git-change-folder",
                s::git_change_folder(),
                |this, cx| this.change_folder(cx),
                cx,
            )
        };
        // A folder git does not take still has what is left to do in it and its scripts, at the
        // panel's foot as in a repository's view.
        // What is left to do and the project's scripts, out of a repository: the foot's column,
        // which scrolls rather than cut a block.
        let with_scripts = |top: gpui::AnyElement| {
            let Some(foot) = self.render_foot(window, cx) else {
                return top;
            };
            div()
                .flex_1()
                .min_h_0()
                .flex()
                .flex_col()
                .child(top)
                .child(div().flex_1())
                // Its rows' text lines up with the notes above (their padding holds the hover).
                .child(div().mx(-space::S2).min_h_0().flex().flex_col().child(foot))
                .into_any_element()
        };
        match repo.and_then(|r| r.probe.as_ref()) {
            None => div().into_any_element(),
            Some(Probe::Missing) => with_scripts(
                column()
                    .child(note(s::git_missing().into()))
                    .child(change(cx))
                    .into_any_element(),
            ),
            Some(Probe::NoGit) => {
                with_scripts(note(s::git_not_installed().into()).into_any_element())
            }
            // Git's own words: an untrusted folder, a damaged repository... never "make one".
            Some(Probe::Error(text)) => with_scripts(
                column()
                    .child(note(text.clone()))
                    .child(change(cx))
                    .into_any_element(),
            ),
            Some(Probe::NotRepo) => with_scripts(
                column()
                    .child(note(s::git_not_repo().into()))
                    .child(button(
                        "git-init",
                        s::git_init(),
                        |this, cx| this.run(Op::Init, cx),
                        cx,
                    ))
                    .into_any_element(),
            ),
            Some(Probe::Repo(status)) => match repo {
                Some(repo) => self.render_repo(status, repo, window, cx),
                None => div().into_any_element(),
            },
        }
    }

    /// A menu's trigger, a tab stop like a button. A click leaves the focus where it is, and the
    /// tooltip shows only while the menu is closed: open, the menu says it all, and the tooltip
    /// would cover it. Its icons follow its hover through the group named `id`. Disabled, it reads
    /// in the theme's disabled text and answers neither the pointer nor the keyboard.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn menu_trigger(
        &self,
        kind: MenuKind,
        id: &'static str,
        focus: &FocusHandle,
        tooltip: &'static str,
        disabled: bool,
        window: &mut Window,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let theme = cx.theme();
        let open = self.menu_of(kind).is_some();
        let ring = !disabled && focus_visible(cx) && focus.is_focused(window);
        div()
            .id(id)
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .gap(space::S1)
            .h(size::CONTROL_SM)
            .min_w(size::CONTROL_SM)
            .rounded(radius::SM)
            .text_color(if disabled {
                theme.text_faint
            } else {
                theme.text_muted
            })
            .when(open, |d| d.bg(theme.bg_active).text_color(theme.text))
            .when(!disabled, |d| {
                d.group(id)
                    .track_focus(focus)
                    .cursor_pointer()
                    .hover(|d| d.bg(theme.bg_hover).text_color(theme.text))
                    .on_mouse_down(MouseButton::Left, |_, window, cx| {
                        note_pointer(window, cx);
                        window.prevent_default();
                    })
                    .on_click(
                        cx.listener(move |this, _, window, cx| this.toggle_menu(kind, window, cx)),
                    )
                    .when(!open, |d| d.tooltip(Tooltip::text(tooltip)))
            })
            .when(ring, |d| d.child(focus_ring(radius::SM, cx)))
    }

    /// An icon of a menu trigger: quiet, brighter with its trigger's hover.
    pub(super) fn trigger_icon(id: &'static str, icon: IconName, cx: &Context<Self>) -> Svg {
        let theme = cx.theme();
        let bright = theme.text;
        svg()
            .path(icon.path())
            .size(IconSize::Sm.pixels())
            .flex_none()
            .text_color(theme.text_faint)
            .group_hover(id, move |s| s.text_color(bright))
    }

    /// The folder shown, as the trigger of the folders menu: the others, adding, untying.
    fn render_switcher(
        &self,
        name: String,
        window: &mut Window,
        cx: &Context<Self>,
    ) -> gpui::AnyElement {
        let menu = self.menu_of(MenuKind::Folders);
        let id = "git-folders";
        let trigger = self
            .menu_trigger(
                MenuKind::Folders,
                id,
                &self.switcher,
                s::git_folders(),
                false,
                window,
                cx,
            )
            .flex_initial()
            .min_w_0()
            .px(space::S2)
            .text_scale(TextSize::Sm)
            .child(OneLine::new(name))
            .child(Self::trigger_icon(id, IconName::ChevronDown, cx));
        div()
            .relative()
            .min_w_0()
            .flex()
            .child(trigger)
            .when_some(menu, |d, menu| {
                d.child(
                    div()
                        .absolute()
                        .top_full()
                        .left_0()
                        .child(floating(div().pt(space::S1).child(menu))),
                )
            })
            .into_any_element()
    }
}

impl Render for GitPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // Read in place: the repository is borrowed from the model, never copied per frame.
        let cx: &Context<Self> = cx;
        let theme = cx.theme();
        let m = self.model.read(cx);
        let (repo, folder) = (m.repo(), m.folder());
        let title = match &folder {
            Some(f) => self.render_switcher(m.folder_shown_name(f), window, cx),
            None => div()
                .px(space::S2)
                .text_scale(TextSize::Sm)
                .text_color(theme.text_muted)
                .child(s::git())
                .into_any_element(),
        };
        let busy = repo
            .and_then(|r| r.busy.as_ref())
            .is_some_and(|op| *op != Op::Fetch);
        let body = self.render_body(repo, folder.as_ref(), window, cx);
        div()
            .id("git-panel")
            // In a narrow window the panel lies over the conversation: a click or a scroll on it
            // must not reach the composer or the thread underneath.
            .occlude()
            .w(size::SIDE_PANEL)
            .h_full()
            .flex_none()
            .flex()
            .flex_col()
            .gap(space::S3)
            .px(space::S4)
            .pb(space::S4)
            .bg(theme.bg_sidebar)
            .child(
                div()
                    .h(size::CONTROL_MD)
                    .flex()
                    .items_center()
                    .gap(space::S1)
                    .child(div().flex_1().min_w_0().flex().child(title))
                    // Held while an action of the user runs: it would only wait behind it.
                    .when(folder.is_some(), |d| {
                        d.child(
                            IconButton::new("git-refresh", IconName::RefreshCw, s::git_refresh())
                                .disabled(busy)
                                .on_click(cx.listener(|this, _, _, cx| this.refresh(cx))),
                        )
                    })
                    .child(
                        IconButton::new("git-close", IconName::X, s::close())
                            .shortcut("secondary-shift-g")
                            .on_click(cx.listener(|_, _, _, cx| cx.emit(GitPanelEvent::Close))),
                    ),
            )
            .child(body)
            // At the pointer; opened from the keyboard, under the cursor's row (`file_keys`).
            .children(
                self.file_menu
                    .as_ref()
                    .filter(|m| m.at_pointer())
                    .map(|m| m.render()),
            )
    }
}
