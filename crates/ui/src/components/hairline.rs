//! A hairline that fades out at both ends: the signature's stroke along a surface's edge
//! (AGENTS.md §4). Two halves, each a gradient from nothing to the color and back, so the line
//! has no ends to catch the eye.

use gpui::{
    Animation, AnimationExt, AnyElement, Div, ElementId, Hsla, IntoElement, ParentElement, Pixels,
    Styled, div, linear_color_stop, linear_gradient,
};

use crate::theme::{Theme, motion, size};

/// A horizontal hairline of `color`, full at its middle, gone at its ends. It fills its
/// parent's width; the caller places it.
pub fn fading_hairline(color: Hsla) -> Div {
    let clear = Hsla { a: 0., ..color };
    // 90 degrees: from left to right.
    let half = |from: Hsla, to: Hsla| {
        div().flex_1().h_full().bg(linear_gradient(
            90.,
            linear_color_stop(from, 0.),
            linear_color_stop(to, 1.),
        ))
    };
    div()
        .h(size::HAIRLINE)
        .flex()
        .child(half(clear, color))
        .child(half(color, clear))
}

/// The signature's stroke along the top edge of a surface whose parent is `relative()`, kept
/// clear of its rounded corners (`corner`), fading in as it appears. None when there is no
/// signature: the surface keeps its neutral look.
pub fn signature_edge(
    id: impl Into<ElementId>,
    corner: Pixels,
    theme: &Theme,
) -> Option<AnyElement> {
    if theme.signature.is_transparent() {
        return None;
    }
    let line = div()
        .absolute()
        .top_0()
        .left(corner)
        .right(corner)
        .child(fading_hairline(theme.signature));
    Some(match theme.reduce_motion {
        true => line.into_any_element(),
        false => line
            .with_animation(
                id,
                Animation::new(motion::BASE).with_easing(motion::ease_out),
                |line, t| line.opacity(t),
            )
            .into_any_element(),
    })
}
