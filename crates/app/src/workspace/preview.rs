//! An image opened whole (a file of the draft, an image of a sent message, an image an agent
//! made or showed): it covers the window, calm and plain, fades in, takes the focus while it
//! shows (it opens on the user's click), and gives it back where it was (the thumbnail opened).
//! Escape, a click or its button closes it; the arrows and two quiet buttons go through the
//! other images shown with it.

use alpaa_ui::{ActiveTheme, IconButton, IconName, StyledExt, TextSize, motion, space};
use gpui::{
    Animation, AnimationExt, App, Context, Entity, FocusHandle, InteractiveElement, IntoElement,
    ObjectFit, ParentElement, StatefulInteractiveElement, Styled, StyledImage, Window, div, img,
};

use super::Workspace;
use crate::actions::{Dismiss, NextImage, PreviousImage};
use crate::model::Pic;
use crate::strings as s;

pub(super) struct Preview {
    pub(super) focus: FocusHandle,
    /// What the focus was taken for, and where the focus was before.
    shown: Option<(Showing, Option<FocusHandle>)>,
    /// The text file opened whole, rendered once (`preview_text`), by its preview.
    pub(super) text: Option<(u64, Entity<alpaa_ui::Markdown>)>,
    /// The lines of that file left out of what is drawn.
    pub(super) more: Option<usize>,
    /// Where the text file's words are scrolled to (Page Up and Page Down move them).
    pub(super) scroll: gpui::ScrollHandle,
}

/// What a preview shows: an image by its file's id, a text file by its preview's number.
#[derive(PartialEq)]
enum Showing {
    Image(String),
    Text(u64),
}

impl Preview {
    pub(super) fn new(cx: &mut App) -> Preview {
        Preview {
            focus: cx.focus_handle(),
            shown: None,
            text: None,
            more: None,
            scroll: gpui::ScrollHandle::new(),
        }
    }
}

impl Workspace {
    pub(super) fn close_preview(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.model.update(cx, |m, cx| m.preview(None, cx));
        if let Some((_, Some(back))) = self.preview.shown.take() {
            window.focus(&back);
        } else {
            self.composer.read(cx).focus(window, cx);
        }
    }

    pub(super) fn render_preview(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<gpui::AnyElement> {
        let text = self.model.read(cx).previewed_text().cloned();
        if text.is_none() {
            self.preview.text = None;
        }
        let image = self.model.read(cx).previewed().cloned();
        let id = match (&image, &text) {
            // Copied: the image's id, to tell the next image apart.
            (Some((id, _)), _) => Showing::Image(id.clone()),
            (None, Some(t)) => Showing::Text(t.seq),
            (None, None) => {
                self.preview.shown = None;
                return None;
            }
        };
        // Opened just now: it takes the focus, once, and remembers where it was. Gone to another
        // of its images: it keeps where the focus was before it opened (the thumbnail opened),
        // never its own.
        match &mut self.preview.shown {
            Some((shown, _)) if *shown == id => {}
            Some((shown, _)) => {
                *shown = id;
                window.focus(&self.preview.focus);
            }
            None => {
                let before = window.focused(cx);
                self.preview.shown = Some((id, before));
                window.focus(&self.preview.focus);
            }
        }
        let Some((_, pic)) = image else {
            return text.map(|t| self.render_text_preview(t, cx));
        };
        let theme = cx.theme().clone();
        let picture = match pic {
            Pic::Ready(p) => Some(
                div()
                    .relative()
                    .size_full()
                    .overflow_hidden()
                    .child(
                        // Absolute placement keeps native image dimensions out of layout measurement.
                        img(p)
                            .absolute()
                            .top_0()
                            .left_0()
                            .size_full()
                            .object_fit(ObjectFit::Contain),
                    )
                    .into_any_element(),
            ),
            Pic::Loading => None,
            // Said in its place, never a blank window.
            Pic::None | Pic::Text => Some(
                div()
                    .size_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_scale(TextSize::Md)
                    .text_color(theme.text_muted)
                    .child(s::preview_failed())
                    .into_any_element(),
            ),
        };
        // The images shown with it, one before and one after; none past the first or the last.
        let steps = self.model.read(cx).preview_place().map(|(at, count)| {
            let step = |id: &'static str, icon, label, keys: &'static str, by: isize| {
                IconButton::new(id, icon, label)
                    .shortcut(keys)
                    .disabled(at.checked_add_signed(by).is_none_or(|to| to >= count))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        // The overlay's own click would close it.
                        cx.stop_propagation();
                        this.model.update(cx, |m, cx| m.preview_step(by, cx));
                    }))
            };
            let side = |button| {
                div()
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .flex()
                    .items_center()
                    .child(button)
            };
            [
                side(step(
                    "preview-previous",
                    IconName::ChevronLeft,
                    s::preview_previous(),
                    "left",
                    -1,
                ))
                .left(space::S3),
                side(step(
                    "preview-next",
                    IconName::ChevronRight,
                    s::preview_next(),
                    "right",
                    1,
                ))
                .right(space::S3),
            ]
        });
        let still = theme.reduce_motion;
        let overlay = div()
            .id("preview")
            .key_context("Overlay Preview")
            .track_focus(&self.preview.focus)
            .on_action(cx.listener(|this, _: &Dismiss, window, cx| this.close_preview(window, cx)))
            .on_action(cx.listener(|this, _: &PreviousImage, _, cx| {
                this.model.update(cx, |m, cx| m.preview_step(-1, cx))
            }))
            .on_action(cx.listener(|this, _: &NextImage, _, cx| {
                this.model.update(cx, |m, cx| m.preview_step(1, cx))
            }))
            .on_click(cx.listener(|this, _, window, cx| this.close_preview(window, cx)))
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            // Nothing under it takes the pointer (a tooltip, a hover) while it shows.
            .occlude()
            .bg(theme.bg_app)
            .p(space::S12)
            .children(picture)
            .children(steps.into_iter().flatten())
            .child(
                div().absolute().top(space::S3).right(space::S3).child(
                    IconButton::new("preview-close", IconName::X, s::preview_close())
                        .shortcut("escape")
                        .on_click(
                            cx.listener(|this, _, window, cx| this.close_preview(window, cx)),
                        ),
                ),
            );
        // Opening it fades it in; going through its images does not (the same element).
        Some(match still {
            true => overlay.into_any_element(),
            false => overlay
                .with_animation(
                    "preview-in",
                    Animation::new(motion::BASE).with_easing(motion::ease_out),
                    |overlay, t| overlay.opacity(t),
                )
                .into_any_element(),
        })
    }
}
