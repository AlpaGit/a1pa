//! Tooltips: a short label, optionally with its shortcut.
//!
//! GPUI shows a tooltip view 500 ms after hover, with its top-left corner one pixel from the
//! pointer. The view pads itself so the bubble clears the cursor instead of hiding under it.

use gpui::{
    Animation, AnimationExt, AnyView, App, AppContext, Context, Div, FontWeight, IntoElement,
    ParentElement, Render, SharedString, Styled, Window, div, prelude::FluentBuilder,
};

use crate::components::kbd::shortcut_text;
use crate::theme::{ActiveTheme, StyledExt, TextSize, Theme, motion, radius, space};

/// A tooltip view. Build it through [`Tooltip::text`] or [`Tooltip::with_shortcut`], which return
/// the builder closure GPUI's `.tooltip(...)` expects.
pub struct Tooltip {
    label: SharedString,
    shortcut: Option<SharedString>,
}

impl Tooltip {
    pub fn text(label: impl Into<SharedString>) -> impl Fn(&mut Window, &mut App) -> AnyView {
        Self::builder(label.into(), None)
    }

    /// `shortcut` uses GPUI keystroke syntax (`secondary-c`), a1pa's keys: the user's show in
    /// their place, none if taken away (`hints::shown`).
    pub fn with_shortcut(
        label: impl Into<SharedString>,
        shortcut: impl Into<SharedString>,
    ) -> impl Fn(&mut Window, &mut App) -> AnyView {
        Self::builder(label.into(), crate::hints::shown(shortcut.into()))
    }

    pub(crate) fn builder(
        label: SharedString,
        shortcut: Option<SharedString>,
    ) -> impl Fn(&mut Window, &mut App) -> AnyView {
        move |_, cx| {
            cx.new(|_| Tooltip {
                label: label.clone(),
                shortcut: shortcut.clone(),
            })
            .into()
        }
    }
}

impl Render for Tooltip {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let bubble = bubble(&self.label, self.shortcut.as_ref(), &theme);
        // Clears a standard 16 to 20 px cursor.
        let content = div().pl(space::S2).pt(space::S6).child(bubble);
        match theme.reduce_motion {
            true => content.into_any_element(),
            false => content
                .with_animation(
                    "tooltip-in",
                    Animation::new(motion::FAST).with_easing(motion::ease_out),
                    |content, t| content.opacity(t),
                )
                .into_any_element(),
        }
    }
}

/// The tooltip surface itself, also used to show the label of a keyboard-focused icon button.
/// The shortcut is quiet text rather than key chips: a tooltip is read in a glance.
pub(crate) fn bubble(label: &SharedString, shortcut: Option<&SharedString>, theme: &Theme) -> Div {
    div()
        .flex()
        .items_center()
        .gap(space::S2)
        .px(space::S2)
        .py(space::S1)
        .rounded(radius::SM)
        .bg(theme.bg_raised)
        .shadow(theme.floating_shadow())
        .text_color(theme.text)
        .text_scale(TextSize::Xs)
        .font_family(theme.font_ui.clone())
        .font_weight(FontWeight::MEDIUM)
        .whitespace_nowrap()
        .child(label.clone())
        .when_some(shortcut, |this, shortcut| {
            this.child(
                div()
                    .text_color(theme.text_muted)
                    .font_weight(FontWeight::NORMAL)
                    .child(shortcut_text(shortcut)),
            )
        })
}
