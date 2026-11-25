//! A menu: a list of actions on a popover, driven by the keyboard (arrows, Enter, Escape) as well
//! as the pointer. It emits [`MenuDismissed`] when an item runs or when it should close.

use crate::autoscroll::Autoscroll;
use std::rc::Rc;

use gpui::{
    AnyElement, App, Context, EventEmitter, FocusHandle, Focusable, FontWeight, InteractiveElement,
    IntoElement, KeyBinding, MouseButton, ParentElement, Pixels, Render, ScrollHandle,
    SharedString, StatefulInteractiveElement, Styled, Window, actions, div, prelude::FluentBuilder,
};

use crate::components::kbd::Kbd;
use crate::components::one_line::OneLine;
use crate::components::popover::Popover;
use crate::components::type_ahead::{typed_letter, typed_to};
use crate::focus::note_pointer;
use crate::icon::{Icon, IconName, IconSize};
use crate::theme::{ActiveTheme, StyledExt, TextSize, radius, size, space};

actions!(
    menu,
    [
        /// Highlights the next item.
        SelectNext,
        /// Highlights the previous item.
        SelectPrevious,
        /// Highlights the first item.
        SelectFirst,
        /// Highlights the last item.
        SelectLast,
        /// Runs the highlighted item.
        Confirm,
        /// Closes the menu.
        Cancel
    ]
);

const KEY_CONTEXT: &str = "Menu";

pub(crate) fn init(cx: &mut App) {
    let context = Some(KEY_CONTEXT);
    cx.bind_keys([
        KeyBinding::new("down", SelectNext, context),
        KeyBinding::new("up", SelectPrevious, context),
        KeyBinding::new("home", SelectFirst, context),
        KeyBinding::new("end", SelectLast, context),
        KeyBinding::new("enter", Confirm, context),
        KeyBinding::new("space", Confirm, context),
        KeyBinding::new("escape", Cancel, context),
    ]);
}

/// Emitted when the menu should close: an item ran, Escape, or a click outside.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MenuDismissed;

type Handler = Rc<dyn Fn(&mut Window, &mut App)>;
type SlotRenderer = Rc<dyn Fn(&mut Window, &mut App) -> AnyElement>;

/// One action of a menu.
pub struct MenuItem {
    label: SharedString,
    icon: Option<IconName>,
    detail: Option<SharedString>,
    /// The detail is a short state that matters more than the label's end: it stays whole,
    /// and a long label is cut (`state`).
    state: bool,
    shortcut: Option<SharedString>,
    trailing: Option<SlotRenderer>,
    checked: bool,
    disabled: bool,
    handler: Option<Handler>,
}

impl MenuItem {
    pub fn new(label: impl Into<SharedString>) -> Self {
        Self {
            label: label.into(),
            icon: None,
            detail: None,
            state: false,
            shortcut: None,
            trailing: None,
            checked: false,
            disabled: false,
            handler: None,
        }
    }

    pub fn icon(mut self, icon: IconName) -> Self {
        self.icon = Some(icon);
        self
    }

    /// Secondary text after the label, such as an account name.
    pub fn detail(mut self, detail: impl Into<SharedString>) -> Self {
        self.detail = Some(detail.into());
        self
    }

    /// A short state after the label ("done", "working"): always whole, the label cut before
    /// it when the row is too narrow for both (a task's title may be long).
    pub fn state(mut self, state: impl Into<SharedString>) -> Self {
        self.detail = Some(state.into());
        self.state = true;
        self
    }

    /// In GPUI keystroke syntax (`secondary-n`).
    /// a1pa's keys for its action: the user's show in their place, none if taken away
    /// (`hints::shown`).
    pub fn shortcut(mut self, shortcut: impl Into<SharedString>) -> Self {
        self.shortcut = crate::hints::shown(shortcut.into());
        self
    }

    /// Custom content at the end of the row, such as a usage gauge.
    pub fn trailing(
        mut self,
        render: impl Fn(&mut Window, &mut App) -> AnyElement + 'static,
    ) -> Self {
        self.trailing = Some(Rc::new(render));
        self
    }

    /// Marks the current choice with a check.
    pub fn checked(mut self, checked: bool) -> Self {
        self.checked = checked;
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    pub fn on_select(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.handler = Some(Rc::new(handler));
        self
    }
}

pub enum MenuEntry {
    Item(MenuItem),
    /// A quiet section title.
    Header(SharedString),
    Separator,
}

impl From<MenuItem> for MenuEntry {
    fn from(item: MenuItem) -> Self {
        MenuEntry::Item(item)
    }
}

pub struct Menu {
    focus_handle: FocusHandle,
    entries: Vec<MenuEntry>,
    highlighted: Option<usize>,
    width: Pixels,
    /// At most this tall, its rows scrolled (a long list of models): None, as tall as its rows.
    max_height: Option<Pixels>,
    scroll: ScrollHandle,
}

impl EventEmitter<MenuDismissed> for Menu {}

impl Focusable for Menu {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Menu {
    /// A menu that takes focus right away, so the keyboard drives it as soon as it opens.
    pub fn new(entries: Vec<MenuEntry>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus_handle = cx.focus_handle();
        window.focus(&focus_handle);
        let highlighted = entries
            .iter()
            .position(|entry| matches!(entry, MenuEntry::Item(item) if item.checked));
        let scroll = ScrollHandle::new();
        // The choice in force in view when a long menu opens on it.
        if let Some(ix) = highlighted {
            scroll.scroll_to_item(ix);
        }
        Self {
            focus_handle,
            entries,
            highlighted,
            width: size::MENU_WIDTH,
            max_height: None,
            scroll,
        }
    }

    pub fn width(mut self, width: Pixels) -> Self {
        self.width = width;
        self
    }

    /// At most `height` tall, its rows scrolled; the highlighted one is kept in view.
    pub fn max_height(mut self, height: Pixels) -> Self {
        self.max_height = Some(height);
        self
    }

    /// The width, set once the menu is made (a context menu opened by `PointerMenu`).
    pub fn set_width(&mut self, width: Pixels) {
        self.width = width;
    }

    fn selectable(&self, ix: usize) -> bool {
        matches!(self.entries.get(ix), Some(MenuEntry::Item(item)) if !item.disabled)
    }

    fn step(&mut self, forward: bool, cx: &mut Context<Self>) {
        let len = self.entries.len();
        if len == 0 {
            return;
        }
        let mut ix = match (self.highlighted, forward) {
            (Some(ix), true) => (ix + 1) % len,
            (Some(ix), false) => (ix + len - 1) % len,
            (None, true) => 0,
            (None, false) => len - 1,
        };
        for _ in 0..len {
            if self.selectable(ix) {
                self.highlighted = Some(ix);
                self.scroll.scroll_to_item(ix);
                cx.notify();
                return;
            }
            ix = if forward {
                (ix + 1) % len
            } else {
                (ix + len - 1) % len
            };
        }
    }

    fn select_next(&mut self, _: &SelectNext, _: &mut Window, cx: &mut Context<Self>) {
        self.step(true, cx);
    }

    fn select_previous(&mut self, _: &SelectPrevious, _: &mut Window, cx: &mut Context<Self>) {
        self.step(false, cx);
    }

    fn select_first(&mut self, _: &SelectFirst, _: &mut Window, cx: &mut Context<Self>) {
        self.highlighted = None;
        self.step(true, cx);
    }

    fn select_last(&mut self, _: &SelectLast, _: &mut Window, cx: &mut Context<Self>) {
        self.highlighted = None;
        self.step(false, cx);
    }

    fn confirm(&mut self, _: &Confirm, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(ix) = self.highlighted {
            self.run(ix, window, cx);
        }
    }

    fn cancel(&mut self, _: &Cancel, _: &mut Window, cx: &mut Context<Self>) {
        cx.emit(MenuDismissed);
    }

    /// A letter typed: the next item that begins with it (`typed_to`), kept in view.
    fn type_ahead(&mut self, ev: &gpui::KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let Some(typed) = typed_letter(&ev.keystroke) else {
            return;
        };
        let entries = &self.entries;
        let to = typed_to(entries.len(), self.highlighted, typed, |k| {
            match entries.get(k) {
                Some(MenuEntry::Item(item)) if !item.disabled => Some(item.label.as_ref()),
                _ => None,
            }
        });
        // A letter no item begins with does nothing, and goes no further either.
        cx.stop_propagation();
        if let Some(k) = to {
            self.highlighted = Some(k);
            self.scroll.scroll_to_item(k);
            cx.notify();
        }
    }

    fn run(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(MenuEntry::Item(item)) = self.entries.get(ix) else {
            return;
        };
        if item.disabled {
            return;
        }
        let handler = item.handler.clone();
        cx.emit(MenuDismissed);
        if let Some(handler) = handler {
            handler(window, cx);
        }
    }

    fn render_item(
        &self,
        ix: usize,
        item: &MenuItem,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = cx.theme().clone();
        let highlighted = self.highlighted == Some(ix);
        let trailing = item.trailing.as_ref().map(|render| render(window, cx));
        div()
            .id(("menu-item", ix))
            .flex()
            .items_center()
            .gap(space::S2)
            .h(size::CONTROL_MD)
            .px(space::S2)
            .rounded(radius::SM)
            .text_scale(TextSize::Md)
            .when(highlighted, |this| this.bg(theme.bg_active))
            .when(item.disabled, |this| this.text_color(theme.text_faint))
            .when(!item.disabled, |this| {
                this.cursor_pointer()
                    .on_hover(cx.listener(move |menu, hovered: &bool, _, cx| {
                        if *hovered && menu.highlighted != Some(ix) {
                            menu.highlighted = Some(ix);
                            cx.notify();
                        }
                    }))
                    .on_mouse_down(MouseButton::Left, |_, window, cx| {
                        note_pointer(window, cx);
                    })
                    .on_click(cx.listener(move |menu, _, window, cx| menu.run(ix, window, cx)))
            })
            .when_some(item.icon, |this, icon| {
                this.child(Icon::new(icon).size(IconSize::Md).color(theme.text_muted))
            })
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .items_baseline()
                    .gap(space::S2)
                    .overflow_hidden()
                    .map(|this| match item.state {
                        // Flex: a block holding a line in a row is laid out at no width when the
                        // row measures it (`OneLine`).
                        true => this.child(
                            div()
                                .flex()
                                .min_w_0()
                                .child(OneLine::new(item.label.clone())),
                        ),
                        false => this.child(div().flex_none().child(item.label.clone())),
                    })
                    .when_some(item.detail.clone(), |this, detail| {
                        this.child(
                            // Flex, as above.
                            div()
                                .flex()
                                .min_w_0()
                                .when(item.state, |this| this.flex_none())
                                .text_scale(TextSize::Sm)
                                .text_color(theme.text_muted)
                                .child(OneLine::new(detail)),
                        )
                    }),
            )
            .children(trailing)
            .when_some(item.shortcut.clone(), |this, shortcut| {
                this.child(Kbd::keystroke(&shortcut))
            })
            .when(item.checked, |this| {
                this.child(
                    Icon::new(IconName::Check)
                        .size(IconSize::Md)
                        .color(theme.accent),
                )
            })
            .into_any_element()
    }
}

impl Render for Menu {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let mut rows = Vec::with_capacity(self.entries.len());
        for ix in 0..self.entries.len() {
            let row = match &self.entries[ix] {
                MenuEntry::Item(item) => self.render_item(ix, item, window, cx),
                MenuEntry::Header(title) => div()
                    .px(space::S2)
                    .pt(space::S2)
                    .pb(space::S1)
                    .text_scale(TextSize::Xs)
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(theme.text_muted)
                    .child(title.clone())
                    .into_any_element(),
                MenuEntry::Separator => div()
                    .my(space::S1)
                    .mx(space::S2)
                    .h(size::HAIRLINE)
                    .bg(theme.border)
                    .into_any_element(),
            };
            rows.push(row);
        }

        div()
            .key_context(KEY_CONTEXT)
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(Self::select_next))
            .on_action(cx.listener(Self::select_previous))
            .on_action(cx.listener(Self::select_first))
            .on_action(cx.listener(Self::select_last))
            .on_action(cx.listener(Self::confirm))
            .on_action(cx.listener(Self::cancel))
            .on_key_down(cx.listener(Self::type_ahead))
            .on_mouse_down_out(cx.listener(|_, _, _, cx| cx.emit(MenuDismissed)))
            .child(match self.max_height {
                None => Popover::new().width(self.width).children(rows),
                Some(height) => Popover::new().width(self.width).max_height(height).child(
                    div()
                        .id("menu-rows")
                        .min_h_0()
                        .flex()
                        .flex_col()
                        .overflow_y_scroll()
                        .track_scroll(&self.scroll)
                        .autoscroll(&self.scroll)
                        // Each row keeps its height: the list scrolls rather than shrinks them.
                        .children(rows.into_iter().map(|row| div().flex_none().child(row))),
                ),
            })
    }
}
