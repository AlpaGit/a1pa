//! A segmented control: one choice among two to four short ones, side by side on one surface,
//! the one in force lifted from it (lighter in the dark theme, white in the light one). Each
//! choice is reached with Tab and taken with a click, Enter or Space (as a button is); while one
//! has the focus, the left and right arrows take the choice beside it, the focus with it.

use std::rc::Rc;

use gpui::{
    App, ElementId, FocusHandle, FontWeight, InteractiveElement, IntoElement, KeyBinding,
    MouseButton, ParentElement, RenderOnce, SharedString, StatefulInteractiveElement, Styled,
    Window, actions, div, prelude::FluentBuilder,
};

use crate::components::button::control_focus;
use crate::components::one_line::OneLine;
use crate::focus::{focus_ring, focus_visible, note_pointer};
use crate::theme::{ActiveTheme, Appearance, StyledExt, TextSize, radius, size, space};

actions!(
    segmented,
    [
        /// Takes the choice before the one that has the focus.
        Previous,
        /// Takes the choice after the one that has the focus.
        Next
    ]
);

const KEY_CONTEXT: &str = "Segmented";

pub(crate) fn init(cx: &mut App) {
    let context = Some(KEY_CONTEXT);
    cx.bind_keys([
        KeyBinding::new("left", Previous, context),
        KeyBinding::new("right", Next, context),
    ]);
}

/// What a segmented control calls with the choice taken (from 0).
type OnPick = Rc<dyn Fn(&usize, &mut Window, &mut App)>;

#[derive(IntoElement)]
pub struct Segmented {
    id: ElementId,
    labels: Vec<SharedString>,
    chosen: usize,
    on_pick: Option<OnPick>,
}

impl Segmented {
    pub fn new(id: impl Into<ElementId>, labels: Vec<SharedString>, chosen: usize) -> Self {
        Self {
            id: id.into(),
            labels,
            chosen,
            on_pick: None,
        }
    }

    pub fn on_pick(mut self, handler: impl Fn(&usize, &mut Window, &mut App) + 'static) -> Self {
        self.on_pick = Some(Rc::new(handler));
        self
    }
}

/// Takes choice `to` (when there is one) and gives it the focus.
fn step(
    to: Option<usize>,
    focus: &[FocusHandle],
    pick: &OnPick,
    window: &mut Window,
    cx: &mut App,
) {
    if let Some(to) = to
        && let Some(handle) = focus.get(to)
    {
        pick(&to, window, cx);
        window.focus(handle);
    }
}

impl RenderOnce for Segmented {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        // Read once: a few colors of the theme, copied (`Hsla` is `Copy`).
        let (text, muted, hover, lifted, track) = {
            let t = cx.theme();
            let lifted = match t.appearance {
                Appearance::Dark => t.bg_pressed,
                Appearance::Light => t.bg_raised,
            };
            (t.text, t.text_muted, t.bg_hover, lifted, t.bg_active)
        };
        let n = self.labels.len();
        let chosen = self.chosen;
        let visible = focus_visible(cx);
        // Each choice's focus, kept under this control's id; shared by the arrows of every
        // choice (a handful of handles, each a count, made once per frame).
        // The namespace is the control's id (a count or a small copy).
        let focus: Rc<[FocusHandle]> = window.with_element_namespace(self.id.clone(), |window| {
            (0..n)
                .map(|k| control_focus(&ElementId::Integer(k as u64), window, cx))
                .collect()
        });
        // Allocated: one element per choice (two to four), each drawn once per frame.
        let mut choices = Vec::with_capacity(n);
        for (k, label) in self.labels.into_iter().enumerate() {
            let ring = visible && focus[k].is_focused(window);
            let on = k == chosen;
            choices.push(
                div()
                    .id(ElementId::NamedInteger(
                        SharedString::new_static("segment"),
                        k as u64,
                    ))
                    .key_context(KEY_CONTEXT)
                    .relative()
                    // As wide as its words: a choice is never cut.
                    .flex_none()
                    .h_full()
                    .px(space::S3)
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(radius::SM)
                    .text_scale(TextSize::Sm)
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(if on { text } else { muted })
                    .when(on, |d| d.bg(lifted))
                    .when(!on, |d| d.hover(|s| s.bg(hover).text_color(text)))
                    .track_focus(&focus[k])
                    .cursor_pointer()
                    .on_mouse_down(MouseButton::Left, |_, window, cx| {
                        note_pointer(window, cx);
                        window.prevent_default();
                    })
                    // A share of the handler for each of this choice's listeners (counts).
                    .when_some(self.on_pick.as_ref().map(Rc::clone), |d, pick| {
                        d.on_click(move |_, window, cx| {
                            if k != chosen {
                                pick(&k, window, cx);
                            }
                        })
                    })
                    .when_some(self.on_pick.as_ref().map(Rc::clone), |d, pick| {
                        let handles = Rc::clone(&focus);
                        d.on_action(move |_: &Previous, window, cx| {
                            step(k.checked_sub(1), &handles, &pick, window, cx)
                        })
                    })
                    .when_some(self.on_pick.as_ref().map(Rc::clone), |d, pick| {
                        let handles = Rc::clone(&focus);
                        d.on_action(move |_: &Next, window, cx| {
                            step(
                                Some(k + 1).filter(|next| *next < n),
                                &handles,
                                &pick,
                                window,
                                cx,
                            )
                        })
                    })
                    .child(OneLine::new(label))
                    .when(ring, |d| d.child(focus_ring(radius::SM, cx))),
            );
        }
        // Each choice the full height of the control: a target of 28 px (AGENTS.md §4).
        div()
            .id(self.id)
            .flex_none()
            .h(size::CONTROL_SM)
            .flex()
            .rounded(radius::SM)
            .bg(track)
            .children(choices)
    }
}
