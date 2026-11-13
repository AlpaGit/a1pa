//! Over the composer, once a turn in Plan mode has answered: "The plan is ready" and the one
//! action that carries it out, in the mode the conversation had before Plan (supervised when Plan
//! is the settings' mode), and beside it a quiet button that opens the menu of the other modes the
//! agent works in (`alpaa_engine::plus::plan`). Nothing otherwise: any message sent, or another
//! mode, takes it away.

use alpaa_engine::plus::{plan_ready, plan_run, plan_run_in, plan_run_other};
use alpaa_ui::{
    ActiveTheme, Button, ButtonVariant, Icon, IconButton, IconName, IconSize, OneLine, StyledExt,
    TextSize, size, space,
};
use gpui::{
    AnyElement, Context, IntoElement, ParentElement, Styled, Window, div, prelude::FluentBuilder,
};

use super::Composer;

impl Composer {
    pub(super) fn render_plan(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        // The menu of the other modes, open: above its chevron, toward the line's start.
        let menu = match self.plan_menu_open() {
            true => self.render_mode_menu(window, cx),
            false => None,
        };
        let model = self.model.read(cx);
        let id = self.draft_of.as_deref()?;
        // Not while a message is edited: the field is that edit's.
        if self.editing.is_some() || !model.plan_offered(id) {
            return None;
        }
        // Copied: two colors, read while the line is built.
        let (muted, text) = (cx.theme().text_muted, cx.theme().text);
        let runs_in = model.plan_runs_in(id);
        // Allocated: the tooltip's words, once per frame the line shows.
        let tip = plan_run_in().replace("{mode}", crate::strings::mode_label(runs_in));
        // Allocated by the list of modes, a few, once per frame the line shows.
        let others = !self.plan_modes(cx).is_empty();
        let open = self.plan_menu_open();
        let line = div()
            .relative()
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
                    .tooltip(tip)
                    .on_click(cx.listener(|this, _, window, cx| {
                        // The pane made the active one first: its conversation is the one shown.
                        this.act(cx, |m, cx| m.run_plan(None, cx));
                        // The line goes: the focus goes back to the field.
                        this.focus(window, cx);
                    })),
            )
            .when(others, |d| {
                d.child(
                    IconButton::new("plan-run-other", IconName::ChevronDown, plan_run_other())
                        .selected(open)
                        .menu_open(open)
                        .on_click(
                            cx.listener(|this, _, window, cx| this.toggle_plan_menu(window, cx)),
                        ),
                )
            });
        let line = line.when_some(menu, |d, menu| {
            d.child(
                div()
                    .absolute()
                    .top_0()
                    .right(space::S4)
                    .child(alpaa_ui::floating_above_end(menu)),
            )
        });
        Some(line.into_any_element())
    }
}
