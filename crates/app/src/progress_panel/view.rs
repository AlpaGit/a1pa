//! Virtual rows of thumbnails, and the user's enlarged image above the workspace.

use gpui::StatefulInteractiveElement;

use super::{ProgressEvent, ProgressPanel};
use crate::{actions::*, strings as s};
use alpaa_ui::scrollbar::Scrollbars;
use alpaa_ui::{
    ActiveTheme, Autoscroll, Button, ButtonVariant, IconButton, IconName, OneLine, StyledExt,
    TextSize, size, space,
};
use gpui::{
    Context, InteractiveElement, IntoElement, ParentElement, Render, Styled, Window, div, list,
    prelude::FluentBuilder,
};

impl Render for ProgressPanel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        div()
            .w(size::SIDE_PANEL)
            .h_full()
            .flex()
            .flex_col()
            .bg(theme.bg_surface)
            .text_color(theme.text)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(space::S1)
                    .p(space::S2)
                    .child(
                        div()
                            .flex_1()
                            .text_scale(TextSize::Sm)
                            .child(s::progress_title()),
                    )
                    .child(
                        IconButton::new(
                            "progress-refresh",
                            IconName::RefreshCw,
                            if self.pending.is_some() {
                                s::progress_new()
                            } else {
                                s::progress_refresh()
                            },
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            if let Some(gallery) = this.pending.take() {
                                this.apply(gallery, cx);
                            } else {
                                this.look(true, cx);
                            }
                        })),
                    )
                    .child(
                        IconButton::new("progress-close", IconName::X, s::close())
                            .on_click(cx.listener(|_, _, _, cx| cx.emit(ProgressEvent::Close))),
                    ),
            )
            .child(
                div()
                    .px(space::S2)
                    .text_scale(TextSize::Xs)
                    .text_color(theme.text_muted)
                    .child(s::progress_latest()),
            )
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .key_context("ProgressGallery")
                    .track_focus(&self.focus)
                    .on_action(cx.listener(|this, _: &SelectNextItem, _, cx| this.choose(1, cx)))
                    .on_action(
                        cx.listener(|this, _: &SelectPreviousItem, _, cx| this.choose(-1, cx)),
                    )
                    .on_action(cx.listener(|this, _: &ConfirmItem, window, cx| {
                        this.enlarge(this.selected, window, cx)
                    }))
                    .map(|d| {
                        if self.shots.is_empty() {
                            d.child(div().p(space::S4).text_scale(TextSize::Sm).child(
                                if self.loading {
                                    s::progress_loading()
                                } else {
                                    s::progress_empty()
                                },
                            ))
                        } else {
                            d.child(
                                div()
                                    .size_full()
                                    .autoscroll(&self.list)
                                    .scrollbar("progress-bar", &self.list)
                                    .child(
                                        list(
                                            // A counted list handle retains the compact preview's scroll position.
                                            self.list.clone(),
                                            cx.processor(|this, ix, _, cx| {
                                                this.render_shot(ix, cx)
                                            }),
                                        )
                                        .size_full(),
                                    ),
                            )
                        }
                    }),
            )
            .when(!self.shots.is_empty(), |d| {
                d.child(
                    div().p(space::S2).child(
                        Button::new("progress-all", s::progress_all())
                            .variant(ButtonVariant::Secondary)
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.enlarge(this.selected, window, cx)
                            })),
                    ),
                )
            })
            .child(
                div()
                    .h(size::CONTROL_MD)
                    .px(space::S2)
                    .flex()
                    .items_center()
                    .text_scale(TextSize::Xs)
                    .child(OneLine::new(if self.unreadable {
                        s::progress_scan_error()
                    } else if self.partial {
                        s::progress_partial()
                    } else if self.pending.is_some() {
                        s::progress_new()
                    } else {
                        ""
                    })),
            )
    }
}

impl ProgressPanel {
    fn render_shot(&mut self, at: usize, cx: &mut Context<Self>) -> gpui::AnyElement {
        let image = self.thumbnail(at, cx);
        let shot = &self.shots[at];
        // Native text elements and listeners own these short labels beyond the gallery borrow.
        let name = shot
            .path
            .file_name()
            .unwrap_or(shot.path.as_os_str())
            .to_string_lossy()
            .into_owned();
        let date = chrono::DateTime::from_timestamp_millis(
            shot.modified.min(i64::MAX as u64) as i64
        )
        .map(|d| {
            d.with_timezone(&chrono::Local)
                .format("%d/%m/%Y %H:%M")
                .to_string()
        });
        let theme = cx.theme();
        div()
            .id(("progress-shot", at))
            .p(space::S2)
            .cursor_pointer()
            .relative()
            .when(self.selected == at, |d| d.bg(theme.bg_active))
            .child(div().w_full().h(size::PICTURE).child(image))
            .child(div().text_scale(TextSize::Sm).child(OneLine::new(name)))
            .children(date.map(|date| {
                div()
                    .text_scale(TextSize::Xs)
                    .text_color(theme.text_muted)
                    .child(date)
            }))
            .on_click(cx.listener(move |this, _, window, cx| this.enlarge(at, window, cx)))
            .into_any_element()
    }

    pub fn render_zoom(&self, cx: &mut Context<Self>) -> Option<gpui::AnyElement> {
        // A counted image-view handle survives this frame and shares only resized pixels.
        let zoom = self.zoom.as_ref()?.clone();
        let theme = cx.theme();
        Some(
            div()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .occlude()
                .bg(theme.bg_app)
                .key_context("ProgressZoom")
                .track_focus(&self.zoom_focus)
                .on_action(cx.listener(|this, _: &Dismiss, window, cx| {
                    this.close_zoom(window, cx);
                }))
                .on_action(cx.listener(|this, _: &PreviousImage, window, cx| {
                    if this.selected > 0 {
                        this.enlarge(this.selected - 1, window, cx);
                    }
                }))
                .on_action(cx.listener(|this, _: &NextImage, window, cx| {
                    this.enlarge(this.selected + 1, window, cx);
                }))
                .p(space::S4)
                .flex()
                .flex_col()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(space::S2)
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .text_scale(TextSize::Sm)
                                .child(OneLine::new(
                                    // The header owns the displayed file name while the panel may refresh.
                                    self.shots
                                        .get(self.selected)
                                        .map(|s| s.path.display().to_string())
                                        .unwrap_or_default(),
                                )),
                        )
                        .child(
                            IconButton::new(
                                "progress-previous",
                                IconName::ChevronLeft,
                                s::progress_previous(),
                            )
                            .on_click(cx.listener(
                                |this, _, window, cx| {
                                    if this.selected > 0 {
                                        this.enlarge(this.selected - 1, window, cx);
                                    }
                                },
                            )),
                        )
                        .child(
                            IconButton::new(
                                "progress-next",
                                IconName::ChevronRight,
                                s::progress_next(),
                            )
                            .on_click(cx.listener(
                                |this, _, window, cx| this.enlarge(this.selected + 1, window, cx),
                            )),
                        )
                        .child(
                            IconButton::new("progress-zoom-close", IconName::X, s::close())
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.close_zoom(window, cx);
                                })),
                        ),
                )
                .child(
                    div()
                        .flex_1()
                        .min_h_0()
                        .flex()
                        .gap(space::S4)
                        .child(div().flex_1().min_w_0().h_full().child(zoom))
                        .child(
                            div()
                                .w(size::SIDE_PANEL)
                                .flex_none()
                                .h_full()
                                .flex()
                                .flex_col()
                                .child(
                                    div()
                                        .p(space::S2)
                                        .text_scale(TextSize::Sm)
                                        .child(s::progress_all()),
                                )
                                .child(
                                    div()
                                        .flex_1()
                                        .min_h_0()
                                        .w_full()
                                        .autoscroll(&self.zoom_list)
                                        .scrollbar("progress-zoom-bar", &self.zoom_list)
                                        .child(
                                            list(
                                                // The full gallery keeps its own position while the preview stays at the latest three.
                                                self.zoom_list.clone(),
                                                cx.processor(|this, ix, _, cx| {
                                                    this.render_shot(ix, cx)
                                                }),
                                            )
                                            .size_full(),
                                        ),
                                ),
                        ),
                )
                .into_any_element(),
        )
    }
}
