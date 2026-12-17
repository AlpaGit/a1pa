//! Panel chrome for `RequestsPanel`: header, orchestrator bar, inline source config, and scroll list.

use std::path::Path;

use alpaa_ui::{
    ActiveTheme, Button, ButtonVariant, IconButton, IconName, IconSize, OneLine, ScrollArea,
    StyledExt, TextSize, floating, radius, size, space,
};
use gpui::{
    Context, Div, InteractiveElement, IntoElement, ParentElement, Render,
    StatefulInteractiveElement, Styled, Window, div, prelude::FluentBuilder, svg,
};

use super::{RequestsEvent, RequestsPanel, TOGGLE_KEYS};
use crate::strings as s;

impl RequestsPanel {
    fn render_head(&self, project: Option<&Path>, cx: &Context<Self>) -> Div {
        let theme = cx.theme();
        let title = match project {
            Some(p) => {
                let name = self.model.read(cx).projects.name(p);
                format!("{name}, {}", s::requests_title())
            }
            None => s::requests_title().to_string(),
        };
        let switcher = div()
            .id("requests-project-switch")
            .relative()
            .flex()
            .flex_1()
            .min_w_0()
            .items_center()
            .gap(space::S1)
            .h(size::CONTROL_SM)
            .px(space::S2)
            .rounded(radius::SM)
            .text_scale(TextSize::Sm)
            .text_color(theme.text)
            .cursor_pointer()
            .hover(|d| d.bg(theme.bg_hover))
            .on_click(cx.listener(|this, _, window, cx| this.toggle_project_menu(window, cx)))
            .child(div().flex_1().min_w_0().child(OneLine::new(title)))
            .child(
                svg()
                    .path(IconName::ChevronDown.path())
                    .size(IconSize::Sm.pixels())
                    .flex_none()
                    .text_color(theme.text_faint),
            );
        // Owned for refresh button closure.
        let refresh_project = project.map(Path::to_path_buf);
        div()
            .h(size::CONTROL_MD)
            .flex()
            .items_center()
            .gap(space::S1)
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .child(switcher)
                    .when_some(
                        self.project_menu.as_ref().map(|m| m.menu.clone()),
                        |d, menu| {
                            d.child(
                                div()
                                    .absolute()
                                    .top_full()
                                    .left_0()
                                    .child(floating(div().pt(space::S1).child(menu))),
                            )
                        },
                    ),
            )
            .child(
                IconButton::new(
                    "requests-refresh",
                    IconName::RefreshCw,
                    s::requests_refresh(),
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.model
                        .read(cx)
                        .engine
                        .refresh_requests(refresh_project.clone());
                })),
            )
            .child(
                IconButton::new(
                    "requests-config",
                    IconName::Settings,
                    s::requests_settings(),
                )
                .on_click(cx.listener(|this, _, _, cx| this.toggle_config(cx))),
            )
            .child(
                IconButton::new("requests-close", IconName::X, s::close())
                    .shortcut(TOGGLE_KEYS)
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(RequestsEvent::Close))),
            )
    }

    fn render_orchestrator(&self, project: &Path, cx: &Context<Self>) -> Div {
        let theme = cx.theme();
        let m = self.model.read(cx);
        let state = m.projects.state(project);
        let orch = state.orchestrator.as_deref().and_then(|id| {
            m.meta(id)
                .filter(|meta| meta.trashed.is_none())
                .map(|meta| {
                    let title = meta.title.trim();
                    let label = if title.is_empty() {
                        s::untitled().to_string()
                    } else {
                        // Owned: shown in OneLine.
                        title.to_string()
                    };
                    (id.to_string(), label)
                })
        });
        let auto_on = !state.requests_auto_relay_off;
        let has_current = m.current.is_some();
        div()
            .flex()
            .flex_col()
            .gap(space::S1)
            .rounded(radius::MD)
            .bg(theme.bg_surface)
            .px(space::S3)
            .py(space::S2)
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(space::S2)
                    .child(
                        div()
                            .text_scale(TextSize::Xs)
                            .text_color(theme.text_faint)
                            .child(s::requests_orchestrator()),
                    )
                    .child(
                        Button::new(
                            "requests-auto-relay",
                            if auto_on {
                                s::requests_auto_relay_on()
                            } else {
                                s::requests_auto_relay_off()
                            },
                        )
                        .variant(ButtonVariant::Ghost)
                        .small()
                        .on_click(cx.listener(|this, _, _, cx| this.toggle_auto_relay(cx))),
                    ),
            )
            .child(match orch {
                Some((id, label)) => div()
                    .id("requests-open-orch")
                    .flex()
                    .items_center()
                    .gap(space::S1)
                    .cursor_pointer()
                    .text_scale(TextSize::Sm)
                    .text_color(theme.text)
                    .hover(|d| d.text_color(theme.accent))
                    .on_click(cx.listener(move |_, _, _, cx| {
                        cx.emit(RequestsEvent::Open(id.clone()));
                    }))
                    .child(
                        svg()
                            .path(IconName::Users.path())
                            .size(IconSize::Sm.pixels())
                            .flex_none()
                            .text_color(theme.text_muted),
                    )
                    .child(div().flex_1().min_w_0().child(OneLine::new(label)))
                    .into_any_element(),
                None => div()
                    .flex()
                    .flex_col()
                    .items_start()
                    .gap(space::S2)
                    .child(
                        div()
                            .w_full()
                            .text_scale(TextSize::Xs)
                            .text_color(theme.text_muted)
                            .child(s::requests_no_orchestrator()),
                    )
                    .when(has_current, |d| {
                        d.child(
                            Button::new("requests-link-orch", s::requests_link_current())
                                .variant(ButtonVariant::Secondary)
                                .small()
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.link_current_as_orchestrator(cx);
                                })),
                        )
                    })
                    .into_any_element(),
            })
    }

    fn render_config(&self, project: &Path, cx: &Context<Self>) -> Div {
        let theme = cx.theme();
        let board = self.board(project, cx);
        let auto_url = board.is_some_and(|b| b.from_file);
        let auto_tok = board.is_some_and(|b| b.token_from_file);
        div()
            .flex()
            .flex_col()
            .gap(space::S2)
            .rounded(radius::MD)
            .bg(theme.bg_surface)
            .px(space::S3)
            .py(space::S2)
            .when(board.is_none(), |d| {
                d.child(
                    div()
                        .text_scale(TextSize::Xs)
                        .text_color(theme.text_muted)
                        .child(s::requests_unconfigured()),
                )
            })
            .when(auto_url, |d| {
                d.child(
                    div()
                        .text_scale(TextSize::Xs)
                        .text_color(theme.text_muted)
                        .child(s::requests_auto_source()),
                )
            })
            .child(
                div()
                    .rounded(radius::SM)
                    .bg(theme.bg_app)
                    .px(space::S2)
                    .py(space::S1)
                    .child(self.url_field.clone()),
            )
            .when(auto_tok, |d| {
                d.child(
                    div()
                        .text_scale(TextSize::Xs)
                        .text_color(theme.text_faint)
                        .child(s::requests_token_from_file()),
                )
            })
            .child(
                div()
                    .rounded(radius::SM)
                    .bg(theme.bg_app)
                    .px(space::S2)
                    .py(space::S1)
                    .child(self.token_field.clone()),
            )
            .child(
                div().flex().justify_end().child(
                    Button::new("requests-save-cfg", s::requests_save())
                        .small()
                        .on_click(cx.listener(|this, _, _, cx| this.save_config(cx))),
                ),
            )
    }
}

impl Render for RequestsPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let project = self.project(cx);
        let board = project.as_deref().and_then(|p| self.board(p, cx)).cloned();
        let show_cfg = self.configuring || board.is_none();
        div()
            .id("requests-panel")
            .occlude()
            .track_focus(&self.focus)
            .w(size::SIDE_PANEL)
            .h_full()
            .flex_none()
            .flex()
            .flex_col()
            .gap(space::S3)
            .px(space::S4)
            .pb(space::S4)
            .bg(theme.bg_sidebar)
            .child(self.render_head(project.as_deref(), cx))
            .when_some(project.as_deref(), |d, p| {
                d.child(self.render_orchestrator(p, cx))
            })
            .when_some(project.as_deref().filter(|_| show_cfg), |d, p| {
                d.child(self.render_config(p, cx))
            })
            .when_some(board.as_ref().and_then(|b| b.error.as_deref()), |d, err| {
                d.child(
                    div()
                        .rounded(radius::SM)
                        .bg(theme.bg_surface)
                        .px(space::S2)
                        .py(space::S1)
                        .text_scale(TextSize::Xs)
                        .text_color(theme.warning)
                        .child(err.to_string()),
                )
            })
            .child(
                div().flex_1().min_h_0().flex().flex_col().child(
                    ScrollArea::new("requests-list").child(match (&project, &board) {
                        (Some(p), Some(b)) => self.render_tasks(p, b, window, cx),
                        (Some(_), None) => div().into_any_element(),
                        (None, _) => div()
                            .py(space::S4)
                            .text_scale(TextSize::Sm)
                            .text_color(theme.text_muted)
                            .child(s::requests_empty())
                            .into_any_element(),
                    }),
                ),
            )
    }
}
