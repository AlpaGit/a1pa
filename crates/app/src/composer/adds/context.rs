//! Another conversation's context, from the "+" menu: a list of the other conversations found by
//! the words typed (the most recent first), then the form to take of the one picked, its key
//! points or its whole view (`alpaa_engine::plus::context`), joined as a text file. The filter
//! has the keys while the list shows (arrows, Enter, Escape), the forms after (arrows, Enter;
//! Escape goes back to the list).

use alpaa_engine::plus::context::{Shape, others};
use alpaa_engine::plus::{
    context_filter, context_nothing, context_points, context_points_body, context_view,
    context_view_body,
};
use alpaa_ui::Autoscroll;
use alpaa_ui::components::menu::{Cancel, Confirm, SelectNext, SelectPrevious};
use alpaa_ui::{
    ActiveTheme, OneLine, Popover, StyledExt, TextArea, TextAreaEvent, TextSize, radius, size,
    space,
};
use gpui::{
    AnyElement, App, AppContext, Context, Entity, FocusHandle, Focusable, InteractiveElement,
    IntoElement, ParentElement, ScrollHandle, SharedString, StatefulInteractiveElement, Styled,
    Subscription, Window, div, prelude::FluentBuilder,
};

use super::Composer;
use crate::actions::{ConfirmItem, SelectNextItem, SelectPreviousItem};

/// Conversations listed at most: the filter finds the others.
const ROWS: usize = 40;

/// The picker while it is open.
pub(super) struct Picker {
    /// The conversation shown when it opened, which the context joins.
    conv: Option<String>,
    filter: Entity<TextArea>,
    _filter_sub: Subscription,
    /// The conversations found, by id and title, taken when it opens and when the filter
    /// changes: the rows never move under the pointer as the list's order does.
    rows: Vec<(String, SharedString)>,
    /// The row highlighted (a conversation, or a form once one is picked).
    sel: usize,
    /// The conversation picked, by its id and title: its forms show.
    from: Option<(String, SharedString)>,
    /// The forms' focus, once a conversation is picked.
    forms: FocusHandle,
    restore: Option<FocusHandle>,
    scroll: ScrollHandle,
}

/// The two forms, in their order.
const SHAPES: [Shape; 2] = [Shape::Points, Shape::View];

impl Picker {
    pub(super) fn conv(&self) -> &Option<String> {
        &self.conv
    }
}

impl Composer {
    /// The picker opens on the list, its filter given the keys.
    pub(crate) fn open_context(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let restore = self.close_others_for(window, cx);
        let filter = cx.new(|cx| {
            TextArea::new(window, cx)
                .placeholder_fn(context_filter)
                .max_lines(1)
                .submit_on_enter(true)
                .text_size(TextSize::Sm)
        });
        let sub = cx.subscribe_in(
            &filter,
            window,
            |this: &mut Composer, _, ev: &TextAreaEvent, window, cx| match ev {
                TextAreaEvent::Cancel => this.context_back(window, cx),
                TextAreaEvent::Changed => {
                    let rows = this.context_rows(cx);
                    if let Some(p) = this.adds.context.as_mut() {
                        p.rows = rows;
                        p.sel = 0;
                        p.scroll.scroll_to_item(0);
                    }
                    cx.notify();
                }
                _ => {}
            },
        );
        filter.read(cx).focus(window);
        // Copied: the picker outlives the model's borrow.
        let conv = self.draft_of.clone();
        self.adds.context = Some(Picker {
            conv,
            filter,
            _filter_sub: sub,
            rows: Vec::new(),
            sel: 0,
            from: None,
            forms: cx.focus_handle(),
            restore,
            scroll: ScrollHandle::new(),
        });
        let rows = self.context_rows(cx);
        if let Some(p) = self.adds.context.as_mut() {
            p.rows = rows;
        }
        cx.notify();
    }

    /// The other conversations found by the words typed, the most recent first: id and title.
    fn context_rows(&self, cx: &App) -> Vec<(String, SharedString)> {
        let Some(p) = &self.adds.context else {
            return Vec::new();
        };
        let model = self.model.read(cx);
        let typed = p.filter.read(cx).text();
        let found = others(&model.list, self.draft_of.as_deref(), typed, ROWS);
        // Copied: the rows outlive the model's borrow (forty short lines at most, taken when the
        // picker opens or its filter changes, never a frame).
        found
            .into_iter()
            .map(|m| (m.id.clone(), SharedString::from(m.title.clone())))
            .collect()
    }

    /// What the line under the composer says of the context asked last: read, or nothing to
    /// take from that conversation yet.
    pub(crate) fn context_status(&self, model: &crate::model::Model) -> Option<&'static str> {
        // "": the empty screen, where no conversation is shown yet.
        let id = self.draft_of.as_deref().unwrap_or("");
        if model.context_reading.as_deref() == Some(id) {
            return Some(alpaa_engine::plus::context_reading());
        }
        (model.context_empty.as_deref() == Some(id)).then(alpaa_engine::plus::context_empty)
    }

    /// Escape: from the forms back to the list, from the list out.
    fn context_back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(p) = self.adds.context.as_mut() else {
            return;
        };
        if p.from.take().is_some() {
            p.sel = 0;
            p.filter.read(cx).focus(window);
            cx.notify();
        } else {
            self.close_context(window, cx);
        }
    }

    pub(super) fn close_context(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(p) = self.adds.context.take() else {
            return;
        };
        let had = p.forms.contains_focused(window, cx)
            || p.filter
                .read(cx)
                .focus_handle(cx)
                .contains_focused(window, cx);
        if had {
            match p.restore {
                Some(f) => window.focus(&f),
                None => self.focus(window, cx),
            }
        }
        cx.notify();
    }

    fn context_step(&mut self, down: bool, cx: &mut Context<Self>) {
        let Some(p) = self.adds.context.as_mut() else {
            return;
        };
        let n = match p.from {
            Some(_) => SHAPES.len(),
            None => p.rows.len(),
        };
        if n > 0 {
            p.sel = if down {
                (p.sel + 1).min(n - 1)
            } else {
                p.sel.saturating_sub(1)
            };
            p.scroll.scroll_to_item(p.sel);
            cx.notify();
        }
    }

    /// Enter, or a click: a conversation picked shows its forms; a form picked is joined.
    fn context_confirm(&mut self, at: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(p) = self.adds.context.as_mut() else {
            return;
        };
        match &p.from {
            None => {
                // Copied: the row picked, its id and its shared title, held while its forms show.
                let Some(row) = p.rows.get(at).cloned() else {
                    return;
                };
                p.from = Some(row);
                p.sel = 0;
                window.focus(&p.forms);
                cx.notify();
            }
            Some((from, _)) => {
                // Copied: the picker closes before the model reads it.
                let from = from.clone();
                let Some(shape) = SHAPES.get(at).copied() else {
                    return;
                };
                self.close_context(window, cx);
                self.act(cx, |m, cx| m.join_context(&from, shape, cx));
            }
        }
    }

    /// The picker while it is open, floating above the card.
    pub(super) fn render_context(
        &mut self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        // Copied: the theme's colors, read while `cx` is lent to the rows' listeners.
        let theme = cx.theme().clone();
        let p = self.adds.context.as_ref()?;
        // Shared, not copied: the picked title is a shared string; the filter, the focus and the
        // scroll are handles the element keeps while it lives.
        let (sel, from) = (p.sel, p.from.as_ref().map(|(_, title)| title.clone()));
        let (filter, forms, scroll) = (p.filter.clone(), p.forms.clone(), p.scroll.clone());
        let row =
            |k: usize, label: SharedString, body: Option<&'static str>, cx: &mut Context<Self>| {
                div()
                    .id(("context", k))
                    .flex()
                    .flex_col()
                    .justify_center()
                    .min_h(size::CONTROL_MD)
                    .px(space::S3)
                    .py(space::S1)
                    .rounded(radius::SM)
                    .cursor_pointer()
                    .text_scale(TextSize::Md)
                    .text_color(theme.text)
                    .when(k == sel, |d| d.bg(theme.bg_active))
                    .hover(|d| d.bg(theme.bg_hover))
                    // Flex: a block holding a line is laid out at no width when measured (`OneLine`).
                    .child(div().flex().min_w_0().child(OneLine::new(label)))
                    .when_some(body, |d, body| {
                        d.child(
                            div()
                                .text_scale(TextSize::Xs)
                                .text_color(theme.text_faint)
                                .child(body),
                        )
                    })
                    .on_click(
                        cx.listener(move |this, _, window, cx| this.context_confirm(k, window, cx)),
                    )
            };
        let mut pop = Popover::new().width(size::PICKER_WIDTH);
        if let Some(room) = self.room_over(window) {
            pop = pop.max_height(room);
        }
        let picking = from.is_none();
        let body = match from {
            None => {
                let mut list = div()
                    .id("context-list")
                    .flex()
                    .flex_col()
                    .flex_shrink()
                    .min_h_0()
                    .max_h(size::PALETTE_HEIGHT)
                    .overflow_y_scroll()
                    .track_scroll(&scroll)
                    .autoscroll(&scroll);
                let none = p.rows.is_empty();
                for (k, (_, title)) in p.rows.iter().enumerate() {
                    // Shared, not copied: a title is a shared string.
                    list = list.child(row(k, title.clone(), None, cx));
                }
                pop.child(div().flex_none().px(space::S3).py(space::S2).child(filter))
                    .child(list)
                    .when(none, |d| {
                        d.child(
                            div()
                                .px(space::S3)
                                .py(space::S1)
                                .text_scale(TextSize::Xs)
                                .text_color(theme.text_faint)
                                .child(context_nothing()),
                        )
                    })
            }
            Some(title) => pop
                .child(
                    div()
                        .flex()
                        .min_w_0()
                        .px(space::S3)
                        .pt(space::S2)
                        .pb(space::S1)
                        .text_scale(TextSize::Xs)
                        .text_color(theme.text_faint)
                        .child(OneLine::new(title)),
                )
                .child(row(
                    0,
                    context_points().into(),
                    Some(context_points_body()),
                    cx,
                ))
                .child(row(1, context_view().into(), Some(context_view_body()), cx)),
        };
        Some(
            div()
                .id("context-picker")
                .pb(space::S2)
                // The list: its filter's arrows and Enter; the forms: a menu's keys.
                .key_context(if picking { "Picking" } else { "Menu" })
                .when(!picking, |d| d.track_focus(&forms))
                .on_action(
                    cx.listener(|this, _: &SelectNextItem, _, cx| this.context_step(true, cx)),
                )
                .on_action(
                    cx.listener(|this, _: &SelectPreviousItem, _, cx| this.context_step(false, cx)),
                )
                .on_action(cx.listener(|this, _: &ConfirmItem, window, cx| {
                    let at = this.adds.context.as_ref().map_or(0, |p| p.sel);
                    this.context_confirm(at, window, cx)
                }))
                .on_action(cx.listener(|this, _: &SelectNext, _, cx| this.context_step(true, cx)))
                .on_action(
                    cx.listener(|this, _: &SelectPrevious, _, cx| this.context_step(false, cx)),
                )
                .on_action(cx.listener(|this, _: &Confirm, window, cx| {
                    let at = this.adds.context.as_ref().map_or(0, |p| p.sel);
                    this.context_confirm(at, window, cx)
                }))
                .on_action(
                    cx.listener(|this, _: &Cancel, window, cx| this.context_back(window, cx)),
                )
                .on_mouse_down_out(cx.listener(|this, _, window, cx| {
                    // A click on its filter's context menu stays inside.
                    if !alpaa_ui::context_menu_open() {
                        this.close_context(window, cx)
                    }
                }))
                .child(body)
                .into_any_element(),
        )
    }
}
