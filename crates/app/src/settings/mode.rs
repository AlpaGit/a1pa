//! The coding agents' default mode (docs/CONNECTORS.md §6.2): what a conversation linked to a
//! folder lets its agent do until it picks another mode from the composer. Full access unless
//! the user picks another (AGENTS.md §3: the defaults are good).

use alpaa_core::Mode;
use alpaa_ui::{ActiveTheme, Button, ButtonVariant, StyledExt, TextSize, space};
use gpui::{Context, IntoElement, ParentElement, Styled, div};

use super::Settings;
use crate::strings as s;

impl Settings {
    pub(super) fn render_mode(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let current = self.model.read(cx).engine.config().default_mode;
        Self::section(s::coding_agents(), cx)
            .child(
                super::wrapping(s::coding_agents_body())
                    .text_scale(TextSize::Md)
                    .text_color(theme.text_muted),
            )
            // One line: the four fit the narrowest page, and a row that wraps was measured at its
            // narrowest and kept that height, an empty gap under it.
            .child(
                div()
                    .flex()
                    .gap(space::S2)
                    .children(Mode::ALL.into_iter().enumerate().map(|(k, mode)| {
                        Button::new(("default-mode", k), s::mode_label(mode))
                            .variant(if mode == current {
                                ButtonVariant::Secondary
                            } else {
                                ButtonVariant::Ghost
                            })
                            .small()
                            .on_click(cx.listener(move |this, _, _, cx| {
                                let engine = this.model.read(cx).engine.clone();
                                engine.set_config(|c| c.default_mode = mode);
                                // The composer shows the mode of the conversations that follow
                                // the settings: drawn again with the new one.
                                this.model.update(cx, |_, cx| cx.notify());
                                cx.notify();
                            }))
                    })),
            )
            .child(
                super::wrapping(s::mode_body(current))
                    .text_scale(TextSize::Sm)
                    .text_color(theme.text_faint),
            )
    }
}
