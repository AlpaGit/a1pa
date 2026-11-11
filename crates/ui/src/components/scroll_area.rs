//! A vertical scroll container with a thin overlay scrollbar.
//!
//! GPUI 0.2.2 scrolls `overflow_y_scroll` elements but paints no scrollbar. This one draws a thumb
//! over the content (no layout space taken), visible only while the pointer is over the area.
//! Long lists should use `list` / `uniform_list` instead (AGENTS.md §7).

use gpui::{
    AnyElement, App, ElementId, InteractiveElement, IntoElement, ParentElement, RenderOnce,
    ScrollHandle, SharedString, StatefulInteractiveElement, Styled, Window, div,
    prelude::FluentBuilder, px,
};

use crate::theme::{ActiveTheme, radius, size, space};

/// Smallest thumb, so it stays grabbable by the eye on very long content.
const MIN_THUMB: f32 = 24.;

#[derive(IntoElement)]
pub struct ScrollArea {
    id: ElementId,
    handle: Option<ScrollHandle>,
    children: Vec<AnyElement>,
}

impl ScrollArea {
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            id: id.into(),
            handle: None,
            children: Vec::new(),
        }
    }

    /// Uses the caller's handle, to scroll programmatically. Otherwise one is kept internally.
    pub fn track_scroll(mut self, handle: &ScrollHandle) -> Self {
        self.handle = Some(handle.clone());
        self
    }
}

impl ParentElement for ScrollArea {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

/// The thumb's top offset and height, or `None` when the content fits.
pub(crate) fn thumb_geometry(viewport: f32, max_offset: f32, offset: f32) -> Option<(f32, f32)> {
    if viewport <= 0. || max_offset < 1. {
        return None;
    }
    let content = viewport + max_offset;
    let height = (viewport * viewport / content).max(MIN_THUMB).min(viewport);
    let progress = (offset / max_offset).clamp(0., 1.);
    Some((progress * (viewport - height), height))
}

impl RenderOnce for ScrollArea {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme().clone();
        let handle = match self.handle {
            Some(handle) => handle,
            None => window
                .use_keyed_state(self.id.clone(), cx, |_, _| ScrollHandle::new())
                .read(cx)
                .clone(),
        };
        let group = SharedString::from(format!("scroll-area-{}", self.id));
        let thumb = thumb_geometry(
            f32::from(handle.bounds().size.height),
            f32::from(handle.max_offset().height),
            -f32::from(handle.offset().y),
        );

        div()
            .id(ElementId::NamedChild(
                Box::new(self.id.clone()),
                "frame".into(),
            ))
            .group(group.clone())
            .relative()
            .size_full()
            .min_h_0()
            .child(
                div()
                    .id(self.id)
                    .size_full()
                    .overflow_y_scroll()
                    .track_scroll(&handle)
                    .children(self.children),
            )
            .when_some(thumb, |this, (top, height)| {
                this.child(
                    div()
                        .absolute()
                        .top(px(top))
                        .right(space::S1)
                        .w(size::SCROLLBAR)
                        .h(px(height))
                        .rounded(radius::FULL)
                        .bg(theme.scrollbar_thumb)
                        .opacity(0.)
                        .group_hover(group, |style| style.opacity(1.)),
                )
            })
    }
}

#[cfg(test)]
mod tests {
    use super::{MIN_THUMB, thumb_geometry};

    #[test]
    fn no_thumb_when_content_fits() {
        assert_eq!(thumb_geometry(400., 0., 0.), None);
        assert_eq!(thumb_geometry(0., 100., 0.), None);
    }

    #[test]
    fn thumb_is_proportional_and_tracks_the_offset() {
        let (top, height) = thumb_geometry(400., 400., 0.).unwrap();
        assert_eq!((top, height), (0., 200.));
        let (top, _) = thumb_geometry(400., 400., 400.).unwrap();
        assert_eq!(top, 200.);
        let (top, _) = thumb_geometry(400., 400., 200.).unwrap();
        assert_eq!(top, 100.);
    }

    #[test]
    fn thumb_never_shrinks_below_the_minimum() {
        let (_, height) = thumb_geometry(100., 100_000., 0.).unwrap();
        assert_eq!(height, MIN_THUMB);
    }
}
