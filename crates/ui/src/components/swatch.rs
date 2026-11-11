//! A color to pick, as a round chip: its name is its tooltip and its accessible name (AGENTS.md
//! §4), the chosen one wears a ring in the text's color, and an empty ring says "none". Like the
//! buttons, it does not take focus when clicked; Tab reaches it, Enter or Space picks it.

use std::rc::Rc;

use gpui::{
    App, ClickEvent, ElementId, Hsla, InteractiveElement, IntoElement, MouseButton, ParentElement,
    RenderOnce, SharedString, StatefulInteractiveElement, Styled, Window, anchored, deferred, div,
    prelude::FluentBuilder,
};

use crate::components::button::{ClickHandler, control_focus};
use crate::components::tooltip::{Tooltip, bubble};
use crate::focus::{focus_ring, focus_visible, note_pointer};
use crate::theme::{ActiveTheme, radius, size, space};

#[derive(IntoElement)]
pub struct Swatch {
    id: ElementId,
    /// None: no color (the choice of none).
    color: Option<Hsla>,
    label: SharedString,
    selected: bool,
    on_click: Option<ClickHandler>,
}

impl Swatch {
    /// `label` names the color ("Red"); it is shown as the tooltip.
    pub fn new(
        id: impl Into<ElementId>,
        color: Option<Hsla>,
        label: impl Into<SharedString>,
    ) -> Self {
        Self {
            id: id.into(),
            color,
            label: label.into(),
            selected: false,
            on_click: None,
        }
    }

    pub fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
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

impl RenderOnce for Swatch {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme().clone();
        let focus = control_focus(&self.id, window, cx);
        let ring = focus_visible(cx) && focus.is_focused(window);
        let chip = div().size(size::SWATCH).rounded(radius::FULL).flex_none();
        let chip = match self.color {
            Some(color) => chip.bg(color),
            None => chip.border(size::RING).border_color(theme.text_faint),
        };
        div()
            .id(self.id)
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(size::HIT_MIN)
            .rounded(radius::FULL)
            .track_focus(&focus)
            .cursor_pointer()
            .hover(|style| style.bg(theme.bg_hover))
            .on_mouse_down(MouseButton::Left, |_, window, cx| {
                note_pointer(window, cx);
                window.prevent_default();
            })
            .when_some(self.on_click, |this, handler| {
                this.on_click(move |event, window, cx| handler(event, window, cx))
            })
            .tooltip(Tooltip::builder(self.label.clone(), None))
            // Inside its own edge: picking one moves nothing.
            .when(self.selected, |this| {
                this.border(size::RING).border_color(theme.text)
            })
            .child(chip)
            .when(ring, |this| {
                this.child(focus_ring(radius::FULL, cx)).child(
                    // The hover tooltip never shows for keyboard users: show the name below.
                    div().absolute().top_full().left_0().child(
                        deferred(
                            anchored().snap_to_window_with_margin(space::S2).child(
                                div().pt(space::S2).child(bubble(&self.label, None, &theme)),
                            ),
                        )
                        .with_priority(1),
                    ),
                )
            })
    }
}
