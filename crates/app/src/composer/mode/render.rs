//! The mode's and the agent's menu as drawn: its title, the rows that scroll when the window
//! is too low for them all, the one in force checked, and the menu's keys.

use alpaa_ui::Autoscroll;
use alpaa_ui::components::menu::{
    Cancel, Confirm, SelectFirst, SelectLast, SelectNext, SelectPrevious,
};
use alpaa_ui::{
    ActiveTheme, Icon, IconName, IconSize, Popover, StyledExt, TextSize, radius, size, space,
};

use super::*;

impl Composer {
    /// The menu, while it is open; it closes on its own once the mode no longer has an effect
    /// (another conversation shown, its folders gone).
    pub(in crate::composer) fn render_mode_menu(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let sel = self.mode_menu.open.as_ref()?.sel;
        let python = self
            .draft_of
            .as_deref()
            .is_some_and(|id| self.model.read(cx).python_only(id));
        // The mode in force shows, even at the window's smallest: the scroll reaches it once the
        // rows have been laid out (it measures them against the list's own bounds, known only
        // after a frame), so one frame more is asked for.
        if let Some(open) = self.mode_menu.open.as_mut()
            && !open.revealed
        {
            if open.scroll.bounds().size.height > gpui::px(0.) {
                open.scroll.scroll_to_item(open.sel + usize::from(python));
                open.revealed = true;
            }
            window.request_animation_frame();
        }
        // From the plan's line, it goes with the line (the plan run here or elsewhere, a message
        // sent, an edit begun).
        let plan_gone = self.plan_menu_open()
            && (self.editing.is_some()
                || self
                    .draft_of
                    .as_deref()
                    .is_none_or(|id| !self.model.read(cx).plan_offered(id)));
        let same_conversation = self
            .mode_menu
            .open
            .as_ref()
            .is_some_and(|o| self.draft_of.as_deref() == Some(o.id.as_str()));
        let permissions_apply = self.mode_menu.open.as_ref().is_some_and(|o| {
            o.agent
                || o.run
                || self.draft_of.as_deref().is_some_and(|id| {
                    let model = self.model.read(cx);
                    model.modes_apply(id) || model.python_only(id)
                })
        });
        let Some((mode, _)) = self
            .agent_mode(cx)
            .filter(|_| !plan_gone && same_conversation && permissions_apply)
        else {
            cx.defer_in(window, |this, window, cx| this.close_mode_menu(window, cx));
            return None;
        };
        // Shared, not copied: a focus handle the element tracks.
        let focus = self.mode_menu.open.as_ref()?.focus.clone();
        // Shared, not copied: the scroll's handle, which the rows' element tracks.
        let scroll = self.mode_menu.open.as_ref()?.scroll.clone();
        // Copied: the theme's colors, read while `cx` is lent to the rows' listeners.
        let theme = cx.theme().clone();
        let default = self.model.read(cx).engine.config().default_mode;
        let run = self.plan_menu_open();
        let list = self.mode_choices(cx);
        let review = self
            .draft_of
            .as_deref()
            .and_then(|id| self.model.read(cx).review_of(id))
            .is_some_and(|(on, _)| on);
        let auto = self
            .draft_of
            .as_deref()
            .is_some_and(|id| self.model.read(cx).auto_answers(id));
        let mut pop = Popover::new().width(size::PICKER_WIDTH).child(
            div()
                .px(space::S3)
                .pt(space::S2)
                .pb(space::S1)
                .text_scale(TextSize::Xs)
                .text_color(theme.text_faint)
                .child(match run {
                    true => alpaa_engine::plus::plan_run_other(),
                    false if self.mode_menu.open.as_ref().is_some_and(|o| o.agent) => {
                        alpaa_engine::python::said::options()
                    }
                    false => s::agent_mode(),
                }),
        );
        // The rows scroll when the window is too low for them all (never over the title bar).
        let mut rows = div()
            .id("mode-rows")
            .flex()
            .flex_col()
            .gap(space::S1)
            .flex_shrink()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&scroll)
            .autoscroll(&scroll);
        let codex = self
            .draft_of
            .as_deref()
            .is_some_and(|id| self.model.read(cx).python_codex(id));
        if python {
            rows = rows.child(
                div()
                    .px(space::S3)
                    .py(space::S2)
                    .text_scale(TextSize::Sm)
                    .text_color(theme.text_muted)
                    .child(alpaa_engine::python::said::full()),
            );
        }
        for (k, choice) in list.into_iter().enumerate() {
            let (label, body, checked) = match choice {
                // Allocated: each row's words, drawn where they are made (five short lines).
                Choice::Mode(m) => (
                    s::mode_label(m).to_string(),
                    Some(s::mode_body(m)),
                    m == mode && !run,
                ),
                Choice::Settings => (
                    s::mode_as_settings().replace("{mode}", s::mode_label(default)),
                    None,
                    false,
                ),
                Choice::Review => (
                    alpaa_engine::skills::said::review_title().to_string(),
                    Some(match review {
                        true => alpaa_engine::skills::said::review_here_on(),
                        false => alpaa_engine::skills::said::review_here_off(),
                    }),
                    review,
                ),
                Choice::AutoDecisions => (
                    alpaa_engine::questions::said::decisions_auto().to_string(),
                    Some(alpaa_engine::questions::said::decisions_auto_tip()),
                    auto,
                ),
                Choice::Subagents => (
                    alpaa_engine::subchats::limits::said::settings().to_string(),
                    None,
                    false,
                ),
                Choice::Python(on) => (
                    // The row owns its label independently of the static language table.
                    alpaa_engine::python::said::action(on).to_owned(),
                    Some(alpaa_engine::python::said::about(on)),
                    false,
                ),
            };
            rows =
                rows.child(
                    div()
                        .id(("mode", k))
                        // Whole rows: the list scrolls rather than squeezing them.
                        .flex_none()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(space::S2)
                        .min_h(size::CONTROL_MD)
                        .px(space::S3)
                        .py(space::S1)
                        .rounded(radius::SM)
                        .cursor_pointer()
                        .when(k == sel, |d| d.bg(theme.bg_active))
                        .hover(|d| d.bg(theme.bg_hover))
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .flex_1()
                                .min_w_0()
                                .child(
                                    div()
                                        .text_scale(TextSize::Md)
                                        .text_color(theme.text)
                                        .child(label),
                                )
                                .when_some(body, |d, body| {
                                    d.child(
                                        div()
                                            .text_scale(TextSize::Xs)
                                            .text_color(theme.text_faint)
                                            .child(body),
                                    )
                                })
                                .when(codex && matches!(choice, Choice::Python(_)), |d| {
                                    d.child(
                                        div()
                                            .text_scale(TextSize::Xs)
                                            .text_color(theme.text_faint)
                                            .child(alpaa_engine::python::said::codex_transport()),
                                    )
                                }),
                        )
                        .when(checked, |d| {
                            d.child(
                                Icon::new(IconName::Check)
                                    .size(IconSize::Sm)
                                    .color(theme.text_muted),
                            )
                        })
                        .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                            if let Some(open) = this.mode_menu.open.as_mut()
                                && *hovered
                                && open.sel != k
                            {
                                open.sel = k;
                                cx.notify();
                            }
                        }))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.choose_mode(choice, window, cx)
                        })),
                );
        }
        if let Some(room) = self.room_over(window) {
            pop = pop.max_height(room);
        }
        let pop = pop.child(rows);
        Some(
            div()
                .id("mode-menu")
                .key_context("Menu")
                .track_focus(&focus)
                .pb(space::S2)
                .on_action(
                    cx.listener(|this, _: &SelectNext, _, cx| {
                        this.step_mode(|k, n| (k + 1) % n, cx)
                    }),
                )
                .on_action(cx.listener(|this, _: &SelectPrevious, _, cx| {
                    this.step_mode(|k, n| (k + n - 1) % n, cx)
                }))
                .on_action(cx.listener(|this, _: &SelectFirst, _, cx| this.step_mode(|_, _| 0, cx)))
                .on_action(
                    cx.listener(|this, _: &SelectLast, _, cx| this.step_mode(|_, n| n - 1, cx)),
                )
                .on_action(cx.listener(|this, _: &Confirm, window, cx| {
                    let sel = this.mode_menu.open.as_ref().map(|o| o.sel);
                    let choice = sel.and_then(|sel| this.mode_choices(cx).get(sel).copied());
                    if let Some(choice) = choice {
                        this.choose_mode(choice, window, cx);
                    }
                }))
                .on_action(
                    cx.listener(|this, _: &Cancel, window, cx| this.close_mode_menu(window, cx)),
                )
                .on_key_down(cx.listener(|this, ev, _, cx| this.mode_typed(ev, cx)))
                .on_mouse_down_out(
                    cx.listener(|this, _, window, cx| this.close_mode_menu(window, cx)),
                )
                .child(pop)
                .into_any_element(),
        )
    }
}
