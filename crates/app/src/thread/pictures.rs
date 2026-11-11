//! The images of a sent message, above its bubble: a square each, the same size whether its
//! picture is decoded yet or not (nothing moves when it is), opened whole on a click, or with
//! Enter on the thread's cursor (`cursor_confirm`).

use std::sync::Arc;

use alpaa_memory::store::ImageId;
use alpaa_ui::{ActiveTheme, radius, size, space};
use gpui::{
    Context, InteractiveElement, IntoElement, ObjectFit, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, StyledImage, div, img, prelude::FluentBuilder,
};

use super::ThreadView;
use crate::model::Pic;
use crate::strings as s;

impl ThreadView {
    /// The images of message `first`; None when it has none.
    pub(super) fn render_pictures(
        &mut self,
        first: u64,
        images: &Arc<[ImageId]>,
        cx: &mut Context<Self>,
    ) -> Option<gpui::AnyElement> {
        if images.is_empty() {
            return None;
        }
        let theme = cx.theme().clone();
        let previewing = self.model.read(cx).previewing();
        let squares = images.iter().enumerate().map(|(k, id)| {
            // Allocated: the picture cache's key (the file's name in the store).
            let hex = alpaa_engine::files::hex(id);
            let pic = self.model.update(cx, |m, cx| m.pic(&hex, cx));
            let square = div()
                // Allocated: a stable id, by the message and the image's place in it.
                .id(SharedString::from(format!("picture-{first}-{k}")))
                .size(size::PICTURE)
                .rounded(radius::MD)
                .overflow_hidden()
                .bg(theme.bg_surface)
                .cursor_pointer()
                // None while an image is open above (`composer::files`).
                // Nor while a context menu is open: a tooltip would cover it.
                .when(!previewing && !alpaa_ui::context_menu_open(), |d| {
                    d.tooltip(alpaa_ui::Tooltip::text(s::image_open()))
                });
            // Shared: the click's handler reaches the model and the message's images.
            let model = self.model.clone();
            let ids = Arc::clone(images);
            // A right press: the message's menu, opened by its row after, offers this image.
            let square = square.on_mouse_down(
                gpui::MouseButton::Right,
                cx.listener(move |this, event: &gpui::MouseDownEvent, _, _| {
                    this.pointed_image = Some((event.position, k));
                }),
            );
            let square = square.on_click(move |_, _, cx| {
                // Allocated: the preview owns the ids of the message's images it goes through.
                let ids = ids.iter().map(alpaa_engine::files::hex).collect();
                model.update(cx, |m, cx| m.preview_among(ids, k, cx));
            });
            match pic {
                Pic::Ready(pic) => square.child(
                    img(Arc::clone(&pic))
                        .size(size::PICTURE)
                        .rounded(radius::MD)
                        .object_fit(ObjectFit::Cover),
                ),
                Pic::Loading | Pic::None | Pic::Text => square,
            }
        });
        Some(
            div()
                .flex()
                .flex_wrap()
                .justify_end()
                .gap(space::S2)
                .children(squares)
                .into_any_element(),
        )
    }
}
