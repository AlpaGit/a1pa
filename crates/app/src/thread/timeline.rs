//! A constant-size rail reaches the entire journal, including pages not loaded by the list.

use gpui::prelude::FluentBuilder;
use std::sync::Arc;
use std::time::Duration;

use alpaa_ui::{ActiveTheme, StyledExt, TextSize, radius, size, space};
use gpui::{
    Context, InteractiveElement, IntoElement, ParentElement, StatefulInteractiveElement, Styled,
    div, relative,
};

use super::ThreadView;
use crate::strings as s;

const TICKS: u64 = 48;

impl ThreadView {
    pub(super) fn clear_timeline(&mut self, cx: &mut Context<Self>) {
        self.timeline_at = None;
        self.timeline_preview = None;
        self._timeline = None;
        cx.notify();
    }
    fn timeline_count(&self, cx: &gpui::App) -> u64 {
        self.model
            .read(cx)
            .thread_of(self.id.as_deref())
            .and_then(|t| t.count)
            .unwrap_or(0)
    }

    fn timeline_at(&self, y: gpui::Pixels, cx: &gpui::App) -> u64 {
        let bounds = self.list.viewport_bounds();
        let height = (bounds.size.height - space::S4 * 2.).max(size::HIT_MIN);
        let fraction = ((y - bounds.top() - space::S4) / height).clamp(0., 1.);
        (fraction * self.timeline_count(cx).saturating_sub(1) as f32).round() as u64
    }

    fn preview_timeline(&mut self, at: u64, cx: &mut Context<Self>) {
        if self.timeline_at == Some(at) {
            return;
        }
        self.timeline_at = Some(at);
        self.timeline_preview = None;
        let Some(id) = self.id.as_ref() else { return };
        // The task owns only the conversation id and shared engine; no loaded message clones.
        let id = id.clone();
        let engine = Arc::clone(&self.model.read(cx).engine);
        self._timeline = Some(cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(150))
                .await;
            let preview = engine.timeline_preview(&id, at).await;
            let _ = this.update(cx, |this, cx| {
                if this.id.as_deref() == Some(&id) && this.timeline_at == Some(at) {
                    this.timeline_preview = preview;
                    this._timeline = None;
                    cx.notify();
                }
            });
        }));
        cx.notify();
    }

    fn go_timeline(&mut self, at: u64, cx: &mut Context<Self>) {
        // The existing reveal path loads a bounded page and opens folded details as needed.
        if let Some(id) = self.id.as_ref() {
            // Owned by the model until its page arrives, independent of this view's borrow.
            let id = id.clone();
            self.model.update(cx, |m, _| m.reveal = Some((id, at)));
            self.reveal(cx);
        }
    }

    pub(super) fn render_timeline(
        &self,
        window: &gpui::Window,
        cx: &mut Context<Self>,
    ) -> Option<gpui::AnyElement> {
        let count = self.timeline_count(cx);
        if count < 2 {
            return None;
        }
        let theme = cx.theme();
        let (faint, text, surface, shadow) = (
            theme.text_faint,
            theme.text,
            theme.bg_raised,
            theme.floating_shadow(),
        );
        let current = self.reading_message().unwrap_or(count - 1).min(count - 1);
        let ticks = count.min(TICKS);
        let mut rail = div()
            .id("thread-timeline")
            .key_context("ThreadTimeline")
            .on_action(
                cx.listener(|this, _: &crate::actions::Dismiss, _, cx| this.clear_timeline(cx)),
            )
            .absolute()
            .left_0()
            .top(space::S4)
            .bottom(space::S4)
            .w(size::HIT_MIN)
            .cursor_pointer()
            .when(self.timeline_at.is_none(), |rail| {
                rail.tooltip(alpaa_ui::Tooltip::text(s::timeline_help()))
            })
            .track_focus(&self.timeline_focus)
            .on_mouse_move(cx.listener(|this, e: &gpui::MouseMoveEvent, _, cx| {
                this.preview_timeline(this.timeline_at(e.position.y, cx), cx);
            }))
            .on_hover(cx.listener(|this, hover, _, cx| {
                if !hover {
                    this.timeline_at = None;
                    this.timeline_preview = None;
                    this._timeline = None;
                    cx.notify();
                }
            }))
            .on_click(cx.listener(|this, e: &gpui::ClickEvent, _, cx| {
                this.go_timeline(this.timeline_at(e.position().y, cx), cx);
            }))
            .on_key_down(cx.listener(|this, e: &gpui::KeyDownEvent, _, cx| {
                let count = this.timeline_count(cx);
                let at = this
                    .timeline_at
                    .unwrap_or_else(|| this.reading_message().unwrap_or(count.saturating_sub(1)));
                let step = count.div_ceil(TICKS).max(1);
                let next = match e.keystroke.key.as_str() {
                    "escape" => {
                        this.clear_timeline(cx);
                        cx.stop_propagation();
                        return;
                    }
                    "up" => at.saturating_sub(step),
                    "down" => at.saturating_add(step).min(count.saturating_sub(1)),
                    "home" => 0,
                    "end" => count.saturating_sub(1),
                    "enter" | "space" => {
                        this.go_timeline(at, cx);
                        cx.stop_propagation();
                        return;
                    }
                    _ => return,
                };
                this.preview_timeline(next, cx);
                cx.stop_propagation();
            }));
        for k in 0..ticks {
            rail = rail.child(
                div()
                    .absolute()
                    .left(space::S2)
                    .top(relative(k as f32 / (ticks - 1) as f32))
                    .w(space::S2)
                    .h(size::HAIRLINE)
                    .bg(faint),
            );
        }
        rail = rail.child(
            div()
                .absolute()
                .left(space::S1)
                .top(relative(current as f32 / (count - 1) as f32))
                .w(space::S4)
                .h(size::RING)
                .bg(text),
        );
        if self.timeline_focus.is_focused(window) && alpaa_ui::focus_visible(cx) {
            rail = rail.child(alpaa_ui::focus::focus_ring(radius::SM, cx));
        }
        // The preview owns a short label and excerpt beyond the model borrow, only while open.
        let mut result = div().absolute().top_0().left_0().size_full().child(rail);
        if let Some(at) = self.timeline_at {
            let fraction = at as f32 / (count - 1) as f32;
            result = result.child(
                div()
                    .absolute()
                    .left(space::S8)
                    .top(relative(fraction.min(0.65)))
                    .w(size::PICKER_WIDTH)
                    .max_w(relative(0.85))
                    .p(space::S3)
                    .rounded(radius::MD)
                    .bg(surface)
                    .shadow(shadow)
                    .text_color(text)
                    .text_scale(TextSize::Sm)
                    .child(
                        div().text_scale(TextSize::Xs).child(
                            s::timeline_position()
                                .replace("{n}", &(at + 1).to_string())
                                .replace("{total}", &count.to_string()),
                        ),
                    )
                    .child(
                        div().line_clamp(6).overflow_hidden().child(
                            self.timeline_preview
                                .as_ref()
                                .map_or(
                                    if self._timeline.is_some() {
                                        s::timeline_loading()
                                    } else {
                                        s::timeline_unavailable()
                                    },
                                    |p| p.text.as_str(),
                                )
                                .to_owned(),
                        ),
                    ),
            );
        }
        Some(result.into_any_element())
    }
}
