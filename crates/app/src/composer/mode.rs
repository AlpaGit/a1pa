//! The coding agent's mode, picked from the composer (docs/CONNECTORS.md §6.2): a quiet button
//! beside the model's, shown only where the mode has an effect (a conversation in folders, on a
//! coding agent's connector: `Model::modes_apply`), and its menu: the modes the agent works in
//! (Plan, Supervised, Accept edits, Auto, Full access, from the most supervised to the freest),
//! each with a sentence, the one in force checked, then back to the settings' once one was
//! picked. A click opens the menu, never steps to the next mode. The menu takes the focus while
//! it is open (arrows, Enter, Escape; `MODE_KEYS` opens it) and gives it back. The same menu,
//! opened from the plan's line (`plan`), lists the other modes the plan may run in: a row runs
//! it there.

use std::time::{Duration, Instant};

use alpaa_core::Mode;
use alpaa_ui::components::menu::{
    Cancel, Confirm, SelectFirst, SelectLast, SelectNext, SelectPrevious,
};
use alpaa_ui::{
    ActiveTheme, Button, Icon, IconName, IconSize, Popover, StyledExt, TextSize, radius, size,
    space,
};
use gpui::{
    AnyElement, App, Context, FocusHandle, InteractiveElement, IntoElement, ParentElement,
    ScrollHandle, StatefulInteractiveElement, Styled, Window, div, prelude::FluentBuilder,
};

use super::Composer;
use crate::strings as s;

/// The keys that open the mode's menu ("O" for the options of the agent's freedom), as the
/// keymap binds them.
pub const MODE_KEYS: &str = "secondary-shift-o";

/// A click on the button right after a click outside closed the menu does not open it again.
const REOPEN_AFTER: Duration = Duration::from_millis(300);

/// How much faster the mode's button shrinks than the model's in a tight composer: the model's
/// name is cut last.
const MODE_SHRINK: f32 = 20.;

/// The mode menu's state.
#[derive(Default)]
pub(super) struct ModeMenu {
    open: Option<Open>,
    closed_at: Option<Instant>,
}

struct Open {
    focus: FocusHandle,
    /// The row highlighted.
    sel: usize,
    /// Where the focus goes back.
    restore: Option<FocusHandle>,
    /// The rows' scroll, when the window is too low for them all: the highlighted row shows.
    scroll: ScrollHandle,
    /// Whether the scroll has reached the mode in force since the menu opened.
    revealed: bool,
    /// Opened from the plan's line: its rows run the plan in their mode.
    run: bool,
}

/// A row of the menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Choice {
    Mode(Mode),
    /// Back to what the settings say.
    Settings,
    /// The adversarial review flipped for the conversation (`adversarial-review`), where its
    /// agent gets a1pa's skills.
    Review,
}

/// The menu's rows: the modes the agent works in, then back to the settings' when the
/// conversation picked one, then the adversarial review where the agent takes it.
fn choices(modes: &[Mode], picked: bool, review: bool) -> Vec<Choice> {
    // Allocated: seven rows at most, made when the menu opens or steps.
    let mut out: Vec<Choice> = modes.iter().copied().map(Choice::Mode).collect();
    if picked {
        out.push(Choice::Settings);
    }
    if review {
        out.push(Choice::Review);
    }
    out
}

impl Composer {
    /// The shown conversation's mode, when it has an effect: the mode, and whether the
    /// conversation picked it (else the settings').
    fn agent_mode(&self, cx: &App) -> Option<(Mode, bool)> {
        let model = self.model.read(cx);
        let id = self.draft_of.as_deref()?;
        model.modes_apply(id).then(|| model.mode_of(id))
    }

    /// The modes a plan of the conversation shown may run in besides its own, the most
    /// supervised first (never Plan).
    pub(super) fn plan_modes(&self, cx: &App) -> Vec<Mode> {
        let model = self.model.read(cx);
        let Some(id) = self.draft_of.as_deref() else {
            return Vec::new();
        };
        let runs_in = model.plan_runs_in(id);
        let mut modes = model.modes_offered(id);
        modes.retain(|m| *m != Mode::Plan && *m != runs_in);
        modes
    }

    /// Whether the menu is open from the plan's line.
    pub(super) fn plan_menu_open(&self) -> bool {
        self.mode_menu.open.as_ref().is_some_and(|o| o.run)
    }

    /// The plan's other modes: the menu opens, or closes.
    pub fn toggle_plan_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open_mode_menu(true, window, cx);
    }

    /// The menu's rows for the conversation shown.
    fn mode_choices(&self, cx: &App) -> Vec<Choice> {
        if self.plan_menu_open() {
            return self.plan_modes(cx).into_iter().map(Choice::Mode).collect();
        }
        let model = self.model.read(cx);
        let Some(id) = self.draft_of.as_deref() else {
            return Vec::new();
        };
        choices(
            &model.modes_offered(id),
            model.mode_of(id).1,
            model.review_of(id).is_some(),
        )
    }

    /// The mode's button, beside the model's: only where the mode has an effect.
    pub(super) fn render_mode_button(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (mode, _) = self.agent_mode(cx)?;
        // Open from the plan's line, it is not this button's.
        let open = self.mode_menu.open.as_ref().is_some_and(|o| !o.run);
        let button = Button::new("mode-picker", s::mode_label(mode))
            .ghost()
            .small()
            .menu(open)
            .on_click(cx.listener(|this, _, window, cx| this.toggle_mode_menu(window, cx)));
        // Open, the menu says it all: the tooltip would cover it.
        let button = match open {
            true => button,
            false => button.tooltip(s::agent_mode()).shortcut(MODE_KEYS),
        };
        // In a tight composer, it gives way before the model's button, whose name says more.
        let gives_way = div()
            .flex()
            .min_w_0()
            .map(|mut d| {
                d.style().flex_shrink = Some(MODE_SHRINK);
                d
            })
            .child(button);
        Some(gives_way.into_any_element())
    }

    /// The button and its keys: the menu opens, or closes.
    pub fn toggle_mode_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open_mode_menu(false, window, cx);
    }

    /// The menu opens (`run`: from the plan's line), or closes.
    fn open_mode_menu(&mut self, run: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self
            .mode_menu
            .closed_at
            .take()
            .is_some_and(|t| t.elapsed() < REOPEN_AFTER)
        {
            return;
        }
        // Open from the other button: it closes, and this one opens at once.
        if let Some(same) = self.mode_menu.open.as_ref().map(|o| o.run == run) {
            self.close_mode_menu(window, cx);
            if same {
                return;
            }
            self.mode_menu.closed_at = None;
        }
        let Some((mode, _)) = self.agent_mode(cx) else {
            return;
        };
        // One menu at a time above the field; the field has the keys back first.
        self.close_model_menus(window, cx);
        self.close_stash(cx);
        self.close_adds(window, cx);
        let restore = window.focused(cx);
        let focus = cx.focus_handle();
        window.focus(&focus);
        self.mode_menu.open = Some(Open {
            focus,
            sel: 0,
            restore,
            scroll: ScrollHandle::new(),
            revealed: false,
            run,
        });
        let sel = match run {
            true => 0,
            false => self
                .mode_choices(cx)
                .iter()
                .position(|c| *c == Choice::Mode(mode))
                .unwrap_or(0),
        };
        if let Some(open) = self.mode_menu.open.as_mut() {
            open.sel = sel;
        }
        cx.notify();
    }

    pub(super) fn close_mode_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(open) = self.mode_menu.open.take() else {
            return;
        };
        self.mode_menu.closed_at = Some(Instant::now());
        match open.restore {
            Some(f) => window.focus(&f),
            None => self.focus(window, cx),
        }
        cx.notify();
    }

    fn choose_mode(&mut self, choice: Choice, window: &mut Window, cx: &mut Context<Self>) {
        if self.plan_menu_open() {
            self.close_mode_menu(window, cx);
            if let Choice::Mode(mode) = choice {
                self.act(cx, |m, cx| m.run_plan(Some(mode), cx));
                // The line goes, its chevron with it: the focus goes back to the field.
                self.focus(window, cx);
            }
            return;
        }
        let mode = match choice {
            Choice::Mode(m) => Some(m),
            Choice::Settings => None,
            Choice::Review => {
                self.close_mode_menu(window, cx);
                self.act(cx, |m, cx| m.flip_review(cx));
                return;
            }
        };
        self.close_mode_menu(window, cx);
        self.act(cx, |m, cx| m.set_mode(mode, cx));
    }

    fn step_mode(&mut self, to: impl Fn(usize, usize) -> usize, cx: &mut Context<Self>) {
        let n = self.mode_choices(cx).len();
        if let Some(open) = self.mode_menu.open.as_mut()
            && n > 0
        {
            open.sel = to(open.sel, n).min(n - 1);
            open.scroll.scroll_to_item(open.sel);
            cx.notify();
        }
    }

    /// The menu, while it is open; it closes on its own once the mode no longer has an effect
    /// (another conversation shown, its folders gone).
    pub(super) fn render_mode_menu(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let sel = self.mode_menu.open.as_ref()?.sel;
        // The mode in force shows, even at the window's smallest: the scroll reaches it once the
        // rows have been laid out (it measures them against the list's own bounds, known only
        // after a frame), so one frame more is asked for.
        if let Some(open) = self.mode_menu.open.as_mut()
            && !open.revealed
        {
            if open.scroll.bounds().size.height > gpui::px(0.) {
                open.scroll.scroll_to_item(open.sel);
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
        let Some((mode, _)) = self.agent_mode(cx).filter(|_| !plan_gone) else {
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
        let mut pop = Popover::new().width(size::PICKER_WIDTH).child(
            div()
                .px(space::S3)
                .pt(space::S2)
                .pb(space::S1)
                .text_scale(TextSize::Xs)
                .text_color(theme.text_faint)
                .child(match run {
                    true => alpaa_engine::plus::plan_run_other(),
                    false => s::agent_mode(),
                }),
        );
        // The rows scroll when the window is too low for them all (never over the title bar).
        let mut rows = div()
            .id("mode-rows")
            .flex()
            .flex_col()
            .flex_shrink()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&scroll);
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
            };
            if matches!(choice, Choice::Settings | Choice::Review) {
                rows = rows.child(
                    div()
                        .my(space::S1)
                        .mx(space::S2)
                        .h(size::HAIRLINE)
                        .bg(theme.border),
                );
            }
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
                .on_mouse_down_out(
                    cx.listener(|this, _, window, cx| this.close_mode_menu(window, cx)),
                )
                .child(pop)
                .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Only the modes the agent works in, in their order; back to the settings' only once the
    /// conversation picked one.
    #[test]
    fn the_menu_offers_the_agents_modes_and_the_settings_back_once_picked() {
        let modes = |offered: &[Mode], picked| {
            choices(offered, picked, false)
                .into_iter()
                .filter_map(|c| match c {
                    Choice::Mode(m) => Some(m),
                    Choice::Settings | Choice::Review => None,
                })
                .collect::<Vec<_>>()
        };
        assert_eq!(modes(&Mode::ALL, false), Mode::ALL);
        assert_eq!(choices(&Mode::ALL, false, false).len(), 5);
        assert_eq!(
            choices(&Mode::ALL, true, false).last(),
            Some(&Choice::Settings)
        );
        // The adversarial review last, where the agent takes a1pa's skills.
        assert_eq!(
            choices(&Mode::ALL, true, true).last(),
            Some(&Choice::Review)
        );
        // An agent without Auto (an ACP agent): Auto is not offered.
        let acp = [Mode::Plan, Mode::Supervised, Mode::Edits, Mode::Full];
        assert_eq!(modes(&acp, true), acp);
    }
}
