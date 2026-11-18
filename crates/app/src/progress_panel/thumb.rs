//! Only bounded previews cross to the UI; dropping a thumbnail releases its GPU image too.

use crate::strings as s;
use alpaa_ui::{ActiveTheme, StyledExt, TextSize};
use gpui::{
    AppContext, Context, IntoElement, ObjectFit, ParentElement, Render, RenderImage, Styled,
    StyledImage, Window, div, img,
};
use std::{path::PathBuf, sync::Arc};

pub(super) struct Thumb {
    picture: Option<Arc<RenderImage>>,
    loading: bool,
    _task: gpui::Task<()>,
}

impl Thumb {
    pub fn new(path: PathBuf, side: u32, cx: &mut Context<Self>) -> Self {
        cx.on_release(|this: &mut Self, cx| {
            if let Some(image) = this.picture.take() {
                cx.defer(move |cx| cx.drop_image(image, None));
            }
        })
        .detach();
        let task = cx.spawn(async move |this, cx| {
            let image = cx
                .background_spawn(async move {
                    let picture = image::open(path).ok()?;
                    let mut rgba = picture.thumbnail(side, side).into_rgba8();
                    for pixel in rgba.chunks_exact_mut(4) {
                        pixel.swap(0, 2);
                    }
                    // One downscaled image is shared with GPUI for painting; no full-size cache.
                    Some(Arc::new(RenderImage::new(vec![image::Frame::new(rgba)])))
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.picture = image;
                this.loading = false;
                cx.notify();
            });
        });
        Self {
            picture: None,
            loading: true,
            _task: task,
        }
    }
}

impl Render for Thumb {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        match &self.picture {
            // Shared pixels remain valid until GPUI finishes this frame.
            Some(image) => div()
                .relative()
                .size_full()
                .overflow_hidden()
                .child(
                    img(Arc::clone(image))
                        .absolute()
                        .top_0()
                        .left_0()
                        .size_full()
                        .object_fit(ObjectFit::Contain),
                )
                .into_any_element(),
            None => div()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .text_scale(TextSize::Sm)
                .text_color(cx.theme().text_muted)
                .child(if self.loading {
                    s::progress_loading()
                } else {
                    s::progress_unavailable()
                })
                .into_any_element(),
        }
    }
}
