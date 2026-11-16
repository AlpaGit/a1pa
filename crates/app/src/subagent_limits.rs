//! The same count editor in the Agents settings and above a conversation's composer.

use alpaa_engine::setting_list::Change;
use alpaa_engine::subchats::limits::{Limits, Status, said};
use alpaa_ui::focus::{FocusNext, FocusPrevious};
use alpaa_ui::{
    ActiveTheme, Button, StyledExt, Switch, TextArea, TextAreaEvent, TextSize, radius, size, space,
};
use gpui::{
    AppContext, Context, Entity, EventEmitter, FocusHandle, Focusable, InteractiveElement,
    ParentElement, Render, ScrollAnchor, ScrollHandle, StatefulInteractiveElement, Styled,
    Subscription, Window, div,
};

use crate::model::Model;

/// Read at the same cadence as the terminal, never walking the family on every frame.
/// Single-threaded cache: the GPUI owner alone reads and invalidates it.
#[derive(Default)]
pub(crate) struct Counts(std::cell::RefCell<Option<(String, std::time::Instant, Status)>>);

impl Counts {
    pub(crate) fn read(&self, engine: &alpaa_engine::Engine, id: &str) -> Status {
        let mut cached = self.0.borrow_mut();
        if let Some((target, at, status)) = cached.as_ref()
            && target == id
            && at.elapsed() < std::time::Duration::from_secs(2)
        {
            return *status;
        }
        let status = engine.subagent_status(id);
        match cached.as_mut() {
            Some((target, at, kept)) if target == id => {
                *at = std::time::Instant::now();
                *kept = status;
            }
            _ => {
                // Owned once per conversation shown: the cache outlives this frame's borrow.
                *cached = Some((id.to_string(), std::time::Instant::now(), status));
            }
        }
        status
    }

    fn clear(&self) {
        self.0.borrow_mut().take();
    }
}

pub struct Dismiss;

impl EventEmitter<Dismiss> for Editor {}

pub struct Editor {
    model: Entity<Model>,
    /// Owned: the editor outlives the model borrow that selected this conversation.
    id: Option<String>,
    total: Entity<TextArea>,
    each: Entity<TextArea>,
    error: Option<&'static str>,
    counts: Counts,
    focus: FocusHandle,
    controls: [FocusHandle; 4],
    anchors: [ScrollAnchor; 4],
    scroll: ScrollHandle,
    scrolling: bool,
    _subs: Vec<Subscription>,
}

impl Editor {
    pub fn new(
        model: Entity<Model>,
        id: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let total = cx.new(|cx| {
            TextArea::new(window, cx)
                .placeholder_fn(said::unlimited)
                .max_lines(1)
                .text_size(TextSize::Md)
        });
        let each = cx.new(|cx| {
            TextArea::new(window, cx)
                .placeholder_fn(said::unlimited)
                .max_lines(1)
                .text_size(TextSize::Md)
        });
        // Owned: three retained subscriptions, bound to this editor's lifetime.
        let subs = vec![
            cx.subscribe(
                &total,
                |this: &mut Self, _, e: &TextAreaEvent, cx| match e {
                    TextAreaEvent::Changed => this.keep(cx),
                    TextAreaEvent::Cancel => cx.emit(Dismiss),
                    _ => {}
                },
            ),
            cx.subscribe(&each, |this: &mut Self, _, e: &TextAreaEvent, cx| match e {
                TextAreaEvent::Changed => this.keep(cx),
                TextAreaEvent::Cancel => cx.emit(Dismiss),
                _ => {}
            }),
            cx.observe_in(&model, window, |this: &mut Self, _, window, cx| {
                this.sync(window, cx);
                cx.notify();
            }),
        ];
        let scroll = ScrollHandle::new();
        let this = Self {
            model,
            id,
            total,
            each,
            error: None,
            counts: Counts::default(),
            focus: cx.focus_handle(),
            controls: std::array::from_fn(|_| cx.focus_handle()),
            // Shared on the UI thread: each anchor reveals one control inside this scroll.
            anchors: std::array::from_fn(|_| ScrollAnchor::for_handle(scroll.clone())),
            scroll,
            scrolling: false,
            _subs: subs,
        };
        this.fill(cx);
        this
    }

    fn status(&self, cx: &gpui::App) -> Status {
        let engine = &self.model.read(cx).engine;
        match self.id.as_deref() {
            Some(id) => self.counts.read(engine, id),
            None => {
                // A targeted Copy snapshot avoids cloning unrelated connector settings per frame.
                let limits = engine.subagent_defaults();
                Status {
                    own: Some(limits),
                    limits,
                    ..Status::default()
                }
            }
        }
    }

    fn fill(&self, cx: &mut Context<Self>) {
        let status = self.status(cx);
        let limits = status.own.unwrap_or(status.limits);
        // Owned: each field holds its own short editable number, empty for unlimited.
        self.total.update(cx, |f, cx| {
            f.set_text(limits.total.map(|n| n.to_string()).unwrap_or_default(), cx)
        });
        self.each.update(cx, |f, cx| {
            f.set_text(limits.each.map(|n| n.to_string()).unwrap_or_default(), cx)
        });
    }

    fn sync(&self, window: &Window, cx: &mut Context<Self>) {
        if !self.total.focus_handle(cx).is_focused(window)
            && !self.each.focus_handle(cx).is_focused(window)
        {
            self.fill(cx);
        }
    }

    fn keep(&mut self, cx: &mut Context<Self>) {
        let total = said::parse(self.total.read(cx).text());
        let each = said::parse(self.each.read(cx).text());
        match (total, each) {
            (Ok(total), Ok(each)) => {
                let status = self.status(cx);
                let mut limits = status.own.unwrap_or(status.limits);
                limits.total = total;
                limits.each = each;
                self.error = None;
                self.write(Some(limits), cx);
            }
            _ => self.error = Some(said::invalid()),
        }
        cx.notify();
    }

    fn write(&self, limits: Option<Limits>, cx: &mut Context<Self>) {
        self.counts.clear();
        let engine = &self.model.read(cx).engine;
        match self.id.as_deref() {
            Some(id) => engine.set_subagents(id, limits),
            None => engine.apply_setting(Change::Subagents(limits.unwrap_or_default())),
        }
        self.model.update(cx, |_, cx| cx.notify());
    }

    pub fn focus(&self, window: &mut Window, cx: &gpui::App) {
        self.total.read(cx).focus(window);
    }

    pub fn scrolling(&mut self) -> ScrollHandle {
        self.scrolling = true;
        // Shared on the UI thread: the popover owns the viewport, the editor reveals controls.
        self.scroll.clone()
    }

    fn tab(&self, forward: bool, window: &mut Window, cx: &mut Context<Self>) {
        if !self.scrolling {
            if forward {
                window.focus_next();
            } else {
                window.focus_prev();
            }
            return;
        }
        // There are four stops. Keep traversal inside this small open editor.
        for _ in 0..256 {
            if forward {
                window.focus_next();
            } else {
                window.focus_prev();
            }
            if self.focus.contains_focused(window, cx) {
                break;
            }
        }
        if let Some(k) = self
            .controls
            .iter()
            .position(|f| f.contains_focused(window, cx))
        {
            self.anchors[k].scroll_to(window, cx);
        }
        cx.notify();
    }
}

impl Render for Editor {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl gpui::IntoElement {
        let status = self.status(cx);
        let limits = status.own.unwrap_or(status.limits);
        // Copied: theme values are used while the event listeners borrow the context.
        let theme = cx.theme().clone();
        let row = |k: usize, label, field: &Entity<TextArea>| {
            div()
                .id(("subagent-number", k))
                .track_focus(&self.controls[k])
                // Shared on the UI thread: this row can be revealed when its field takes focus.
                .anchor_scroll(self.scrolling.then(|| self.anchors[k].clone()))
                .w_full()
                .flex()
                .items_center()
                .gap(space::S3)
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_scale(TextSize::Md)
                        .child(label),
                )
                .child(
                    div()
                        .w(size::CONTROL_MD * 4.)
                        .flex_none()
                        .px(space::S2)
                        .py(space::S2)
                        .rounded(radius::SM)
                        .bg(theme.bg_app)
                        // Shared: the element draws the field owned by this editor.
                        .child(field.clone()),
                )
        };
        div()
            .id("subagent-editor")
            .flex_none()
            .track_focus(&self.focus)
            .on_action(cx.listener(|this, _: &FocusNext, window, cx| this.tab(true, window, cx)))
            .on_action(
                cx.listener(|this, _: &FocusPrevious, window, cx| this.tab(false, window, cx)),
            )
            .w_full()
            .flex()
            .flex_col()
            .gap(space::S3)
            .child(
                div().w_full().flex().child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_scale(TextSize::Sm)
                        .text_color(theme.text_muted)
                        .child(said::about()),
                ),
            )
            .child(row(0, said::total(), &self.total))
            .child(row(1, said::each(), &self.each))
            .child(
                div()
                    .id("subagent-switch-row")
                    .track_focus(&self.controls[2])
                    // Shared: the switch's row is independently revealable.
                    .anchor_scroll(self.scrolling.then(|| self.anchors[2].clone()))
                    .w_full()
                    .flex()
                    .items_center()
                    .gap(space::S3)
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_scale(TextSize::Md)
                            .child(said::only()),
                    )
                    .child(
                        Switch::new("subagents-only", limits.a1pa_only).on_toggle(cx.listener(
                            |this, on: &bool, _, cx| {
                                let s = this.status(cx);
                                let mut limits = s.own.unwrap_or(s.limits);
                                limits.a1pa_only = *on;
                                this.write(Some(limits), cx);
                            },
                        )),
                    ),
            )
            .child(
                div().w_full().flex().child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_scale(TextSize::Sm)
                        .text_color(theme.text_muted)
                        .child(said::routed()),
                ),
            )
            .child(
                div().w_full().flex().child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_scale(TextSize::Sm)
                        .text_color(theme.text_muted)
                        .child(said::next_call()),
                ),
            )
            .child(
                div().w_full().flex().child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_scale(TextSize::Sm)
                        .text_color(theme.text_faint)
                        // Owned: the engine's current effective counts, not the editable local choice.
                        .child(match self.id {
                            Some(_) => {
                                said::line(status).unwrap_or_else(|| said::unlimited().to_string())
                            }
                            // No family's activity is represented by the global defaults.
                            None => String::new(),
                        }),
                ),
            )
            .child(
                div()
                    .min_h(size::CONTROL_SM)
                    .text_scale(TextSize::Sm)
                    .text_color(theme.danger)
                    .child(self.error.unwrap_or_default()),
            )
            .child(
                div()
                    .id("subagent-inherit-row")
                    .track_focus(&self.controls[3])
                    // Shared: the inherited-settings control has its own reveal target.
                    .anchor_scroll(self.scrolling.then(|| self.anchors[3].clone()))
                    .child(
                        Button::new(
                            "subagents-inherit",
                            if self.id.is_some() {
                                said::inherit()
                            } else {
                                alpaa_engine::ready::said::back_default()
                            },
                        )
                        .ghost()
                        .small()
                        .disabled(if self.id.is_some() {
                            status.own.is_none()
                        } else {
                            limits.is_default()
                        })
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.error = None;
                            this.write(None, cx);
                            this.fill(cx);
                            cx.notify();
                        })),
                    ),
            )
    }
}
