//! The list's one grid: each row has a glyph column (a project's icon, a section's chevron, the
//! chevron of a conversation with children, a shared working copy's branch) and its text right
//! after it. Every conversation keeps its glyph column, empty or not: titles with and without
//! children start at the same place, nothing moves when a first child comes, and a project's
//! conversations start under its name, its icon standing out on their left. A level of the tree
//! (a launched conversation, the conversations of a shared working copy) sets both in by a step.

use alpaa_ui::{size, space};
use gpui::{Div, ParentElement, Pixels, Styled, div};

/// Where the glyph column of level `level` starts, from the row's own edge.
pub(super) fn glyph_at(level: usize) -> Pixels {
    space::S3 + space::S4 * level as f32
}

/// The middle of the glyph column of level `level`: where the tree's lines run.
pub(super) fn axis_at(level: usize) -> Pixels {
    glyph_at(level) + size::ICON_MD / 2.
}

/// Where the text of level `level` starts, from the row's own edge.
pub(super) fn text_at(level: usize) -> Pixels {
    glyph_at(level) + size::ICON_MD + space::S2
}

/// The glyph column itself, holding `glyph` (if any) in its middle. A wider glyph (a 28 px
/// button, so its click target stays whole) spills evenly on both sides: the column, and the
/// text after it, keep their place.
pub(super) fn glyph(glyph: Option<impl gpui::IntoElement>) -> Div {
    div()
        .flex_none()
        .w(size::ICON_MD)
        .flex()
        .items_center()
        .justify_center()
        .children(glyph)
}
