//! The rail at the thread's left reaches the entire journal, including pages not loaded by the
//! list. It stays calm: at most half the thread's height, centered on it, one tick every
//! `space::S2` (fewer for a short conversation, whose rail is shorter), the place being read
//! marked longer and brighter.

use gpui::prelude::FluentBuilder;
use std::sync::Arc;
use std::time::Duration;

use alpaa_ui::{ActiveTheme, StyledExt, TextSize, radius, size, space};
use gpui::{
    Context, InteractiveElement, IntoElement, ParentElement, Pixels, StatefulInteractiveElement,
    Styled, div,
};

use super::ThreadView;
use crate::strings as s;

/// Where the rail lies in the thread's area.
struct Rail {
    /// The first tick's distance from the area's top.
    top: Pixels,
    /// From the first tick to the last.
    span: Pixels,
    /// How many ticks it shows: two at least, never more than the journal's positions.
    ticks: u64,
}

/// The room around the ticks that still reaches the ends: the rail's end ticks are easy to hit.
const REACH: Pixels = space::S2;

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

    /// The conversation is loaded from its first message to its end, and its area shows it all.
    pub(super) fn all_in_sight(&self, cx: &gpui::App) -> bool {
        self.list.max_offset_for_scrollbar().height <= Pixels::ZERO
            && self
                .model
                .read(cx)
                .thread_of(self.id.as_deref())
                .is_some_and(|t| t.holds_all())
    }

    /// The rail for `count` positions in the thread's area as last laid out: as many ticks as
    /// half its height holds, one every `space::S2`, centered.
    fn rail(&self, count: u64) -> Rail {
        let height = self.list.viewport_bounds().size.height;
        // In range: a count of ticks from a height in pixels, floored, then bounded.
        let room = ((height * 0.5) / space::S2).floor().max(0.) as u64 + 1;
        let ticks = room.min(count).max(2);
        let span = space::S2 * (ticks - 1) as f32;
        Rail {
            top: ((height - span) / 2.).max(REACH),
            span,
            ticks,
        }
    }

    fn timeline_at(&self, y: Pixels, cx: &gpui::App) -> u64 {
        let count = self.timeline_count(cx);
        let rail = self.rail(count);
        let top = self.list.viewport_bounds().top() + rail.top;
        let fraction = ((y - top) / rail.span).clamp(0., 1.);
        (fraction * count.saturating_sub(1) as f32).round() as u64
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

    /// Home and Cmd/Ctrl+Home in the thread: its first message, a window loaded around it
    /// (never the whole history, AGENTS.md §8), as the rail's first tick opens it.
    pub fn jump_to_top(&mut self, cx: &mut Context<Self>) {
        self.go_timeline(0, cx);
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
        // Nothing to reach that is not in sight: a single message, or a conversation loaded
        // whole that fits (a short last page may still have its past to reach).
        if count < 2 || self.all_in_sight(cx) {
            return None;
        }
        let theme = cx.theme();
        let (faint, muted, text, surface, shadow) = (
            theme.text_faint,
            theme.text_muted,
            theme.text,
            theme.bg_raised,
            theme.floating_shadow(),
        );
        let rail = self.rail(count);
        let last = (count - 1) as f32;
        // A position's distance from the rail's top: its tick's, or between two.
        let at_y = |at: u64| REACH + rail.span * (at as f32 / last);
        let current = self.reading_message().unwrap_or(count - 1).min(count - 1);
        let mut hit = div()
            .id("thread-timeline")
            .key_context("ThreadTimeline")
            .on_action(
                cx.listener(|this, _: &crate::actions::Dismiss, _, cx| this.clear_timeline(cx)),
            )
            .absolute()
            .left_0()
            .top(rail.top - REACH)
            .h(rail.span + REACH * 2.)
            .w(size::HIT_MIN)
            // Over what lies beside it (the list's resize handle), but the wheel still scrolls
            // the thread.
            .block_mouse_except_scroll()
            .cursor_pointer()
            .when(self.timeline_at.is_none(), |d| {
                d.tooltip(alpaa_ui::Tooltip::text(s::timeline_help()))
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
                // One tick at a time.
                let step = count.div_ceil(this.rail(count).ticks).max(1);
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
        for k in 0..rail.ticks {
            hit = hit.child(
                div()
                    .absolute()
                    .left(space::S2)
                    .top(REACH + space::S2 * k as f32)
                    .w(space::S2)
                    .h(size::HAIRLINE)
                    .bg(faint),
            );
        }
        // The place pointed at, quieter than the place being read, which stays above it.
        let marker = |at: u64, color| {
            div()
                .absolute()
                .left(space::S1)
                .top(at_y(at) - size::RING / 2.)
                .w(space::S4)
                .h(size::RING)
                .bg(color)
        };
        if let Some(at) = self.timeline_at.filter(|&at| at != current) {
            hit = hit.child(marker(at, muted));
        }
        hit = hit.child(marker(current, text));
        if self.timeline_focus.is_focused(window) && alpaa_ui::focus_visible(cx) {
            hit = hit.child(alpaa_ui::focus::focus_ring(radius::SM, cx));
        }
        // The preview owns a short label and excerpt beyond the model borrow, only while open.
        let mut result = div().absolute().top_0().left_0().size_full().child(hit);
        if let Some(at) = self.timeline_at {
            // Beside its tick: below it in the rail's upper half, above it in the lower, so it
            // never leaves the thread.
            let y = rail.top + at_y(at) - REACH;
            let height = self.list.viewport_bounds().size.height;
            let card = div()
                .absolute()
                .left(space::S8)
                .map(|d| {
                    if y <= height * 0.5 {
                        d.top(y - space::S4)
                    } else {
                        d.bottom(height - y - space::S4)
                    }
                })
                .w(size::PICKER_WIDTH)
                .max_w(gpui::relative(0.85))
                .p(space::S3)
                .rounded(radius::MD)
                .bg(surface)
                .shadow(shadow)
                .text_color(text)
                .text_scale(TextSize::Sm)
                .child(
                    div().text_scale(TextSize::Xs).text_color(muted).child(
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
                );
            result = result.child(card);
        }
        Some(result.into_any_element())
    }
}
