//! A quiet preview of a newly opened page or a detected project server.

use super::{BrowserEvent, BrowserPanel};
use crate::strings as s;
use alpaa_engine::browser::interface::Command;
use alpaa_ui::{
    ActiveTheme, Button, ButtonVariant, IconButton, IconName, StyledExt, TextSize, radius, size,
    space,
};
use gpui::{Context, IntoElement, ObjectFit, ParentElement, Styled, StyledImage, div, img};
use std::sync::Arc;

impl BrowserPanel {
    pub(super) fn render_proposals(&self, cx: &mut Context<Self>) -> gpui::Div {
        div()
            .flex()
            .flex_col()
            .px(space::S2)
            .children(self.proposals.iter().enumerate().map(|(i, p)| {
                // The click handler owns the selected address after this snapshot is replaced.
                let url = p.url.clone();
                Button::new(
                    ("browser-proposal", i),
                    format!("{}: {}", s::browser_preview_project(), p.url),
                )
                .variant(ButtonVariant::Ghost)
                .on_click(cx.listener(move |p, _, _, cx| {
                    // The command owns the address on the engine's runtime.
                    p.send(Command::Open { url: url.clone() }, cx);
                    if !p.open {
                        cx.emit(BrowserEvent::Open);
                    }
                }))
            }))
    }
    pub(super) fn render_preview(&self, cx: &mut Context<Self>) -> gpui::AnyElement {
        let theme = cx.theme();
        let mut content = div()
            .w(size::SIDE_PANEL)
            .bg(theme.bg_surface)
            .rounded(radius::MD)
            .overflow_hidden()
            .shadow(theme.floating_shadow())
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(space::S1)
                    .px(space::S2)
                    .py(space::S1)
                    .child(
                        Button::new("browser-preview-open", s::browser_title())
                            .variant(ButtonVariant::Ghost)
                            .on_click(cx.listener(|_, _, _, cx| cx.emit(BrowserEvent::Open))),
                    )
                    .child(div().flex_1())
                    .child(
                        IconButton::new("browser-preview-close", IconName::X, s::close())
                            .on_click(cx.listener(|p, _, _, cx| p.dismiss_preview(cx))),
                    ),
            );
        content = content.child(self.render_proposals(cx));
        if let Some((_, _, image)) = &self.picture {
            // The decoder and this thumbnail share this frame, never a copy of its bytes.
            content = content.child(
                img(Arc::clone(image))
                    .w_full()
                    .h(size::SIDE_PANEL * 0.75)
                    .object_fit(ObjectFit::Contain),
            );
        } else {
            content = content.child(
                div()
                    .h(size::SIDE_PANEL * 0.75)
                    .p(space::S3)
                    .text_scale(TextSize::Sm)
                    .child(s::browser_loading()),
            );
        }
        content.into_any_element()
    }
}
