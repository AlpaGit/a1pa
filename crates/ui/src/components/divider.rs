//! A hairline. Rarely the right tool: space and typography separate first (AGENTS.md §3).

use gpui::{App, IntoElement, RenderOnce, Styled, Window, div};

use crate::theme::{ActiveTheme, size};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Axis {
    Horizontal,
    Vertical,
}

#[derive(IntoElement)]
pub struct Divider {
    axis: Axis,
}

impl Divider {
    /// A full-width horizontal line.
    pub fn horizontal() -> Self {
        Self {
            axis: Axis::Horizontal,
        }
    }

    /// A full-height vertical line.
    pub fn vertical() -> Self {
        Self {
            axis: Axis::Vertical,
        }
    }
}

impl RenderOnce for Divider {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let line = div().flex_none().bg(cx.theme().border);
        match self.axis {
            Axis::Horizontal => line.w_full().h(size::HAIRLINE),
            Axis::Vertical => line.h_full().w(size::HAIRLINE),
        }
    }
}
