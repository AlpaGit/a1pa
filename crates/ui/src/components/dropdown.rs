//! A dropdown: one choice among many (a model, a language), its value on a quiet button with a
//! chevron; a click, Enter or Space opens its menu below it, toward the line's start, the value
//! in force checked; the menu's keys choose (arrows, Enter, Escape), and the focus comes back to
//! the button once it closes. Its menu is made when it opens, from what its owner gives then.

use std::sync::Arc;

use std::rc::Rc;

use gpui::{
    App, AppContext, ElementId, Entity, FocusHandle, FontWeight, InteractiveElement, IntoElement,
    MouseButton, ParentElement, Pixels, RenderOnce, SharedString, StatefulInteractiveElement,
    Styled, Subscription, Window, div, prelude::FluentBuilder, svg,
};

use crate::components::button::control_focus;
use crate::components::menu::{Menu, MenuDismissed, MenuEntry};
use crate::components::one_line::OneLine;
use crate::components::popover::floating_end;
use crate::focus::{focus_ring, focus_visible, note_pointer};
use crate::icon::IconName;
use crate::theme::{ActiveTheme, StyledExt, TextSize, opacity, radius, size, space};

/// What a dropdown's menu holds, made when it opens.
type Entries = Rc<dyn Fn(&mut Window, &mut App) -> Vec<MenuEntry>>;

/// The menu of a dropdown while it is open, and what closes it; and whether the press under
/// way began on the button while the menu was open (the press closes it, its click does not
/// open it again).
#[derive(Default)]
struct Open {
    menu: Option<(Entity<Menu>, Subscription)>,
    pressed_open: bool,
}

#[derive(IntoElement)]
pub struct Dropdown {
    id: ElementId,
    value: SharedString,
    entries: Option<Entries>,
    menu_width: Pixels,
    menu_height: Option<Pixels>,
    /// At most this wide, its value cut first; None: as wide as its value.
    max_width: Option<Pixels>,
    disabled: bool,
}

impl Dropdown {
    pub fn new(id: impl Into<ElementId>, value: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            value: value.into(),
            entries: None,
            menu_width: size::MENU_WIDTH,
            menu_height: None,
            max_width: None,
            disabled: false,
        }
    }

    /// At most `width` wide: a long value is cut (`OneLine`) rather than the words beside it.
    pub fn max_width(mut self, width: Pixels) -> Self {
        self.max_width = Some(width);
        self
    }

    /// The menu's items, each with what it does when chosen.
    pub fn entries(
        mut self,
        entries: impl Fn(&mut Window, &mut App) -> Vec<MenuEntry> + 'static,
    ) -> Self {
        self.entries = Some(Rc::new(entries));
        self
    }

    pub fn menu_width(mut self, width: Pixels) -> Self {
        self.menu_width = width;
        self
    }

    /// The menu at most this tall, its items scrolled.
    pub fn menu_height(mut self, height: Pixels) -> Self {
        self.menu_height = Some(height);
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
}

/// Opens the menu of the dropdown whose state is `open`, made of `entries`; it closes on a
/// choice, Escape or a click beside it, the focus back on `focus` when the menu still held it
/// (a click into a field beside it leaves the focus there).
fn open_menu(
    open: &Entity<Open>,
    entries: &Entries,
    (width, height): (Pixels, Option<Pixels>),
    focus: FocusHandle,
    window: &mut Window,
    cx: &mut App,
) {
    let items = entries(window, cx);
    let menu = cx.new(|cx| {
        let menu = Menu::new(items, window, cx).width(width);
        match height {
            Some(h) => menu.max_height(h),
            None => menu,
        }
    });
    // A handle to the state, for the subscription that clears it (a count, not a copy).
    let state = Entity::clone(open);
    let closed = window.subscribe(&menu, cx, move |menu, _: &MenuDismissed, window, cx| {
        let held = gpui::Focusable::focus_handle(menu.read(cx), cx).contains_focused(window, cx);
        // Taken out of the state once this event is over: the subscription is what runs now.
        // Shares for the deferred call (counts).
        let (state, focus) = (Entity::clone(&state), focus.clone());
        window.defer(cx, move |window, cx| {
            state.update(cx, |o, cx| {
                o.menu = None;
                cx.notify();
            });
            if held {
                window.focus(&focus);
            }
        });
    });
    open.update(cx, |o, cx| {
        o.menu = Some((menu, closed));
        cx.notify();
    });
}

impl RenderOnce for Dropdown {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        // Shared: the theme (a count), read while `cx` is lent to the listeners.
        let theme = Arc::clone(cx.theme());
        let focus = control_focus(&self.id, window, cx);
        let open =
            // The state's key, made of the dropdown's id (a count or a small copy).
            window.use_keyed_state(ElementId::from((self.id.clone(), "menu")), cx, |_, _| {
                Open::default()
            });
        // A handle to the menu shown (a count), drawn below the button.
        let menu = open.read(cx).menu.as_ref().map(|(m, _)| m.clone());
        let ring =
            !self.disabled && menu.is_none() && focus_visible(cx) && focus.is_focused(window);
        let interactive = !self.disabled && self.entries.is_some();
        let sizes = (self.menu_width, self.menu_height);
        div()
            .relative()
            .flex_none()
            .min_w_0()
            .when_some(self.max_width, |d, w| d.max_w(w))
            .flex()
            .child(
                div()
                    .id(self.id)
                    .relative()
                    .h(size::CONTROL_SM)
                    .min_w_0()
                    .pl(space::S3)
                    .pr(space::S2)
                    .flex()
                    .items_center()
                    .gap(space::S2)
                    .rounded(radius::SM)
                    .bg(theme.bg_active)
                    .text_scale(TextSize::Sm)
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(theme.text)
                    .when(menu.is_some(), |d| d.bg(theme.bg_pressed))
                    .when(interactive, |d| {
                        // Shared with the click: the state and the entries outlive this frame.
                        // Counts all three: the state, the entries' closure and the focus.
                        let (state, entries) =
                            (Entity::clone(&open), self.entries.as_ref().map(Rc::clone));
                        let back = focus.clone();
                        d.track_focus(&focus)
                            .cursor_pointer()
                            .hover(|s| s.bg(theme.bg_pressed))
                            .on_mouse_down(MouseButton::Left, {
                                // A share of the state for the press (a count).
                                let state = Entity::clone(&state);
                                move |_, window, cx| {
                                    note_pointer(window, cx);
                                    window.prevent_default();
                                    let open = state.read(cx).menu.is_some();
                                    state.update(cx, |o, _| o.pressed_open = open);
                                }
                            })
                            .on_click(move |_, window, cx| {
                                // The press that began on the open menu's button closed it.
                                let pressed_open = state.read(cx).pressed_open;
                                state.update(cx, |o, _| o.pressed_open = false);
                                if pressed_open || state.read(cx).menu.is_some() {
                                    return;
                                }

                                if let Some(entries) = &entries {
                                    // A share of the focus (a count) for the menu.
                                    open_menu(&state, entries, sizes, back.clone(), window, cx);
                                }
                            })
                    })
                    .when(self.disabled, |d| d.opacity(opacity::DISABLED))
                    .child(OneLine::new(self.value))
                    .child(
                        svg()
                            .path(IconName::ChevronDown.path())
                            .size(size::ICON_SM)
                            .flex_none()
                            .text_color(theme.text_faint),
                    )
                    .when(ring, |d| d.child(focus_ring(radius::SM, cx))),
            )
            .when_some(menu, |d, menu| {
                d.child(
                    div()
                        .absolute()
                        .top_full()
                        .right_0()
                        .child(floating_end(div().pt(space::S1).child(menu))),
                )
            })
    }
}
