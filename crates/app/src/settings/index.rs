//! The index of the settings' sections: beside the page when it has the room, a menu at its top
//! when it does not. A click brings a section to the top, and the section in view is marked as
//! the page scrolls. It is a zone of F6: the arrows walk it, Enter goes to the section.

use alpaa_engine::setting_list::{Section, section_name};
use alpaa_ui::focus::focus_ring;
use alpaa_ui::{
    ActiveTheme, IconName, Menu, MenuDismissed, MenuEntry, MenuItem, OneLine, StyledExt, TextSize,
    floating, focus_visible, radius, size, space,
};
use gpui::{
    AnyElement, AppContext, Context, Entity, FocusHandle, InteractiveElement, IntoElement,
    MouseButton, ParentElement, Pixels, ScrollHandle, SharedString, Stateful,
    StatefulInteractiveElement, Styled, Subscription, Window, div, prelude::FluentBuilder, px, svg,
};

use super::Settings;
use crate::actions::{ConfirmItem, SelectNextItem, SelectPreviousItem};

/// The index's state.
pub(super) struct Index {
    /// What holds the index for the keyboard (a zone of F6).
    pub(super) focus: FocusHandle,
    /// The keyboard's cursor among the sections shown.
    cursor: usize,
    /// A section chosen in the index, and the page's offset once it was brought up: it stays
    /// marked until the page is scrolled by hand (the last sections may never reach the top).
    chosen: Option<(Section, Option<Pixels>)>,
    /// The narrow page's menu of sections, while it is open.
    menu: Option<(Entity<Menu>, Subscription)>,
    /// The sections of the last frame, in order, with the index of their title among the
    /// page's children.
    pub(super) shown: Vec<(Section, usize)>,
}

impl Index {
    pub(super) fn new(cx: &mut Context<Settings>) -> Index {
        Index {
            focus: cx.focus_handle(),
            cursor: 0,
            chosen: None,
            menu: None,
            shown: Vec::new(),
        }
    }

    /// The section in view: the one chosen, until the page moves by hand; else the last whose
    /// title has gone above a third of the page; at the very end, the last one.
    pub(super) fn active(&mut self, scroll: &ScrollHandle) -> Option<Section> {
        let offset = scroll.offset().y;
        if let Some((section, at)) = self.chosen {
            match at {
                Some(at) if (at - offset).abs() > px(1.) => self.chosen = None,
                _ => return Some(section),
            }
        }
        let (first, _) = *self.shown.first()?;
        let max = scroll.max_offset().height;
        if max > px(0.) && -offset >= max - px(1.) {
            return self.shown.last().map(|(s, _)| *s);
        }
        let bounds = scroll.bounds();
        let line = bounds.top() + bounds.size.height / 3.;
        let mut active = first;
        for (section, ix) in &self.shown {
            match scroll.bounds_for_item(*ix) {
                Some(b) if b.top() + offset <= line => active = *section,
                _ => break,
            }
        }
        Some(active)
    }

    /// The page brought a chosen section up: from now on, a move of the page by hand lets the
    /// spy mark the section in view again.
    pub(super) fn settled(&mut self, scroll: &ScrollHandle) {
        if let Some((_, at)) = &mut self.chosen {
            *at = Some(scroll.offset().y);
        }
    }
}

impl Settings {
    /// Brings `section` to the top of the page, marked in the index.
    pub(super) fn go_to(&mut self, section: Section, window: &mut Window, cx: &mut Context<Self>) {
        self.index.chosen = Some((section, None));
        if let Some(k) = self.index.shown.iter().position(|(s, _)| *s == section) {
            self.index.cursor = k;
        }
        self.revealing_section = Some((section, super::REVEAL_FRAMES));
        self.close_index_menu(window, cx);
        cx.notify();
    }

    fn index_step(&mut self, forward: bool, cx: &mut Context<Self>) {
        let n = self.index.shown.len();
        if n == 0 {
            return;
        }
        self.index.cursor = if forward {
            (self.index.cursor + 1).min(n - 1)
        } else {
            self.index.cursor.saturating_sub(1)
        };
        cx.notify();
    }

    fn index_confirm(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(&(section, _)) = self.index.shown.get(self.index.cursor) {
            self.go_to(section, window, cx);
        }
    }

    /// The index beside the page: one line per section, the one in view marked, the keyboard's
    /// cursor ringed while the index has the focus.
    pub(super) fn render_index(
        &mut self,
        active: Option<Section>,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<gpui::Div> {
        let theme = cx.theme().clone();
        let focused = self.index.focus.is_focused(window);
        // While the index does not have the focus, its cursor follows the section in view.
        if !focused
            && let Some(k) = self
                .index
                .shown
                .iter()
                .position(|(s, _)| Some(*s) == active)
        {
            self.index.cursor = k;
        }
        let ring = focused && focus_visible(cx);
        let entries = self
            .index
            .shown
            .iter()
            .enumerate()
            .map(|(k, &(section, _))| {
                let on = Some(section) == active;
                div()
                    .id(("settings-index", section as usize))
                    .relative()
                    .h(size::CONTROL_SM)
                    .px(space::S3)
                    .flex()
                    .items_center()
                    .rounded(radius::SM)
                    .text_scale(TextSize::Sm)
                    .text_color(if on { theme.text } else { theme.text_muted })
                    .when(on, |d| d.bg(theme.bg_active))
                    .when(!on, |d| {
                        d.hover(|s| s.bg(theme.bg_hover).text_color(theme.text))
                    })
                    .cursor_pointer()
                    .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
                    .on_click(
                        cx.listener(move |this, _, window, cx| this.go_to(section, window, cx)),
                    )
                    .child(OneLine::new(section_name(section)))
                    .when(ring && k == self.index.cursor, |d| {
                        d.child(focus_ring(radius::SM, cx))
                    })
            });
        // The children are built before the container: they borrow the theme and the cursor.
        let entries: Vec<_> = entries.collect();
        div()
            .id("settings-index")
            .key_context("SettingsIndex")
            .track_focus(&self.index.focus)
            .w(size::PAGE_INDEX)
            .flex()
            .flex_col()
            .gap(space::S1)
            .on_action(cx.listener(|this, _: &SelectNextItem, _, cx| this.index_step(true, cx)))
            .on_action(
                cx.listener(|this, _: &SelectPreviousItem, _, cx| this.index_step(false, cx)),
            )
            .on_action(
                cx.listener(|this, _: &ConfirmItem, window, cx| this.index_confirm(window, cx)),
            )
            .children(entries)
    }

    /// The index of a narrow page: the section in view, at the top of the page, opening a menu
    /// of the sections. It holds the index's focus: Enter or the down arrow open it.
    pub(super) fn render_index_menu(
        &self,
        active: Option<Section>,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = cx.theme().clone();
        let open = self.index.menu.as_ref().map(|(m, _)| m.clone());
        let ring = self.index.focus.is_focused(window) && focus_visible(cx);
        let label = active.map(section_name).unwrap_or_default();
        let trigger = div()
            .id("settings-index-menu")
            .key_context("SettingsIndex")
            .track_focus(&self.index.focus)
            .relative()
            .h(size::CONTROL_SM)
            .min_w_0()
            .px(space::S2)
            .flex()
            .items_center()
            .gap(space::S1)
            .rounded(radius::SM)
            .text_scale(TextSize::Sm)
            .text_color(theme.text_muted)
            .when(open.is_some(), |d| {
                d.bg(theme.bg_active).text_color(theme.text)
            })
            .hover(|s| s.bg(theme.bg_hover).text_color(theme.text))
            .cursor_pointer()
            .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
            .on_click(cx.listener(|this, _, window, cx| this.toggle_index_menu(window, cx)))
            .on_action(
                cx.listener(|this, _: &SelectNextItem, window, cx| {
                    this.open_index_menu(window, cx)
                }),
            )
            .on_action(
                cx.listener(|this, _: &ConfirmItem, window, cx| this.open_index_menu(window, cx)),
            )
            .child(OneLine::new(label))
            .child(
                svg()
                    .path(IconName::ChevronDown.path())
                    .size(alpaa_ui::IconSize::Sm.pixels())
                    .flex_none()
                    .text_color(theme.text_faint),
            )
            .when(ring, |d| d.child(focus_ring(radius::SM, cx)));
        div()
            .relative()
            .min_w_0()
            .flex()
            .child(trigger)
            .when_some(open, |d, menu| {
                d.child(
                    div()
                        .absolute()
                        .top_full()
                        .right_0()
                        .child(floating(div().pt(space::S1).child(menu))),
                )
            })
            .into_any_element()
    }

    fn toggle_index_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.index.menu.is_some() {
            self.close_index_menu(window, cx);
        } else {
            self.open_index_menu(window, cx);
        }
    }

    fn open_index_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.index.menu.is_some() {
            return;
        }
        let weak = cx.entity().downgrade();
        // The section in view, as the menu's trigger says it (the cursor follows only the wide
        // index).
        let active = self.active_section;
        // One item per section shown, each holding a share of the page to bring it up.
        let entries: Vec<MenuEntry> = self
            .index
            .shown
            .iter()
            .map(|&(section, _)| {
                let weak = weak.clone();
                MenuEntry::Item(
                    MenuItem::new(SharedString::new_static(section_name(section)))
                        .checked(Some(section) == active)
                        .on_select(move |window, cx| {
                            let _ = weak.update(cx, |this, cx| this.go_to(section, window, cx));
                        }),
                )
            })
            .collect();
        let menu = cx.new(|cx| Menu::new(entries, window, cx));
        let dismissed = cx.subscribe_in(
            &menu,
            window,
            |this: &mut Settings, _, _: &MenuDismissed, window, cx| {
                this.close_index_menu(window, cx)
            },
        );
        self.index.menu = Some((menu, dismissed));
        cx.notify();
    }

    fn close_index_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.index.menu.take().is_some() {
            window.focus(&self.index.focus);
            cx.notify();
        }
    }
}
