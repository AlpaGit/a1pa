//! Smart-Compact, the setting (docs/MEMORY.md §9 bis): on unless the user turns it off, for the
//! conversations that follow the settings (a conversation's own choice, in the composer's menu
//! or the palette, wins). One toggle beside the sentence that says what it does, as the
//! automatic switch's.

use alpaa_ui::{ActiveTheme, Button, ButtonVariant, StyledExt, TextSize, space};
use gpui::{Context, Div, ParentElement, Styled, div};

use super::Settings;
use crate::strings as s;

impl Settings {
    pub(super) fn render_smart(&self, cx: &mut Context<Self>) -> Div {
        let on = self.model.read(cx).engine.config().smart_compact();
        let muted = cx.theme().text_muted;
        // The texts are static: nothing allocated but the elements of the drawing.
        Self::section(s::smart_compact(), cx).child(
            div()
                .flex()
                .items_center()
                .gap(space::S3)
                .child(
                    // Shrinks and wraps, so the toggle beside it always shows.
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_scale(TextSize::Md)
                        .text_color(muted)
                        .child(s::smart_compact_body()),
                )
                .child(
                    Button::new("smart-compact", s::smart_state(on))
                        .variant(if on {
                            ButtonVariant::Primary
                        } else {
                            ButtonVariant::Secondary
                        })
                        .small()
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.model.read(cx).engine.set_smart_compact(!on);
                            // The composer's menu shows the state of the conversations that
                            // follow the settings: drawn again with the new one.
                            this.model.update(cx, |_, cx| cx.notify());
                            cx.notify();
                        })),
                ),
        )
    }
}
