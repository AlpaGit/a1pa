//! The coding agents' adversarial review (the built-in skill `adversarial-review`): on unless the
//! user turns it off, for the conversations that follow the settings; each conversation can
//! decide otherwise (its agent's mode menu, the palette).

use alpaa_engine::setting_list::Change;
use alpaa_engine::skills::said;
use alpaa_ui::{ActiveTheme, Button, ButtonVariant, StyledExt, TextSize, space};
use gpui::{Context, Div, ParentElement, Styled, div};

use super::Settings;

impl Settings {
    pub(super) fn render_review(&self, cx: &mut Context<Self>) -> Div {
        let on = self.model.read(cx).engine.config().review();
        let muted = cx.theme().text_muted;
        // The texts are static: nothing allocated but the elements of the drawing.
        Self::section(said::review_title(), cx).child(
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
                        .child(said::review_body()),
                )
                .child(
                    Button::new(
                        "review",
                        match on {
                            true => said::review_on(),
                            false => said::review_off(),
                        },
                    )
                    .variant(if on {
                        ButtonVariant::Primary
                    } else {
                        ButtonVariant::Secondary
                    })
                    .small()
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.model
                            .read(cx)
                            .engine
                            .apply_setting(Change::Review(!on));
                        // The mode menu shows the state of the conversations that follow the
                        // settings: drawn again with the new one.
                        this.model.update(cx, |_, cx| cx.notify());
                        cx.notify();
                    })),
                ),
        )
    }
}
