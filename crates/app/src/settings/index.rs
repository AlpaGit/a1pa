//! The index of the settings' sections: in a wide window, in the conversation list's place
//! (`nav`), "Back" above it; in a narrow one, the page's first screen, each section a row that
//! opens it. A click opens a section; it is a zone of F6, the arrows walk it and Enter opens
//! the section under its cursor.

use alpaa_ui::Autoscroll;
use alpaa_ui::scrollbar::{Barred, Scrollbars};
use std::sync::Arc;

use alpaa_engine::setting_list::{SECTIONS, Section, section_name};
use alpaa_ui::focus::focus_ring;
use alpaa_ui::{
    ActiveTheme, Icon, IconButton, IconName, IconSize, OneLine, StyledExt, TextSize, focus_visible,
    radius, size, space,
};
use gpui::{
    Context, FocusHandle, InteractiveElement, MouseButton, ParentElement, Stateful,
    StatefulInteractiveElement, Styled, Window, div, prelude::FluentBuilder,
};

use super::Settings;
use crate::actions::{
    ConfirmItem, PageDown, PageUp, ScrollToEnd, ScrollToStart, SelectNextItem, SelectPreviousItem,
};
use crate::list_moves::{self, Move};
use crate::strings as s;

/// The index's rows: each one's height, and the room from one to the next (`gap`), beside the
/// page (`wide`) or a little taller on the narrow page's first screen.
fn index_rows(wide: bool) -> (gpui::Pixels, gpui::Pixels) {
    let row = match wide {
        true => size::SIDE_ROW,
        false => size::ROW,
    };
    (row, row + space::S1)
}

/// The index's state.
pub(super) struct Index {
    /// What holds the index for the keyboard (a zone of F6).
    pub(super) focus: FocusHandle,
    /// The keyboard's cursor among the sections.
    cursor: usize,
    /// The narrow page's list of sections, for the middle button's autoscroll.
    /// Allocated once with the view (an `Rc` the area and autoscroll share): one made at each
    /// drawing would be another each frame.
    scroll: gpui::ScrollHandle,
    /// The wide window's index, beside the page (`nav`), where the keys keep the cursor in
    /// sight. Made once with the view, as `scroll`.
    pub(super) nav_scroll: gpui::ScrollHandle,
}

impl Index {
    pub(super) fn new(cx: &mut Context<Settings>) -> Index {
        Index {
            // A stop of Tab: the narrow page's first screen is reached without F6.
            focus: cx.focus_handle().tab_stop(true),
            cursor: 0,
            scroll: gpui::ScrollHandle::new(),
            nav_scroll: gpui::ScrollHandle::new(),
        }
    }

    /// The cursor on `section` (the one shown).
    pub(super) fn point_at(&mut self, section: Section) {
        if let Some(k) = SECTIONS.iter().position(|s| *s == section) {
            self.cursor = k;
        }
    }
}

impl Settings {
    fn index_step(&mut self, forward: bool, window: &Window, cx: &mut Context<Self>) {
        let last = SECTIONS.len() - 1;
        self.index.cursor = match forward {
            true => (self.index.cursor + 1).min(last),
            false => self.index.cursor.saturating_sub(1),
        };
        self.reveal_index(window);
        cx.notify();
    }

    /// Home and End, Page Up and Down: the first section or the last, or a page of the rows
    /// the index shows (a short window shows fewer than all).
    fn index_jump(&mut self, m: Move, window: &Window, cx: &mut Context<Self>) {
        let (scroll, _) = self.index_scroll(window);
        let shown = scroll.bounds().size.height;
        let (_, pitch) = index_rows(super::page::wide(window));
        let at = self.index.cursor;
        if let Some(k) = list_moves::moved(at, SECTIONS.len(), shown, |_| pitch, m, |_| true) {
            self.index.cursor = k;
            self.reveal_index(window);
            cx.notify();
        }
    }

    /// What scrolls the index as drawn (beside the page, or the narrow page's first screen),
    /// and the place of the index's rows among its children.
    fn index_scroll(&self, window: &Window) -> (&gpui::ScrollHandle, usize) {
        match super::page::wide(window) {
            true => (&self.index.nav_scroll, 0),
            // Under the narrow page's top row ("Back", the title).
            false => (&self.index.scroll, 1),
        }
    }

    /// The cursor's row scrolled into sight, the least it takes.
    fn reveal_index(&self, window: &Window) {
        let (scroll, child) = self.index_scroll(window);
        // Not drawn yet: nothing out of sight.
        let Some(rows) = scroll.bounds_for_item(child) else {
            return;
        };
        let (row, pitch) = index_rows(super::page::wide(window));
        // A dozen sections: the count is exact as a float.
        let top = rows.top() + pitch * self.index.cursor as f32;
        let view = scroll.bounds();
        let mut offset = scroll.offset();
        if top + offset.y < view.top() {
            offset.y = view.top() - top;
        } else if top + row + offset.y > view.bottom() {
            offset.y = view.bottom() - top - row;
        }
        scroll.set_offset(offset);
    }

    fn index_confirm(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(&section) = SECTIONS.get(self.index.cursor) {
            self.open_section(section, window, cx);
        }
    }

    /// Whether the index is drawn: beside the page in a wide window, or as the narrow page's
    /// first screen.
    pub(crate) fn index_drawn(&self, window: &Window) -> bool {
        super::page::wide(window) || self.listing
    }

    /// The sections, one row each, the one shown marked (`marked`: not on the narrow list,
    /// where none is shown yet), the keyboard's cursor ringed while the index has the focus.
    /// `tall`: the narrow list's rows, a little taller, with a chevron that says they open.
    pub(crate) fn render_index_rows(
        &self,
        marked: bool,
        tall: bool,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<gpui::Div> {
        // Shared: the theme (a count), read while `cx` is lent to the listeners.
        let theme = Arc::clone(cx.theme());
        let focused = self.index.focus.is_focused(window);
        // The keyboard's cursor while the index has the focus; else the section shown.
        let cursor = match focused {
            true => self.index.cursor,
            false => SECTIONS
                .iter()
                .position(|s| *s == self.section)
                .unwrap_or(self.index.cursor),
        };
        let ring = focused && focus_visible(cx);
        let entries: Vec<_> = SECTIONS
            .iter()
            .enumerate()
            .map(|(k, &section)| {
                let on = marked && section == self.section;
                div()
                    .id(("settings-index", section as usize))
                    .relative()
                    .h(index_rows(!tall).0)
                    .px(space::S3)
                    .flex()
                    .items_center()
                    .gap(space::S2)
                    .rounded(radius::SM)
                    .text_scale(if tall { TextSize::Md } else { TextSize::Sm })
                    .text_color(if on { theme.text } else { theme.text_muted })
                    .when(on, |d| d.bg(theme.bg_active))
                    .when(!on, |d| {
                        d.hover(|s| s.bg(theme.bg_hover).text_color(theme.text))
                    })
                    .cursor_pointer()
                    .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.open_section(section, window, cx)
                    }))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .child(OneLine::new(section_name(section))),
                    )
                    .when(tall, |d| {
                        d.child(
                            Icon::new(IconName::ChevronRight)
                                .size(IconSize::Sm)
                                .color(theme.text_faint),
                        )
                    })
                    .when(ring && k == cursor, |d| d.child(focus_ring(radius::SM, cx)))
            })
            // Allocated: a row per section (twelve), once per frame.
            .collect();
        div()
            .id("settings-index")
            .key_context("SettingsIndex")
            .track_focus(&self.index.focus)
            .flex()
            .flex_col()
            // The room `index_rows` counts.
            .gap(space::S1)
            .on_action(
                cx.listener(|this, _: &SelectNextItem, window, cx| {
                    this.index_step(true, window, cx)
                }),
            )
            .on_action(cx.listener(|this, _: &SelectPreviousItem, window, cx| {
                this.index_step(false, window, cx)
            }))
            .on_action(cx.listener(|this, _: &ScrollToStart, window, cx| {
                this.index_jump(Move::First, window, cx)
            }))
            .on_action(
                cx.listener(|this, _: &PageUp, window, cx| {
                    this.index_jump(Move::PageUp, window, cx)
                }),
            )
            .on_action(cx.listener(|this, _: &ScrollToEnd, window, cx| {
                this.index_jump(Move::Last, window, cx)
            }))
            .on_action(cx.listener(|this, _: &PageDown, window, cx| {
                this.index_jump(Move::PageDown, window, cx)
            }))
            .on_action(
                cx.listener(|this, _: &ConfirmItem, window, cx| this.index_confirm(window, cx)),
            )
            .children(entries)
    }

    /// The narrow page's first screen: "Back" to the conversation, the page's title, then the
    /// sections.
    pub(super) fn render_section_list(
        &mut self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Barred<Stateful<gpui::Div>, gpui::ScrollHandle> {
        // Shared: the theme (a count), read while `cx` is lent to the listeners.
        let theme = Arc::clone(cx.theme());
        let rows = self.render_index_rows(false, true, window, cx);
        div()
            .id("settings-sections")
            .size_full()
            .overflow_y_scroll()
            .track_scroll(&self.index.scroll)
            .autoscroll(&self.index.scroll)
            .scrollbar("settings-sections-bar", &self.index.scroll)
            .px(space::S6)
            .py(space::S8)
            .flex()
            .flex_col()
            .gap(space::S4)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(space::S2)
                    .child(
                        IconButton::new(
                            "settings-close",
                            IconName::ChevronLeft,
                            s::settings_back(),
                        )
                        .shortcut("escape")
                        .on_click(cx.listener(|this, _, _, cx| this.close(cx))),
                    )
                    .child(
                        div()
                            .text_scale(TextSize::Xl)
                            .text_color(theme.text)
                            .child(s::settings()),
                    ),
            )
            .child(rows)
    }
}
