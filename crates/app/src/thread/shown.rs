//! The images an agent showed the user (`show_image`), under the turn's steps, folded or not:
//! one alone drawn large, several in a calm row that wraps, each in the place its size (said by
//! the tool's answer) gives it before its picture is decoded, so nothing moves when it is; the
//! line said under them, muted. A click, or Enter on a thumbnail the keyboard reached, opens it
//! whole among the others of its call (`Model::preview_among`); closing gives it the focus back.

use std::sync::Arc;

use alpaa_engine::show_image::Shown;
use alpaa_ui::focus::focus_ring;
use alpaa_ui::{ActiveTheme, StyledExt, TextSize, focus_visible, radius, size, space};
use gpui::{
    AnyElement, App, ClickEvent, Context, ElementId, InteractiveElement, IntoElement, ObjectFit,
    ParentElement, Pixels, RenderImage, RenderOnce, SharedString, StatefulInteractiveElement,
    Styled, StyledImage, WeakEntity, Window, div, img, prelude::FluentBuilder, px,
};

use super::ThreadView;
use crate::actions::ConfirmItem;
use crate::model::{Item, Pic};
use crate::strings as s;

/// The proportions a thumbnail of a row keeps at most and at least (width over height): past
/// them (a panorama, a phone's tall screen), its middle shows.
const ROW_RATIO: (f32, f32) = (0.5, 2.5);

impl ThreadView {
    /// The images the steps starting at `first` showed, call by call; None when they showed
    /// none.
    pub(super) fn render_shown(
        &self,
        first: u64,
        shown: &[Shown],
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if shown.is_empty() {
            return None;
        }
        // Shared (a reference count): the theme's colors outlive the borrows of `cx` below.
        let theme = Arc::clone(cx.theme());
        let tip = !self.model.read(cx).previewing() && !alpaa_ui::context_menu_open();
        let (wide, high, row) = (
            f32::from(size::SHOWN_WIDE),
            f32::from(size::SHOWN_HIGH),
            f32::from(size::SHOWN_ROW),
        );
        // A click finds the call's images through the view: nothing is copied for it each frame.
        let view = cx.entity().downgrade();
        let groups = shown.iter().enumerate().map(|(g, group)| {
            let alone = group.images.len() == 1;
            let thumbs = group.images.iter().enumerate().map(|(k, image)| {
                // An answer that says no size (none read from the image's header): a square.
                let (w, h) = image.size.map_or((1., 1.), |(w, h)| (w as f32, h as f32));
                let ratio = w / h.max(1.);
                let (shape, (bw, bh)) = if alone {
                    // As large as it goes in its box, never past its own pixels.
                    let widest = w.min(wide).min(high * ratio).max(1.).round();
                    (Shape::Alone(px(widest)), (widest, widest / ratio))
                } else {
                    let width = (row * ratio.clamp(ROW_RATIO.0, ROW_RATIO.1)).round();
                    (Shape::Row(px(width), size::SHOWN_ROW), (width, row))
                };
                // Decoded at twice its box, for a sharp screen, and at its box's proportions.
                let bound = ((2. * bw).round() as u32, (2. * bh).round() as u32);
                let pic = match self
                    .model
                    .update(cx, |m, cx| m.pic_filling(&image.id, bound, cx))
                {
                    Pic::Ready(pic) => Some(pic),
                    Pic::Loading | Pic::None | Pic::Text => None,
                };
                Thumb {
                    at: (first, g, k),
                    ratio,
                    shape,
                    pic,
                    tip,
                    // A handle, not a copy: the click reaches the view through it.
                    view: view.clone(),
                }
            });
            let pictures = match alone {
                true => div().w_full().children(thumbs),
                false => div().flex().flex_wrap().gap(space::S2).children(thumbs),
            };
            div()
                // Its steps' first message in the high bits, its call in the low 16: never the id
                // of another call's images, however many a turn shows.
                .id(("shown", (first as usize) << 16 | g))
                .flex()
                .flex_col()
                .gap(space::S2)
                .child(pictures)
                .when(!group.caption.is_empty(), |d| {
                    d.child(
                        div()
                            .w_full()
                            .text_scale(TextSize::Sm)
                            .text_color(theme.text_muted)
                            // Shared, not copied: the line as the activity holds it.
                            .child(SharedString::from(Arc::clone(&group.caption))),
                    )
                })
        });
        Some(
            div()
                .flex()
                .flex_col()
                .gap(space::S3)
                .children(groups)
                .into_any_element(),
        )
    }

    /// Image `k` of call `g` of the steps starting at `first` opened whole, the call's others a
    /// step away; nothing when those steps are no longer there.
    fn open_shown(&mut self, (first, g, k): (u64, usize, usize), cx: &mut Context<Self>) {
        let thread = self.model.read(cx).thread_of(self.id.as_deref());
        let ids = thread.and_then(|t| match t.items.get(t.item_index(first)?)? {
            // Allocated: the preview owns the ids it goes through.
            Item::Steps { activity, .. } => activity
                .shown
                .get(g)
                .map(|group| group.images.iter().map(|i| i.id.clone()).collect()),
            _ => None,
        });
        if let Some(ids) = ids {
            self.model.update(cx, |m, cx| m.preview_among(ids, k, cx));
        }
    }
}

/// The box a thumbnail is drawn in. Copied: a few pixels.
#[derive(Clone, Copy)]
enum Shape {
    /// Alone: the column's width, this wide at most; its height follows its proportions.
    Alone(Pixels),
    /// One of a row: its width and its height.
    Row(Pixels, Pixels),
}

/// One image shown: a stop of the keyboard (its own focus, kept across frames under its id),
/// opened whole by a click or Enter.
#[derive(IntoElement)]
struct Thumb {
    /// Its steps' first message, its call among them and its place among the call's images.
    at: (u64, usize, usize),
    /// Width over height.
    ratio: f32,
    shape: Shape,
    /// Its picture, once decoded: the place is the same before.
    pic: Option<Arc<RenderImage>>,
    /// Its tooltip shows (none over an image opened whole or a context menu).
    tip: bool,
    view: WeakEntity<ThreadView>,
}

impl RenderOnce for Thumb {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let id = ElementId::from(("thumb", self.at.2));
        let focus = window
            .use_keyed_state(id.clone(), cx, |_, cx| cx.focus_handle().tab_stop(true))
            .read(cx)
            .clone();
        let ring = focus_visible(cx) && focus.is_focused(window);
        let theme = cx.theme();
        let at = self.at;
        // A handle for each way it opens, not a copy: the pointer's and the keyboard's.
        let (by_pointer, by_keys) = (self.view.clone(), self.view);
        let mut thumb = div()
            .id(id)
            .relative()
            .rounded(radius::MD)
            .bg(theme.bg_surface)
            .cursor_pointer()
            .track_focus(&focus)
            // Enter, as the keymap says it (the thread's confirm, heard here first).
            .on_action(move |_: &ConfirmItem, _, cx| {
                by_keys.update(cx, |this, cx| this.open_shown(at, cx)).ok();
            })
            .on_click(move |event, _, cx| {
                // The key's own release is no second opening: the action above opened it.
                if matches!(event, ClickEvent::Keyboard(_)) {
                    return;
                }
                by_pointer
                    .update(cx, |this, cx| this.open_shown(at, cx))
                    .ok();
            });
        thumb = match self.shape {
            Shape::Alone(widest) => {
                // Its height from its width: held before its picture comes.
                thumb.style().aspect_ratio = Some(self.ratio);
                thumb.w_full().max_w(widest)
            }
            Shape::Row(width, height) => thumb.flex_none().w(width).max_w_full().h(height),
        };
        thumb
            .when(self.tip, |d| {
                d.tooltip(alpaa_ui::Tooltip::text(s::image_open()))
            })
            .when_some(self.pic, |d, pic| {
                // Placed over the box, never measured: the picture's own pixels size nothing.
                // Its own corners rounded (a box clips its children square); the box clips what
                // a row narrower than the thumbnail would push past it.
                d.child(
                    div()
                        .absolute()
                        .top_0()
                        .left_0()
                        .size_full()
                        .overflow_hidden()
                        .child(
                            img(pic)
                                .size_full()
                                .rounded(radius::MD)
                                .object_fit(ObjectFit::Cover),
                        ),
                )
            })
            .when(ring, |d| d.child(focus_ring(radius::MD, cx)))
    }
}
