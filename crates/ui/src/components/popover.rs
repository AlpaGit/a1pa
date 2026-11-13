//! Floating surfaces. They are the only elements with a shadow (AGENTS.md §4).

use gpui::{
    AnyElement, App, Corner, InteractiveElement, IntoElement, ParentElement, Pixels, RenderOnce,
    Styled, Window, anchored, deferred, div, prelude::FluentBuilder,
};

use crate::theme::{ActiveTheme, radius, space};

/// A raised surface for menus and pickers. It blocks the pointer from reaching what lies under
/// it. Position it with [`floating`].
#[derive(IntoElement, Default)]
pub struct Popover {
    children: Vec<AnyElement>,
    width: Option<Pixels>,
    max_height: Option<Pixels>,
}

impl Popover {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn width(mut self, width: Pixels) -> Self {
        self.width = Some(width);
        self
    }

    /// At most this tall: a child that may shrink (`min_h_0`) gives up the room, the others
    /// keep theirs.
    pub fn max_height(mut self, height: Pixels) -> Self {
        self.max_height = Some(height);
        self
    }
}

impl ParentElement for Popover {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl RenderOnce for Popover {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme();
        div()
            .flex()
            .flex_col()
            .p(space::S1)
            .rounded(radius::MD)
            .bg(theme.bg_raised)
            .shadow(theme.floating_shadow())
            .text_color(theme.text)
            .font_family(theme.font_ui.clone())
            .occlude()
            .when_some(self.width, |this, width| this.w(width))
            .when_some(self.max_height, |this, height| this.max_h(height))
            .children(self.children)
    }
}

/// Paints `child` above everything else, its top-left corner where it is laid out, nudged to
/// stay inside the window. Place it in an `absolute()` wrapper next to its trigger, for example
/// `div().absolute().top_full().child(floating(menu))` to open below.
pub fn floating(child: impl IntoElement) -> impl IntoElement {
    floating_from(Corner::TopLeft, child)
}

/// Like [`floating`], but its top-right corner where it is laid out: for a trigger at the end of
/// a line, `div().absolute().top_full().right_0().child(floating_end(menu))` opens below it,
/// toward the line's start.
pub fn floating_end(child: impl IntoElement) -> impl IntoElement {
    floating_from(Corner::TopRight, child)
}

/// Like [`floating`], but grows upward from where it is laid out: for a trigger at the bottom of
/// the window, `div().absolute().top_0().child(floating_above(menu))` opens above it.
pub fn floating_above(child: impl IntoElement) -> impl IntoElement {
    floating_from(Corner::BottomLeft, child)
}

/// Like [`floating_above`], but its bottom-right corner where it is laid out: for a trigger at the
/// end of a line, `div().absolute().top_0().right_0().child(floating_above_end(menu))` opens
/// above it, toward the line's start.
pub fn floating_above_end(child: impl IntoElement) -> impl IntoElement {
    floating_from(Corner::BottomRight, child)
}

fn floating_from(corner: Corner, child: impl IntoElement) -> impl IntoElement {
    deferred(
        anchored()
            .anchor(corner)
            .snap_to_window_with_margin(space::S2)
            .child(child),
    )
    .with_priority(1)
}
