//! Over the composer, while the copy the conversation works in holds its setup for the user's
//! word (a pull request from a fork, whose code is a stranger's, `alpaa_engine::copies`): the
//! sentence that says so, and "Prepare", which runs it. Nothing otherwise.

use alpaa_engine::copies::said;
use alpaa_ui::{
    ActiveTheme, Button, ButtonVariant, Icon, IconName, IconSize, OneLine, StyledExt, TextSize,
    size, space,
};
use gpui::{AnyElement, Context, IntoElement, ParentElement, Styled, div};

use super::Composer;

impl Composer {
    pub(super) fn render_held_copy(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.editing.is_some() || !self.model.read(cx).copy_held(self.draft_of.as_deref()) {
            return None;
        }
        // Copied: two colors, read while the line is built.
        let (muted, text) = (cx.theme().text_muted, cx.theme().text);
        let line = div()
            .w_full()
            .max_w(size::READING_WIDTH)
            .flex()
            .items_center()
            .gap(space::S3)
            .min_h(size::ROW)
            // On the plan's line edge.
            .px(space::S4)
            .child(
                Icon::new(IconName::GitBranch)
                    .size(IconSize::Sm)
                    .color(muted),
            )
            .child(
                // Flex: a line in a block is laid out at no width (`OneLine`).
                div()
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .text_scale(TextSize::Sm)
                    .text_color(text)
                    .child(OneLine::new(said::held())),
            )
            .child(
                // A plain action: the composer's own button stays the one main action.
                Button::new("copy-prepare", said::prepare())
                    .small()
                    .variant(ButtonVariant::Secondary)
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.act(cx, |m, cx| m.prepare_copy(cx));
                        this.focus(window, cx);
                    })),
            );
        Some(line.into_any_element())
    }
}
