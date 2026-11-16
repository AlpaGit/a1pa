//! The global creation choice: a project picks its folder before creating anything, while a
//! conversation keeps the ordinary creation behavior. Closing returns the focus and the draft.

use alpaa_ui::{ActiveTheme, Icon, IconName, IconSize, StyledExt, TextSize, radius, size, space};
use gpui::{
    Context, FocusHandle, InteractiveElement, IntoElement, MouseButton, ParentElement,
    PathPromptOptions, StatefulInteractiveElement, Styled, Window, div, prelude::FluentBuilder,
};

use super::Workspace;
use crate::actions::{ConfirmItem, NextZone, PreviousZone, SelectNextItem, SelectPreviousItem};
use crate::strings as s;

pub(super) struct CreateChoice {
    rows: [FocusHandle; 2],
    restore: Option<FocusHandle>,
    picking: bool,
}

impl Workspace {
    /// Opening this choice creates no conversation and leaves the page underneath in place.
    pub(super) fn open_create(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.close_create(window, cx) {
            return;
        }
        let closed = self.palette.take().is_some()
            | self.close_side(cx)
            | self.close_fresh(cx)
            | self.close_import()
            | self.close_export()
            | self.close_cli_agent();
        if closed {
            self.focus_page(window, cx);
        }
        let choice = CreateChoice {
            rows: [
                cx.focus_handle().tab_stop(true),
                cx.focus_handle().tab_stop(true),
            ],
            restore: window.focused(cx),
            picking: false,
        };
        window.focus(&choice.rows[0]);
        self.create_choice = Some(choice);
        cx.notify();
    }

    /// A dismissal restores the exact previous focus while keeping every composer untouched.
    pub(super) fn close_create(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(choice) = self.create_choice.take() else {
            return false;
        };
        if let Some(restore) = choice.restore {
            window.focus(&restore);
        } else {
            self.focus_page(window, cx);
        }
        cx.notify();
        true
    }

    fn step_create(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(choice) = &self.create_choice {
            let next = usize::from(choice.rows[0].is_focused(window));
            window.focus(&choice.rows[next]);
            cx.stop_propagation();
            cx.notify();
        }
    }

    fn confirm_create(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(choice) = &self.create_choice else {
            return;
        };
        let project = choice.rows[0].is_focused(window);
        self.choose_create(project, window, cx);
        cx.stop_propagation();
    }

    fn choose_create(&mut self, project: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(choice) = self.create_choice.as_mut().filter(|choice| !choice.picking) else {
            return;
        };
        if !project {
            self.close_create(window, cx);
            self.new_conversation(window, cx);
            return;
        }
        choice.picking = true;
        // Shared focus identity: an answer to a closed/reopened choice never creates a thread.
        let ticket = choice.rows[0].clone();
        let picked = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some(s::create_project().into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            let folder = match picked.await {
                Ok(Ok(Some(paths))) => paths.into_iter().next(),
                _ => None,
            };
            this.update_in(cx, |this, window, cx| {
                let Some(choice) = this
                    .create_choice
                    .as_mut()
                    .filter(|choice| choice.rows[0] == ticket)
                else {
                    return;
                };
                choice.picking = false;
                if let Some(folder) = folder {
                    this.close_create(window, cx);
                    this.new_in_project(folder, window, cx);
                    this.follow_panes(window, cx);
                } else {
                    window.focus(&choice.rows[0]);
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    pub(super) fn render_create(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<gpui::AnyElement> {
        let choice = self.create_choice.as_ref()?;
        let theme = cx.theme();
        let rows = [
            (
                IconName::FolderOpen,
                s::create_project(),
                s::create_project_hint(),
            ),
            (
                IconName::MessageSquarePlus,
                s::new_conversation(),
                s::create_conversation_hint(),
            ),
        ];
        let choices = rows
            .into_iter()
            .enumerate()
            .map(|(k, (icon, label, hint))| {
                let focused = choice.rows[k].is_focused(window);
                div()
                    .id(("create-row", k))
                    .track_focus(&choice.rows[k])
                    .w_full()
                    .flex()
                    .items_center()
                    .gap(space::S3)
                    .px(space::S4)
                    .py(space::S3)
                    .rounded(radius::MD)
                    .when(!choice.picking, |d| d.cursor_pointer())
                    .when(focused, |d| d.bg(theme.bg_active))
                    .hover(|d| d.bg(theme.bg_hover))
                    .child(Icon::new(icon).size(IconSize::Md).color(theme.text_muted))
                    .child(
                        div()
                            .min_w_0()
                            .flex_1()
                            .flex()
                            .flex_col()
                            .gap(space::S1)
                            .child(
                                div()
                                    .text_scale(TextSize::Md)
                                    .text_color(theme.text)
                                    .child(label),
                            )
                            .child(
                                div()
                                    .text_scale(TextSize::Sm)
                                    .text_color(theme.text_muted)
                                    .child(hint),
                            ),
                    )
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.choose_create(k == 0, window, cx)
                    }))
            });
        Some(
            div()
                .absolute()
                .inset_0()
                .occlude()
                .flex()
                .items_start()
                .justify_center()
                .pt(size::PALETTE_TOP)
                .px(space::S4)
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, window, cx| {
                        cx.stop_propagation();
                        this.close_create(window, cx);
                    }),
                )
                .child(
                    div()
                        .id("create-choice")
                        .key_context("Overlay CreateChoice")
                        .w(size::PALETTE_WIDTH)
                        .max_w_full()
                        .flex()
                        .flex_col()
                        .gap(space::S2)
                        .p(space::S3)
                        .rounded(radius::LG)
                        .bg(theme.bg_raised)
                        .shadow(theme.floating_shadow())
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_action(cx.listener(|this, _: &SelectNextItem, window, cx| {
                            this.step_create(window, cx)
                        }))
                        .on_action(cx.listener(|this, _: &SelectPreviousItem, window, cx| {
                            this.step_create(window, cx)
                        }))
                        .on_action(cx.listener(|this, _: &NextZone, window, cx| {
                            this.step_create(window, cx)
                        }))
                        .on_action(cx.listener(|this, _: &PreviousZone, window, cx| {
                            this.step_create(window, cx)
                        }))
                        .on_action(cx.listener(|this, _: &ConfirmItem, window, cx| {
                            this.confirm_create(window, cx)
                        }))
                        .child(
                            div()
                                .px(space::S4)
                                .py(space::S1)
                                .text_scale(TextSize::Sm)
                                .text_color(theme.text_muted)
                                .child(s::create_choice()),
                        )
                        .children(choices),
                )
                .into_any_element(),
        )
    }
}
