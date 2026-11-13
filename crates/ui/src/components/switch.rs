//! A switch: a setting on or off, applied at once. A pill track with a round knob: on, the track
//! filled with the accent and the knob in its own text color; off, the track only outlined and a
//! smaller knob, both in the faint text's color. The two states read apart in either theme by
//! more than the knob's side (a light theme's accent is near black, as dark as a gray rail), and
//! each draws at 3:1 at least on every surface (WCAG 1.4.11). Reached with Tab, toggled by a
//! click, Enter or Space (as a button is);
//! its hit target is the controls' height, wider than what it draws (AGENTS.md §4). Its name is
//! the row it sits in: `label` gives it a tooltip when nothing beside it says what it does.

use std::rc::Rc;

use gpui::{
    App, ElementId, InteractiveElement, IntoElement, MouseButton, ParentElement, RenderOnce,
    SharedString, StatefulInteractiveElement, Styled, Window, div, prelude::FluentBuilder,
};

use crate::components::button::control_focus;
use crate::components::tooltip::Tooltip;
use crate::focus::{focus_ring, focus_visible, note_pointer};
use crate::theme::{ActiveTheme, opacity, radius, size, space};

/// The group a switch's parts light up in, under the pointer anywhere on its hit target.
const GROUP: &str = "switch";

/// What a switch calls with its new state.
type OnToggle = Rc<dyn Fn(&bool, &mut Window, &mut App)>;

#[derive(IntoElement)]
pub struct Switch {
    id: ElementId,
    on: bool,
    disabled: bool,
    tooltip: Option<SharedString>,
    on_toggle: Option<OnToggle>,
}

impl Switch {
    pub fn new(id: impl Into<ElementId>, on: bool) -> Self {
        Self {
            id: id.into(),
            on,
            disabled: false,
            tooltip: None,
            on_toggle: None,
        }
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// What it does, on hover, when no words beside it say so.
    pub fn tooltip(mut self, tooltip: impl Into<SharedString>) -> Self {
        self.tooltip = Some(tooltip.into());
        self
    }

    pub fn on_toggle(mut self, handler: impl Fn(&bool, &mut Window, &mut App) + 'static) -> Self {
        self.on_toggle = Some(Rc::new(handler));
        self
    }
}

impl RenderOnce for Switch {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let focus = control_focus(&self.id, window, cx);
        let ring = !self.disabled && focus_visible(cx) && focus.is_focused(window);
        let on = self.on;
        // Copied out of the theme (`Hsla` is `Copy`): the track's fill, its outline, and the
        // knob, then the same under the pointer.
        let ((fill, line, knob_bg), (fill_hover, line_hover, knob_hover)) = {
            let t = cx.theme();
            let none = gpui::Hsla::transparent_black();
            match on {
                true => (
                    (t.accent, none, t.text_on_accent),
                    (t.accent_hover, none, t.text_on_accent),
                ),
                false => (
                    (none, t.text_faint, t.text_faint),
                    (none, t.text_muted, t.text_muted),
                ),
            }
        };
        let knob_size = match on {
            true => size::SWITCH_KNOB,
            false => size::SWITCH_KNOB_OFF,
        };
        // The knob's inset: the track's height less the knob's, on each side.
        let inset = (size::SWITCH_H - knob_size) / 2.;
        let knob = div()
            .absolute()
            .top(inset)
            .when(on, |d| d.right(inset))
            .when(!on, |d| d.left(inset))
            .size(knob_size)
            .rounded(radius::FULL)
            .bg(knob_bg)
            .when(!self.disabled, |d| {
                d.group_hover(GROUP, |s| s.bg(knob_hover))
            });
        // The outline over the track, inside its edge: the knob keeps its place.
        let outline = div()
            .absolute()
            .inset_0()
            .rounded(radius::FULL)
            .border(size::HAIRLINE)
            .border_color(line)
            .when(!self.disabled, |d| {
                d.group_hover(GROUP, |s| s.border_color(line_hover))
            });
        div()
            .id(self.id)
            // The whole hit target lights the track under the pointer.
            .group(GROUP)
            .flex_none()
            .h(size::CONTROL_SM)
            .px(space::S1)
            .flex()
            .items_center()
            .when(!self.disabled, |d| {
                d.track_focus(&focus)
                    .cursor_pointer()
                    .on_mouse_down(MouseButton::Left, |_, window, cx| {
                        note_pointer(window, cx);
                        window.prevent_default();
                    })
                    .when_some(self.on_toggle, |d, handler| {
                        d.on_click(move |_, window, cx| handler(&!on, window, cx))
                    })
            })
            .when(self.disabled, |d| d.opacity(opacity::DISABLED))
            .when_some(self.tooltip, |d, tip| d.tooltip(Tooltip::text(tip)))
            .child(
                div()
                    .id("track")
                    .relative()
                    .w(size::SWITCH_W)
                    .h(size::SWITCH_H)
                    .rounded(radius::FULL)
                    .bg(fill)
                    .when(!self.disabled, |d| {
                        d.group_hover(GROUP, |s| s.bg(fill_hover))
                    })
                    .when(!on, |d| d.child(outline))
                    .child(knob)
                    .when(ring, |d| d.child(focus_ring(radius::FULL, cx))),
            )
    }
}
