//! Icon-only buttons. The label is mandatory: it is the tooltip on hover and on keyboard focus,
//! and the accessible name of the control (AGENTS.md §4).

use std::rc::Rc;

use gpui::{
    App, ClickEvent, Corner, ElementId, InteractiveElement, IntoElement, MouseButton,
    ParentElement, RenderOnce, SharedString, StatefulInteractiveElement, Styled, Window, anchored,
    deferred, div, prelude::FluentBuilder, svg,
};

use crate::components::button::{
    ButtonSize, ButtonVariant, CONTROL_GROUP, ClickHandler, control_focus, palette,
};
use crate::components::kbd::Kbd;
use crate::components::tooltip::{Tooltip, bubble};
use crate::focus::{focus_ring, focus_visible, note_pointer};
use crate::hints::shortcut_hints;
use crate::icon::{IconName, IconSize};
use crate::theme::{ActiveTheme, opacity, radius, space};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum IconButtonShape {
    #[default]
    Square,
    /// For a lone primary action, like Send.
    Circle,
}

#[derive(IntoElement)]
pub struct IconButton {
    id: ElementId,
    icon: IconName,
    label: SharedString,
    shortcut: Option<SharedString>,
    variant: ButtonVariant,
    size: ButtonSize,
    shape: IconButtonShape,
    disabled: bool,
    selected: bool,
    reveal_group: Option<SharedString>,
    /// Shown even outside its group's hover (its row has the keyboard's focus).
    revealed: bool,
    tab_stop: bool,
    /// Its shortcut hint shows beside it rather than below (what is below must stay readable).
    hint_beside: bool,
    /// Its shortcut hint shows below it, ending where it ends: a hint wider than a small button
    /// beside another stays clear of the next one's.
    hint_end: bool,
    /// Its tooltip shows on hover (not while the menu it opened says it all).
    tip: bool,
    on_click: Option<ClickHandler>,
}

impl IconButton {
    /// `label` names the action ("Copy code"); it is shown as the tooltip.
    pub fn new(id: impl Into<ElementId>, icon: IconName, label: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            icon,
            label: label.into(),
            shortcut: None,
            variant: ButtonVariant::Ghost,
            size: ButtonSize::Sm,
            shape: IconButtonShape::default(),
            disabled: false,
            selected: false,
            reveal_group: None,
            revealed: false,
            tab_stop: true,
            hint_beside: false,
            hint_end: false,
            tip: true,
            on_click: None,
        }
    }

    /// No tooltip on hover while `open`: the menu it opened names it, and the tooltip would
    /// cover what is beside it.
    pub fn menu_open(mut self, open: bool) -> Self {
        self.tip = !open;
        self
    }

    /// Shown in the tooltip, in GPUI keystroke syntax (`secondary-c`).
    /// a1pa's keys for its action: the user's show in their place, none if taken away
    /// (`hints::shown`).
    pub fn shortcut(mut self, shortcut: impl Into<SharedString>) -> Self {
        self.shortcut = crate::hints::shown(shortcut.into());
        self
    }

    pub fn variant(mut self, variant: ButtonVariant) -> Self {
        self.variant = variant;
        self
    }

    pub fn size(mut self, size: ButtonSize) -> Self {
        self.size = size;
        self
    }

    pub fn shape(mut self, shape: IconButtonShape) -> Self {
        self.shape = shape;
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// A toggle that is on (for example the sidebar button while the sidebar is open).
    pub fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }

    /// Keeps the button transparent until the pointer is over the element that carries `group`
    /// (`.group(...)`), or until it has keyboard focus. It stays a tab stop meanwhile.
    pub fn reveal_on_hover(mut self, group: impl Into<SharedString>) -> Self {
        self.reveal_group = Some(group.into());
        self
    }

    /// Shows a button kept for its group's hover (`reveal_on_hover`) anyway: its row has the
    /// keyboard's focus, and what shows on hover shows on focus too (AGENTS.md §3).
    pub fn revealed(mut self, revealed: bool) -> Self {
        self.revealed = revealed;
        self
    }

    /// Out of the Tab order: what it does is reached from the keyboard another way (a list's
    /// cursor and its keys), so Tab does not stop at it in every row.
    pub fn tab_stop(mut self, tab_stop: bool) -> Self {
        self.tab_stop = tab_stop;
        self
    }

    /// Its shortcut hint (Cmd/Ctrl held) shows on its right rather than below it: for a button
    /// whose underside holds text, like the first label of a list.
    pub fn hint_beside(mut self, beside: bool) -> Self {
        self.hint_beside = beside;
        self
    }

    /// Its shortcut hint (Cmd/Ctrl held) shows below it, its right edge on the button's: for a
    /// small button with another on its right, whose hint shows under that one.
    pub fn hint_end(mut self, end: bool) -> Self {
        self.hint_end = end;
        self
    }

    pub fn on_click(
        mut self,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_click = Some(Rc::new(handler));
        self
    }
}

impl RenderOnce for IconButton {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme().clone();
        let colors = palette(self.variant, &theme);
        let focus = control_focus(&self.id, window, cx).tab_stop(self.tab_stop);
        let interactive = !self.disabled;
        let ring = interactive && focus_visible(cx) && focus.is_focused(window);
        // Cmd/Ctrl held: its keys show under it, over what is below, taking no room.
        let hidden = self.reveal_group.is_some() && !self.revealed && !ring;
        let hint = self
            .shortcut
            .clone()
            .filter(|_| interactive && !hidden && !ring && shortcut_hints(cx))
            // Only what Cmd/Ctrl opens: F2 shown while Ctrl is held would read as Ctrl+F2.
            .filter(|keys| keys.starts_with("secondary-"));
        let corner = match self.shape {
            IconButtonShape::Square => radius::SM,
            IconButtonShape::Circle => radius::FULL,
        };
        let edge = self.size.height();
        let (fg, bg) = match self.selected {
            true => (colors.hover_fg, Some(colors.bg.unwrap_or(theme.bg_active))),
            false => (colors.fg, colors.bg),
        };

        div()
            .id(self.id)
            .group(CONTROL_GROUP)
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(edge)
            .rounded(corner)
            .when_some(bg, |this, bg| this.bg(bg))
            .when(interactive, |this| {
                this.track_focus(&focus)
                    .cursor_pointer()
                    .hover(|style| style.bg(colors.hover_bg))
                    .active(|style| style.bg(colors.pressed_bg))
                    .on_mouse_down(MouseButton::Left, |_, window, cx| {
                        note_pointer(window, cx);
                        window.prevent_default();
                    })
                    .when_some(self.on_click, |this, handler| {
                        this.on_click(move |event, window, cx| handler(event, window, cx))
                    })
            })
            // Disabled too: an icon is never left without its name (AGENTS.md §4), but for the
            // menu it opened, which names it.
            .when(self.tip, |this| {
                this.tooltip(Tooltip::builder(self.label.clone(), self.shortcut.clone()))
            })
            .when(self.disabled, |this| this.opacity(opacity::DISABLED))
            .when_some(
                self.reveal_group
                    .filter(|_| !ring && !self.selected && !self.revealed),
                |this, group| {
                    this.opacity(0.)
                        .group_hover(group, |style| style.opacity(1.))
                },
            )
            .child(
                svg()
                    .path(self.icon.path())
                    .size(IconSize::Md.pixels())
                    .flex_none()
                    .text_color(fg)
                    .when(interactive, |svg| {
                        svg.group_hover(CONTROL_GROUP, |style| style.text_color(colors.hover_fg))
                    }),
            )
            .when_some(hint, |this, keys| {
                let chip = Kbd::keystroke(held_off(&keys));
                let (at, chip, corner) = if self.hint_beside {
                    (
                        div().absolute().top_0().left_full(),
                        div().pl(space::S1).pt(space::S1).child(chip),
                        Corner::TopLeft,
                    )
                } else if self.hint_end {
                    (
                        div().absolute().top_full().right_0(),
                        div().pt(space::S1).child(chip),
                        Corner::TopRight,
                    )
                } else {
                    (
                        div().absolute().top_full().left_0(),
                        div().pt(space::S1).child(chip),
                        Corner::TopLeft,
                    )
                };
                let anchored = anchored()
                    .anchor(corner)
                    .snap_to_window_with_margin(space::S2);
                this.child(at.child(deferred(anchored.child(chip)).with_priority(1)))
            })
            .when(ring, |this| {
                this.child(focus_ring(corner, cx)).child(
                    // The hover tooltip never shows for keyboard users: show the label below.
                    div().absolute().top_full().left_0().child(
                        deferred(anchored().snap_to_window_with_margin(space::S2).child(
                            div().pt(space::S2).child(bubble(
                                &self.label,
                                self.shortcut.as_ref(),
                                &theme,
                            )),
                        ))
                        .with_priority(1),
                    ),
                )
            })
    }
}

/// A shortcut without the Cmd/Ctrl being held to show it: `secondary-shift-g` reads Shift G under
/// its button, short enough not to run into its neighbour's.
pub(crate) fn held_off(keys: &str) -> &str {
    keys.strip_prefix("secondary-").unwrap_or(keys)
}
