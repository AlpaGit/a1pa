//! The project servers found (`alpaa_engine::browser::previews`), offered at the top of the
//! open panel.

use super::BrowserPanel;
use crate::strings as s;
use alpaa_engine::browser::interface::Command;
use alpaa_ui::{Button, ButtonVariant, space};
use gpui::{Context, ParentElement, Styled, div};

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
                    // Allocated: the button owns its label; the project's word and the address
                    // make one line, one per proposal shown, so no slice of either fits.
                    format!("{}: {}", s::browser_preview_project(), p.url),
                )
                .variant(ButtonVariant::Ghost)
                .on_click(cx.listener(move |p, _, _, cx| {
                    // The command owns the address on the engine's runtime.
                    p.send(Command::Open { url: url.clone() }, cx);
                }))
            }))
    }
}
