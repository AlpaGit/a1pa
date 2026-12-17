//! Request rows for `RequestsPanel`: pending (`todo`) list, collapsible in-progress (`doing`)
//! section, per-request local model picker, technical rephrase controls, and Prepare / Send / Drop.

use std::path::Path;

use alpaa_engine::requests::{ProjectRequests, RequestItem};
use alpaa_ui::{
    ActiveTheme, Button, ButtonVariant, IconName, IconSize, OneLine, StyledExt, TextSize, floating,
    radius, size, space,
};
use gpui::{
    AnyElement, Context, InteractiveElement, IntoElement, ParentElement,
    StatefulInteractiveElement, Styled, Window, div, prelude::FluentBuilder, svg,
};

use super::{RequestsEvent, RequestsPanel};
use crate::strings as s;

impl RequestsPanel {
    pub(super) fn render_tasks(
        &self,
        project: &Path,
        board: &ProjectRequests,
        window: &Window,
        cx: &Context<Self>,
    ) -> AnyElement {
        let theme = cx.theme();
        let pending: Vec<&RequestItem> = board.tasks.iter().filter(|t| t.state == "todo").collect();
        let doing: Vec<&RequestItem> = board.tasks.iter().filter(|t| t.state == "doing").collect();

        if pending.is_empty() && doing.is_empty() {
            return div()
                .py(space::S4)
                .text_scale(TextSize::Sm)
                .text_color(theme.text_muted)
                .child(s::requests_empty())
                .into_any_element();
        }

        let mut col = div().flex().flex_col().gap(space::S2);
        if !pending.is_empty() {
            col = col.child(
                div()
                    .text_scale(TextSize::Xs)
                    .text_color(theme.text_faint)
                    .child(
                        s::requests_pending_section().replace("{n}", &pending.len().to_string()),
                    ),
            );
            for item in pending {
                col = col.child(self.render_row(project, item, false, window, cx));
            }
        }
        if !doing.is_empty() {
            let toggle_label = s::requests_doing_section().replace("{n}", &doing.len().to_string());
            col = col.child(
                div()
                    .id("requests-toggle-doing")
                    .pt(space::S2)
                    .flex()
                    .items_center()
                    .gap(space::S1)
                    .cursor_pointer()
                    .text_scale(TextSize::Xs)
                    .text_color(theme.text_faint)
                    .hover(|d| d.text_color(theme.text_muted))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.show_doing = !this.show_doing;
                        cx.notify();
                    }))
                    .child(
                        svg()
                            .path(if self.show_doing {
                                IconName::ChevronDown.path()
                            } else {
                                IconName::ChevronRight.path()
                            })
                            .size(IconSize::Xs.pixels())
                            .flex_none(),
                    )
                    .child(toggle_label),
            );
            if self.show_doing {
                for item in doing {
                    col = col.child(self.render_row(project, item, true, window, cx));
                }
            }
        }
        col.into_any_element()
    }

    fn render_row(
        &self,
        project: &Path,
        item: &RequestItem,
        in_progress: bool,
        _window: &Window,
        cx: &Context<Self>,
    ) -> AnyElement {
        let theme = cx.theme();
        let unfolded = self.unfolded == Some(item.id);
        let subtitle = match &item.f11 {
            Some(f11) if f11.occurrences > 1 => {
                format!("F11 x{}, #{}", f11.occurrences, f11.report_id)
            }
            Some(f11) => format!("F11 #{}", f11.report_id),
            None => item.author.clone(),
        };
        // Cloned for click handler.
        let p_click = project.to_path_buf();
        let item_click = item.clone();
        let head = div()
            .id(("request-row", item.id as usize))
            .flex()
            .items_start()
            .gap(space::S2)
            .px(space::S2)
            .py(space::S1)
            .min_h(size::HIT_MIN)
            .rounded(radius::SM)
            .cursor_pointer()
            .when(unfolded, |d| d.bg(theme.bg_active))
            .when(!unfolded, |d| d.hover(|d| d.bg(theme.bg_hover)))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.select_item(&p_click, &item_click, cx);
            }))
            .child(
                svg()
                    .mt(space::S1)
                    .path(if in_progress {
                        IconName::Pencil.path()
                    } else if item.f11.is_some() {
                        IconName::Flag.path()
                    } else {
                        IconName::Mail.path()
                    })
                    .size(IconSize::Sm.pixels())
                    .flex_none()
                    .text_color(if in_progress {
                        theme.text_muted
                    } else {
                        theme.text
                    }),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .flex()
                            .gap(space::S1)
                            .text_scale(TextSize::Sm)
                            .child(
                                div()
                                    .flex_none()
                                    .text_color(theme.text_faint)
                                    .child(format!("#{}", item.id)),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .text_color(if in_progress {
                                        theme.text_muted
                                    } else {
                                        theme.text
                                    })
                                    .child(OneLine::new(item.title.clone())),
                            ),
                    )
                    .when(!subtitle.is_empty(), |d| {
                        d.child(
                            div()
                                .text_scale(TextSize::Xs)
                                .text_color(theme.text_faint)
                                .child(OneLine::new(subtitle)),
                        )
                    }),
            );

        if !unfolded {
            return head.into_any_element();
        }

        let model_label = self.picks.get(&item.id).map_or_else(
            || s::requests_model_default().to_string(),
            |(_, l)| l.clone(),
        );
        let is_rephrasing = self.rephrasing.as_ref().is_some_and(|(p, _)| p == project);
        let discord_url = item
            .f11
            .as_ref()
            .and_then(|f| f.discord_url.clone())
            .filter(|u| !u.is_empty());

        let (p_model, i_model) = (project.to_path_buf(), item.clone());
        let (p_rephrase, i_rephrase) = (project.to_path_buf(), item.clone());
        let (p_prep, i_prep) = (project.to_path_buf(), item.clone());
        let (p_send, i_send) = (project.to_path_buf(), item.clone());
        let p_drop = project.to_path_buf();
        let req_id = item.id;

        div()
            .flex()
            .flex_col()
            .gap(space::S2)
            .rounded(radius::MD)
            .bg(theme.bg_surface)
            .pb(space::S2)
            .child(head)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(space::S2)
                    .px(space::S2)
                    .when_some(discord_url, |d, url| {
                        d.child(
                            div()
                                .id(("request-discord", req_id as usize))
                                .flex()
                                .items_center()
                                .gap(space::S1)
                                .cursor_pointer()
                                .text_scale(TextSize::Xs)
                                .text_color(theme.accent)
                                .on_click(move |_, _, cx| cx.open_url(&url))
                                .child(
                                    svg()
                                        .path(IconName::ExternalLink.path())
                                        .size(IconSize::Xs.pixels())
                                        .flex_none(),
                                )
                                .child(s::requests_open_discord()),
                        )
                    })
                    .child(
                        div()
                            .relative()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(space::S2)
                            .child(
                                div()
                                    .text_scale(TextSize::Xs)
                                    .text_color(theme.text_faint)
                                    .child(s::requests_model_label()),
                            )
                            .child(
                                div()
                                    .id(("request-model", req_id as usize))
                                    .flex()
                                    .flex_1()
                                    .min_w_0()
                                    .items_center()
                                    .justify_between()
                                    .gap(space::S1)
                                    .px(space::S2)
                                    .py(space::S1)
                                    .rounded(radius::SM)
                                    .bg(theme.bg_app)
                                    .cursor_pointer()
                                    .text_scale(TextSize::Xs)
                                    .text_color(theme.text)
                                    .hover(|d| d.bg(theme.bg_hover))
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        this.toggle_model_menu(
                                            p_model.clone(),
                                            i_model.clone(),
                                            window,
                                            cx,
                                        );
                                    }))
                                    .child(
                                        div().flex_1().min_w_0().child(OneLine::new(model_label)),
                                    )
                                    .child(
                                        svg()
                                            .path(IconName::ChevronDown.path())
                                            .size(IconSize::Xs.pixels())
                                            .flex_none()
                                            .text_color(theme.text_faint),
                                    ),
                            )
                            .when_some(
                                self.model_menu.as_ref().map(|m| m.menu.clone()),
                                |d, menu| {
                                    d.child(
                                        div()
                                            .absolute()
                                            .top_full()
                                            .right_0()
                                            .child(floating(div().pt(space::S1).child(menu))),
                                    )
                                },
                            ),
                    )
                    .child(
                        div()
                            .rounded(radius::SM)
                            .bg(theme.bg_app)
                            .px(space::S2)
                            .py(space::S1)
                            .child(self.draft_field.clone()),
                    )
                    .when_some(self.rephrase_err.as_deref(), |d, err| {
                        d.child(
                            div()
                                .text_scale(TextSize::Xs)
                                .text_color(theme.warning)
                                .child(err.to_string()),
                        )
                    })
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .items_center()
                            .gap(space::S1)
                            .child(
                                Button::new(
                                    ("request-prepare", req_id as usize),
                                    s::requests_prepare(),
                                )
                                .small()
                                .on_click(cx.listener(
                                    move |this, _, _, cx| {
                                        let text = this.current_draft(&p_prep, &i_prep, cx);
                                        let pick = this.picks.get(&req_id).map(|(p, _)| p.clone());
                                        cx.emit(RequestsEvent::Prepare {
                                            project: p_prep.clone(),
                                            id: req_id,
                                            pick,
                                            text,
                                        });
                                    },
                                )),
                            )
                            .child(
                                Button::new(("request-send", req_id as usize), s::requests_send())
                                    .icon(IconName::Play)
                                    .variant(ButtonVariant::Secondary)
                                    .small()
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        let text = this.current_draft(&p_send, &i_send, cx);
                                        let pick = this.picks.get(&req_id).map(|(p, _)| p.clone());
                                        cx.emit(RequestsEvent::Send {
                                            project: p_send.clone(),
                                            id: req_id,
                                            pick,
                                            text,
                                        });
                                    })),
                            )
                            .child(if is_rephrasing {
                                Button::new(
                                    ("request-stop-rephrase", req_id as usize),
                                    s::requests_stop(),
                                )
                                .icon(IconName::Stop)
                                .variant(ButtonVariant::Ghost)
                                .small()
                                .on_click(cx.listener(|this, _, _, cx| this.stop_rephrase(cx)))
                            } else {
                                Button::new(
                                    ("request-rephrase", req_id as usize),
                                    s::requests_rephrase(),
                                )
                                .icon(IconName::Sparkles)
                                .variant(ButtonVariant::Ghost)
                                .small()
                                .on_click(cx.listener(
                                    move |this, _, _, cx| {
                                        this.start_rephrase(p_rephrase.clone(), &i_rephrase, cx);
                                    },
                                ))
                            })
                            .when(!in_progress, |d| {
                                d.child(
                                    Button::new(
                                        ("request-drop", req_id as usize),
                                        s::requests_drop(),
                                    )
                                    .variant(ButtonVariant::Ghost)
                                    .small()
                                    .on_click(cx.listener(
                                        move |this, _, _, cx| {
                                            this.model.read(cx).engine.drop_request(
                                                p_drop.clone(),
                                                req_id,
                                                None,
                                            );
                                            this.unfolded = None;
                                            cx.emit(RequestsEvent::Notice(
                                                s::requests_dropped_notice()
                                                    .replace("{id}", &req_id.to_string()),
                                            ));
                                            cx.notify();
                                        },
                                    )),
                                )
                            }),
                    ),
            )
            .into_any_element()
    }
}
