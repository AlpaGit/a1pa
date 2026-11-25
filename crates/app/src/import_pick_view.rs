//! The import's dialog as drawn: its title, its filter, its rows, and the foot with "Add an
//! export…", the line that says how the import goes, and the main button. A row: its box, its
//! name and its date on the first line, its source and project and what importing it would do on
//! the second. A row not read yet says nothing but its source and when its log was last written:
//! its place is already its own.

use alpaa_engine::import::State;
use alpaa_engine::import::said as w;
use alpaa_ui::Autoscroll;
use alpaa_ui::scrollbar::Scrollbars;
use alpaa_ui::{
    ActiveTheme, Button, Icon, IconName, IconSize, OneLine, StyledExt, TextSize, radius, size,
    space,
};
use gpui::{
    AnyElement, Context, InteractiveElement, IntoElement, KeyDownEvent, ParentElement, Render,
    SharedString, StatefulInteractiveElement, Styled, Window, div, prelude::FluentBuilder,
    uniform_list,
};

use super::{ImportPick, ImportPickEvent};
use crate::actions::{
    ConfirmItem, PageDown, PageUp, SelectNextItem, SelectPreviousItem, ToggleItem,
};

impl ImportPick {
    /// The row shown at `at` (its place among those the filter shows).
    fn render_row(
        &mut self,
        at: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let s = self.shown.get(at)?;
        let row = self.listing.rows.get(s.at)?;
        let theme = cx.theme();
        let cursor = self.cursor.as_deref() == Some(row.key.as_str());
        let ticked = self.ticked.contains(&row.key);
        let pickable = row.pickable();
        let ring = cursor && self.list_focus.is_focused(window) && alpaa_ui::focus_visible(cx);
        let new_or_grown = matches!(row.state, State::New | State::Grown(..));
        let icon = if ticked {
            IconName::SquareCheck
        } else {
            IconName::Square
        };
        let icon_color = match (ticked, pickable) {
            (true, _) => theme.accent,
            (false, true) => theme.text_muted,
            (false, false) => theme.text_faint,
        };
        let title_color = if pickable {
            theme.text
        } else {
            theme.text_muted
        };
        let (bg_active, bg_hover, text_muted, text_faint) = (
            theme.bg_active,
            theme.bg_hover,
            theme.text_muted,
            theme.text_faint,
        );
        // Owned by the press's listener: the row it toggles (a key).
        let key = row.key.clone();
        let line_one = TextSize::Md.line_height();
        let line_two = TextSize::Sm.line_height();
        // Shared: the row's words, made when the list changed (pointers each).
        let (id, title, date, about, state) = (
            s.id.clone(),
            s.title.clone(),
            s.date.clone(),
            s.about.clone(),
            s.state.clone(),
        );
        Some(
            div()
                .id(id)
                .w_full()
                .h(line_one + line_two + space::S2 * 2.)
                .flex()
                .items_center()
                .gap(space::S3)
                .px(space::S3)
                .rounded(radius::MD)
                .relative()
                .when(pickable, |d| d.cursor_pointer())
                .when(cursor, |d| d.bg(bg_active))
                .when(ring, |d| {
                    d.child(
                        div()
                            .absolute()
                            .inset_0()
                            .child(alpaa_ui::focus::focus_ring(radius::MD, cx)),
                    )
                })
                .hover(|d| d.bg(bg_hover))
                .child(Icon::new(icon).size(IconSize::Md).color(icon_color))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(space::S3)
                                .text_scale(TextSize::Md)
                                .child(
                                    div()
                                        .flex()
                                        .flex_1()
                                        .min_w_0()
                                        .text_color(title_color)
                                        .child(OneLine::new(title)),
                                )
                                .child(
                                    div()
                                        .flex_none()
                                        .text_scale(TextSize::Sm)
                                        .text_color(text_muted)
                                        .child(date),
                                ),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(space::S3)
                                .text_scale(TextSize::Sm)
                                .text_color(text_faint)
                                .child(div().flex().flex_1().min_w_0().child(OneLine::new(about)))
                                .when_some(state, |d, state| {
                                    d.child(
                                        div()
                                            .flex_none()
                                            .when(new_or_grown, |d| d.text_color(text_muted))
                                            .child(state),
                                    )
                                }),
                        ),
                )
                .on_click(cx.listener(move |this, _, window, cx| {
                    // The cursor goes where the press was; its box follows.
                    // Copied: the cursor names its row (a key).
                    this.cursor = Some(key.clone());
                    window.focus(&this.list_focus);
                    this.toggle(&key, cx);
                    cx.notify();
                }))
                .into_any_element(),
        )
    }
}

impl Render for ImportPick {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // Copied: the theme's colors, read while `cx` is lent to the listeners.
        let theme = cx.theme().clone();
        let room = window.viewport_size().height - size::PALETTE_TOP - space::S8;
        let height = size::PALETTE_HEIGHT.min(room);
        let busy = self.asked.is_some();
        let count = self.shown.len();
        let l = &self.listing;
        // What the body says instead of rows: looking (the first time), nothing found, nothing
        // matching the filter.
        let instead = if !l.scanned || (l.rows.is_empty() && !l.done) {
            Some(w::pick_reading())
        } else if l.rows.is_empty() {
            Some(w::pick_none())
        } else if count == 0 {
            Some(w::pick_no_match())
        } else {
            None
        };
        let picks = if busy { 0 } else { self.pick_count() };
        let label: SharedString = if busy {
            w::pick_importing().into()
        } else {
            w::import_button(self.ticked.len(), self.cursor_row()).into()
        };
        let main = Button::new("import-pick-go", label)
            .primary()
            .small()
            .busy(busy)
            .disabled(!busy && picks == 0)
            .on_click(cx.listener(|this, _, _, cx| this.confirm(cx)));
        let status = self.status();
        let body = match instead {
            Some(text) => div()
                .flex_1()
                .min_h_0()
                .px(space::S4)
                .py(space::S3)
                .text_scale(TextSize::Md)
                .text_color(theme.text_faint)
                .child(text)
                .into_any_element(),
            None => uniform_list(
                "import-pick-rows",
                count,
                cx.processor(
                    |this: &mut ImportPick, range: std::ops::Range<usize>, window, cx| {
                        // Allocated: the rows in view, once per frame (a few dozen at most).
                        range
                            .filter_map(|at| this.render_row(at, window, cx))
                            .collect::<Vec<_>>()
                    },
                ),
            )
            // Shared: the list and the cursor's keys scroll the same list (a handle).
            .track_scroll(self.scroll.clone())
            .autoscroll(&self.scroll)
            .scrollbar("import-pick-bar", &self.scroll)
            .flex_1()
            .min_h_0()
            .px(space::S2)
            .into_any_element(),
        };
        div()
            .absolute()
            .inset_0()
            .flex()
            .items_start()
            .justify_center()
            .pt(size::PALETTE_TOP)
            .px(space::S4)
            .child(
                div()
                    .id("import-pick")
                    .key_context("Overlay ImportPick")
                    .w(size::PALETTE_WIDTH)
                    .max_w_full()
                    // Its height stays as the rows come: nothing moves under the pointer.
                    .h(height)
                    .flex()
                    .flex_col()
                    .rounded(radius::LG)
                    .bg(theme.bg_raised)
                    .shadow(theme.floating_shadow())
                    .occlude()
                    .on_action(cx.listener(|this, _: &SelectNextItem, window, cx| {
                        this.step(true, window, cx)
                    }))
                    .on_action(cx.listener(|this, _: &SelectPreviousItem, window, cx| {
                        this.step(false, window, cx)
                    }))
                    .on_action(cx.listener(|this, _: &ConfirmItem, _, cx| this.confirm(cx)))
                    // A page of rows, never the thread behind.
                    .on_action(
                        cx.listener(|this, _: &PageUp, window, cx| this.page(false, window, cx)),
                    )
                    .on_action(
                        cx.listener(|this, _: &PageDown, window, cx| this.page(true, window, cx)),
                    )
                    .on_mouse_down_out(cx.listener(|_, _, _, cx| {
                        // A click on its field's context menu, drawn above it, is not one beside.
                        if !alpaa_ui::context_menu_open() {
                            cx.emit(ImportPickEvent::Dismiss)
                        }
                    }))
                    .child(
                        div()
                            .px(space::S4)
                            .pt(space::S3)
                            .text_scale(TextSize::Sm)
                            .text_color(theme.text_muted)
                            .child(w::pick_title()),
                    )
                    .child(
                        div()
                            .key_context("ImportFilter")
                            .flex()
                            .items_center()
                            .gap(space::S3)
                            .px(space::S4)
                            .py(space::S3)
                            .child(
                                Icon::new(IconName::Search)
                                    .size(IconSize::Md)
                                    .color(theme.text_faint),
                            )
                            // A share of the filter's entity for this frame.
                            .child(div().flex_1().child(self.filter.clone())),
                    )
                    .child(div().h(size::HAIRLINE).bg(theme.bg_active))
                    .child(
                        div()
                            .id("import-pick-list")
                            .key_context("ImportList")
                            .track_focus(&self.list_focus)
                            .flex_1()
                            .min_h_0()
                            .flex()
                            .flex_col()
                            .pt(space::S1)
                            .on_action(cx.listener(|this, _: &ToggleItem, _, cx| {
                                // Copied: the key outlives the cursor's borrow (a few bytes).
                                if let Some(key) = this.cursor.clone() {
                                    this.toggle(&key, cx);
                                }
                            }))
                            .on_key_down(cx.listener(|this, ev: &KeyDownEvent, window, cx| {
                                this.type_on_rows(ev, window, cx)
                            }))
                            .child(body),
                    )
                    .child(div().h(size::HAIRLINE).bg(theme.bg_active))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(space::S3)
                            .px(space::S4)
                            .py(space::S3)
                            .child(
                                Button::new("import-pick-file", w::pick_add_export())
                                    .ghost()
                                    .small()
                                    .icon(IconName::Plus)
                                    .on_click(cx.listener(|this, _, _, cx| this.add_export(cx))),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_1()
                                    .min_w_0()
                                    .text_scale(TextSize::Sm)
                                    .when_some(status, |d, (text, bad)| {
                                        d.text_color(if bad {
                                            theme.danger
                                        } else {
                                            theme.text_faint
                                        })
                                        .child(OneLine::new(text))
                                    }),
                            )
                            .child(main),
                    ),
            )
    }
}
