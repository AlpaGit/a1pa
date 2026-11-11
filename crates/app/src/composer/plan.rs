//! Over the composer, once a turn in Plan mode has answered: "The plan is ready" and the one
//! action that carries it out, in the mode the conversation had before Plan
//! (`alpaa_engine::plus::plan`). Nothing otherwise: any message sent, or another mode, takes it
//! away.

use alpaa_engine::plus::{plan_ready, plan_run};
use alpaa_ui::{
    ActiveTheme, Button, ButtonVariant, Icon, IconName, IconSize, OneLine, StyledExt, TextSize,
    size, space,
};
use gpui::{AnyElement, Context, IntoElement, ParentElement, Styled, div};

use super::Composer;

impl Composer {
    pub(super) fn render_plan(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let model = self.model.read(cx);
        let id = self.draft_of.as_deref()?;
        // Not while a message is edited: the field is that edit's.
        if self.editing.is_some() || !model.plan_offered(id) {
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
            // On the goal's line edge.
            .px(space::S4)
            .child(Icon::new(IconName::Eye).size(IconSize::Sm).color(muted))
            .child(
                // Flex: a line in a block is laid out at no width (`OneLine`).
                div()
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .text_scale(TextSize::Sm)
                    .text_color(text)
                    .child(OneLine::new(plan_ready())),
            )
            .child(
                // A plain action: the composer's own button stays the one main action.
                Button::new("plan-run", plan_run())
                    .small()
                    .variant(ButtonVariant::Secondary)
                    .icon(IconName::Play)
                    .on_click(cx.listener(|this, _, window, cx| {
                        // The pane made the active one first: its conversation is the one shown.
                        this.act(cx, |m, cx| m.run_plan(cx));
                        // The line goes: the focus goes back to the field.
                        this.focus(window, cx);
                    })),
            );
        Some(line.into_any_element())
    }
}
