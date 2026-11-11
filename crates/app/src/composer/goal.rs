//! The conversation's goal above the field (`alpaa_engine::goal`): one line while it has one, its
//! state and the one action that state calls for. A click opens it in place: the whole
//! objective, who set it, the reviewer's last word and next step, the user's limit, Edit and
//! Clear (with Undo). Every gesture says the same as `/goal …` would in the field. The line is a
//! stop of Tab: Enter or Space opens it, Escape closes it (AGENTS.md §3.8).

use alpaa_engine::goal::said::{self, Action, Shown};
use alpaa_engine::goal::{Goal, Limit};
use alpaa_ui::{
    ActiveTheme, Button, ButtonVariant, Icon, IconName, IconSize, OneLine, StyledExt, TextSize,
    radius, size, space,
};
use gpui::{
    AnyElement, Context, InteractiveElement, IntoElement, ParentElement,
    StatefulInteractiveElement, Styled, Window, div, prelude::FluentBuilder,
};

use super::Composer;

impl Composer {
    /// The goal of the conversation this composer writes to, if it has one.
    fn goal_here(&self, cx: &Context<Self>) -> Option<(String, Goal, Shown)> {
        let id = self.draft_of.as_deref()?;
        let model = self.model.read(cx);
        // Cloned: the line outlives the model's borrow (the objective, a few hundred bytes).
        let goal = model.meta(id)?.goal.clone()?;
        let turn = model.thread_of(Some(id)).and_then(|t| t.turn.as_ref());
        let asking = model.current.as_deref() == Some(id) && model.asking();
        let shown = said::shown(&goal, turn, asking);
        // Owned: the id leaves the model's borrow with the goal.
        Some((id.to_string(), goal, shown))
    }

    /// `/goal <words>` for this composer's conversation.
    pub(super) fn goal_words(&mut self, words: &str, cx: &mut Context<Self>) {
        let Some(id) = self.draft_of.clone() else {
            return;
        };
        // Allocated: the words travel to the model's command.
        let words = words.to_string();
        self.model
            .update(cx, |m, cx| m.goal_command(&id, words, cx));
    }

    /// `/goal <words>` typed in the field: the panel, the objective back in the field, or the
    /// engine's command.
    pub fn slash_goal(&mut self, words: &str, window: &mut Window, cx: &mut Context<Self>) {
        match alpaa_engine::goal::asked(words) {
            alpaa_engine::goal::Asked::Panel => self.open_goal(window, cx),
            alpaa_engine::goal::Asked::Edit => self.edit_goal(window, cx),
            _ => self.goal_words(words, cx),
        }
    }

    /// The goal opened in place; with none, the field offers to set one.
    pub(super) fn open_goal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some((id, _, _)) = self.goal_here(cx) {
            self.goal_open = Some(id);
            cx.notify();
        } else {
            self.type_text("/goal ", window, cx);
        }
    }

    /// The objective back in the field as `/goal …`, to change it.
    pub(super) fn edit_goal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((_, goal, _)) = self.goal_here(cx) else {
            return;
        };
        self.goal_open = None;
        // Allocated: the field's new text.
        self.show(format!("/goal {}", goal.text), cx);
        self.save_draft(cx);
        self.focus(window, cx);
        cx.notify();
    }

    /// The goal's line opened in place, or closed (a click, Enter or Space on it).
    fn toggle_goal(&mut self, cx: &mut Context<Self>) {
        // Open for another conversation (left so), it opens here at once.
        self.goal_open = if self.goal_open.is_some() && self.goal_open == self.draft_of {
            None
        } else {
            // Owned: the open card names its conversation.
            self.draft_of.clone()
        };
        cx.notify();
    }

    pub(super) fn render_goal(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let Some((id, goal, shown)) = self.goal_here(cx) else {
            self.goal_open = None;
            return None;
        };
        // Cloned: the theme's colors, read while the line is built.
        let theme = cx.theme().clone();
        let action = said::action(shown);
        // The interface's clock, for the end of a limit.
        let state = said::line_state(&goal, shown, said::clock);
        // Open for this conversation only: another one shown finds it closed.
        let open = self.goal_open.as_deref() == Some(id.as_str());
        // The ring after the keyboard only, as every stop's.
        let ring = self.goal_focus.is_focused(window) && alpaa_ui::focus_visible(cx);
        let line = div()
            .id("goal-line")
            .relative()
            .track_focus(&self.goal_focus)
            .key_context("GoalLine")
            .on_action(
                cx.listener(|this, _: &crate::actions::ToggleGoal, _, cx| this.toggle_goal(cx)),
            )
            .when(ring, |d| {
                d.child(alpaa_ui::focus::focus_ring(radius::MD, cx))
            })
            .flex()
            .items_center()
            .gap(space::S3)
            .h(size::ROW)
            .px(space::S4)
            .rounded(radius::MD)
            .cursor_pointer()
            .hover(|d| d.bg(theme.bg_hover))
            // A click opens it and leaves the typing where it was: only Tab stops on the line.
            .on_click(cx.listener(|this, _, window, cx| {
                this.toggle_goal(cx);
                this.focus(window, cx);
            }))
            .child(
                Icon::new(IconName::Flag)
                    .size(IconSize::Sm)
                    .color(theme.text_muted),
            )
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .text_scale(TextSize::Sm)
                    .text_color(theme.text)
                    // The objective's first line (the rest opens with a click); open, the card
                    // above shows it whole and the line names it.
                    .child(OneLine::new(if open {
                        said::goal_title().to_string()
                    } else {
                        first_line(&goal.text)
                    })),
            )
            .child(
                div()
                    .flex_none()
                    .text_scale(TextSize::Sm)
                    .text_color(theme.text_faint)
                    .child(said::by(&goal)),
            )
            .when(!state.is_empty(), |d| {
                d.child(
                    div()
                        .flex_none()
                        .max_w(gpui::relative(0.4))
                        .min_w_0()
                        .text_scale(TextSize::Sm)
                        .text_color(theme.text_muted)
                        .child(OneLine::new(state)),
                )
            })
            // One action: open, the card's own.
            .when(action != Action::None && !open, |d| {
                d.child(
                    Button::new("goal-action", said::action_words(action))
                        .small()
                        .variant(ButtonVariant::Ghost)
                        .on_click(cx.listener(move |this, _, window, cx| {
                            cx.stop_propagation();
                            this.goal_act(action, window, cx);
                        })),
                )
            });
        // Open, the card grows upward from the line, which stays where it was beside the field
        // (nothing moves under the pointer), on a surface of its own: it is not the thread's.
        let card = div()
            .w_full()
            .max_w(size::READING_WIDTH)
            .mb(space::S2)
            .flex()
            .flex_col()
            .when(open, |d| {
                d.bg(theme.bg_surface)
                    .rounded(radius::LG)
                    .pt(space::S2)
                    .child(self.goal_card(&id, &goal, action, cx))
            })
            .child(line);
        Some(card.into_any_element())
    }

    /// The line's action.
    fn goal_act(&mut self, action: Action, window: &mut Window, cx: &mut Context<Self>) {
        match said::action_command(action) {
            Some(words) => self.goal_words(words, cx),
            // Blocked: the user's next message resumes it.
            None if action == Action::Reply => self.focus(window, cx),
            None => {}
        }
    }

    /// The goal opened in place.
    fn goal_card(
        &self,
        id: &str,
        goal: &Goal,
        action: Action,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        // Cloned: the theme's colors, read while the card is built.
        let theme = cx.theme().clone();
        let muted = |text: String| {
            div()
                .text_scale(TextSize::Sm)
                .text_color(theme.text_muted)
                .child(text)
        };
        let label = |text: &'static str| {
            div()
                .text_scale(TextSize::Sm)
                .text_color(theme.text_faint)
                .child(text)
        };
        let mut body = div()
            .flex()
            .flex_col()
            .gap(space::S3)
            .px(space::S4)
            .py(space::S3)
            // The whole objective, wrapped.
            .child(
                div()
                    .text_scale(TextSize::Md)
                    .text_color(theme.text)
                    // Cloned: the card's own copy of the objective.
                    .child(goal.text.clone()),
            )
            .child(muted(if goal.round == 1 {
                said::goal_round_so_far().to_string()
            } else {
                said::goal_rounds_so_far().replace("{n}", &goal.round.to_string())
            }));
        if let Some(why) = goal.why.as_deref().filter(|w| !w.trim().is_empty()) {
            body = body.child(
                div()
                    .flex()
                    .flex_col()
                    .gap(space::S1)
                    .child(label(said::goal_last_word()))
                    // Owned: the card's copy of the reviewer's words.
                    .child(muted(alpaa_engine::words::plain(why))),
            );
        }
        if let Some(next) = goal.next.as_deref().filter(|w| !w.trim().is_empty()) {
            body = body.child(
                div()
                    .flex()
                    .flex_col()
                    .gap(space::S1)
                    .child(label(said::goal_next_step()))
                    // Owned: as above.
                    .child(muted(alpaa_engine::words::plain(next))),
            );
        }
        // The user's limit: none, or one of a few, chosen in one click.
        let chosen = goal.limit;
        let limit_chip = |key: &'static str, words: String, limit: Option<Limit>| {
            let on = chosen == limit;
            // Copied: each chip's handler owns the conversation's id.
            let id = id.to_string();
            Button::new(key, words)
                .small()
                .variant(if on {
                    ButtonVariant::Secondary
                } else {
                    ButtonVariant::Ghost
                })
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.model.read(cx).engine.goal_limit(&id, limit);
                }))
        };
        let mut limits = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(space::S1)
            .child(label(said::goal_limit_title()));
        for (key, l) in LIMIT_KEYS.into_iter().zip(said::LIMITS) {
            limits = limits.child(limit_chip(key, said::limit_words(l), l));
        }
        let mut actions = div().flex().items_center().gap(space::S2);
        if action == Action::Pause || action == Action::Resume {
            actions = actions.child(
                Button::new("goal-main", said::action_words(action))
                    .small()
                    .primary()
                    .on_click(
                        cx.listener(move |this, _, window, cx| this.goal_act(action, window, cx)),
                    ),
            );
        }
        actions = actions
            .child(
                Button::new("goal-edit", said::goal_edit())
                    .small()
                    .ghost()
                    .on_click(cx.listener(|this, _, window, cx| this.edit_goal(window, cx))),
            )
            .child(
                Button::new("goal-clear", said::goal_clear())
                    .small()
                    .ghost()
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.goal_open = None;
                        this.goal_words("clear", cx);
                    })),
            );
        body.child(limits).child(actions)
    }
}

/// The ids of the limit chips, one each (`said::LIMITS`).
const LIMIT_KEYS: [&str; 5] = [
    "goal-limit-none",
    "goal-limit-rounds-10",
    "goal-limit-rounds-25",
    "goal-limit-hours-1",
    "goal-limit-hours-4",
];

/// The objective's first line, as the line shows it. Allocated: the line's own words, a few
/// hundred bytes at most.
fn first_line(text: &str) -> String {
    let line = text.lines().find(|l| !l.trim().is_empty()).unwrap_or("");
    let end = line
        .char_indices()
        .nth(400)
        .map_or(line.len(), |(ix, _)| ix);
    line[..end].trim().to_string()
}
