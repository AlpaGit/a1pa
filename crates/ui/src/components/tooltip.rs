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

/// The most characters an address shows in its tooltip: past it, its middle goes ("…"), its
/// start (the site) and its end (the page) stay.
const ADDRESS_CHARS: usize = 64;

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

    /// A link's address under the pointer, its middle cut with "…" when it is long.
    pub fn address(url: SharedString, cx: &mut App) -> AnyView {
        // Allocated: the cut address, once when the tooltip shows (a short one is shared as is).
        let label = cut_middle(&url, ADDRESS_CHARS).map_or(url, SharedString::from);
        cx.new(|_| Tooltip {
            label,
            shortcut: None,
        })
        .into()
    }
}

/// `text` with its middle replaced by "…" when it has more than `most` characters: two thirds
/// of them from its start, the rest from its end. None when it fits.
fn cut_middle(text: &str, most: usize) -> Option<String> {
    let count = text.chars().count();
    if count <= most || most < 3 {
        return None;
    }
    let head = most * 2 / 3;
    let tail = most - head - 1;
    let head_end = text.char_indices().nth(head)?.0;
    let tail_start = text.char_indices().nth(count - tail)?.0;
    Some(format!(
        "{}\u{2026}{}",
        &text[..head_end],
        &text[tail_start..]
    ))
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

#[cfg(test)]
mod tests {
    use super::{ADDRESS_CHARS, cut_middle};

    #[test]
    fn a_long_address_keeps_its_site_and_its_page() {
        assert_eq!(cut_middle("https://example.com/a", ADDRESS_CHARS), None);
        let long = "https://www.postgresql.org/docs/current/some/very/deep/path/to/the/migration-guide.html";
        // At the tooltip's limit: two thirds from its start (the site whole), the rest from its
        // end (the page whole), around the ellipsis.
        assert_eq!(
            cut_middle(long, ADDRESS_CHARS).as_deref(),
            Some("https://www.postgresql.org/docs/current/so\u{2026}/migration-guide.html")
        );
        // Characters of several bytes are never split.
        let accents = "é".repeat(40);
        assert_eq!(cut_middle(&accents, 10).unwrap().chars().count(), 10);
    }
}
