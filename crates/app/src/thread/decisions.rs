//! The agent's questions to the user, at the end of the thread (`alpaa_engine::questions`): one
//! block, "Decisions (N)", a card for each question waiting (`card`), a quiet line for each one
//! already answered (taken on its own or chosen, with "Change", and "Always" that writes it as a
//! rule in the folder's instructions), the "Auto decisions" switch, "Accept all", and the chip
//! that has the agent go on with its next step. Nothing here takes the focus by itself; Tab, or
//! the block's keys, reach the cards, and Enter on one takes its recommended choice.

mod card;

use std::collections::HashMap;

use alpaa_engine::questions::{Set, said};
use alpaa_ui::{
    ActiveTheme, Button, ButtonVariant, Icon, IconName, IconSize, OneLine, StyledExt, TextArea,
    TextSize, space,
};
use gpui::{
    AnyElement, Context, Entity, FocusHandle, FontWeight, InteractiveElement, IntoElement,
    ParentElement, SharedString, Styled, Subscription, Window, div, prelude::FluentBuilder,
};

use super::ThreadView;

/// A question by its set and its place there.
type Key = (u32, usize);

/// What the block keeps between frames, for the conversation shown.
#[derive(Default)]
pub(super) struct Cards {
    /// Each card's focus, by its question: Tab reaches it, its keys act on it.
    focus: HashMap<Key, FocusHandle>,
    /// The choices picked on a question that takes several, before they are confirmed.
    picks: HashMap<Key, Vec<usize>>,
    /// The card whose answer is being written in the user's own words, and its field.
    own: Option<(Key, Entity<TextArea>)>,
    _own: Option<Subscription>,
}

impl ThreadView {
    /// The block, for the conversation shown; nothing when it has no questions.
    pub(super) fn render_decisions(
        &mut self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(id) = self.id.clone() else {
            return div().into_any_element();
        };
        let (sets, auto, folders) = {
            let model = self.model.read(cx);
            let Some(m) = model.meta(&id) else {
                return div().into_any_element();
            };
            // Cloned: the block's few questions, read once per frame it is drawn, past the
            // model's borrow (its buttons call back into it).
            let sets = m.questions.clone();
            let auto = m
                .auto_answers
                .unwrap_or_else(|| model.engine.auto_answers_setting());
            (sets, auto, !m.folders.is_empty())
        };
        if sets.is_empty() {
            return div().into_any_element();
        }
        let theme = cx.theme().clone();
        let open = alpaa_engine::questions::open(&sets);
        let recommends = sets
            .iter()
            .flat_map(|s| &s.questions)
            .any(|q| q.answer.is_none() && !q.question.recommended().is_empty());
        // Copied: the chip's words, moved into its click.
        let next = sets.iter().rev().find_map(|s| s.next.clone());
        // Allocated: the title, once per frame the block is drawn.
        let title = match open {
            0 => said::decisions_done().to_string(),
            n => said::decisions_title().replace("{n}", &n.to_string()),
        };
        // The "Auto decisions" switch: the conversation's own choice from now on.
        let switch = Button::new("decisions-auto", said::decisions_auto())
            .variant(ButtonVariant::Ghost)
            .small()
            .icon(if auto {
                IconName::SquareCheck
            } else {
                IconName::Square
            })
            .tooltip(said::decisions_auto_tip())
            .on_click(cx.listener(move |this, _, _, cx| {
                if let Some(id) = this.id.as_deref() {
                    this.model.read(cx).engine.set_auto_answers(id, Some(!auto));
                }
            }));
        // Allocated: one element per question, drawn once per frame.
        let mut rows: Vec<AnyElement> = Vec::new();
        for s in &sets {
            for (k, q) in s.questions.iter().enumerate() {
                let key = (s.n, k);
                // Answered (sent or not yet): its line, and "Change" while it can.
                match &q.answer {
                    Some(_) => rows.push(self.render_taken(s, key, folders, cx)),
                    None => rows.push(self.render_question(s, key, window, cx)),
                }
            }
        }
        div()
            .flex()
            .flex_col()
            .gap(space::S3)
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(space::S3)
                    .child(
                        div()
                            .text_scale(TextSize::Sm)
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(theme.text_muted)
                            .child(title),
                    )
                    .child(switch),
            )
            .children(rows)
            .when(next.is_some() || recommends, |d| {
                d.child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(space::S3)
                        // What the agent does next, a click away; whatever the user writes
                        // takes its place.
                        .child(div().min_w_0().when_some(next, |d, next| {
                            let label = said::decisions_continue().replace("{next}", &next);
                            d.child(
                                Button::new("decisions-continue", label)
                                    .variant(ButtonVariant::Secondary)
                                    .small()
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        if let Some(id) = this.id.as_deref() {
                                            let text =
                                                alpaa_engine::questions::prompt::go_on(&next);
                                            this.model.read(cx).engine.send(id, text);
                                        }
                                    })),
                            )
                        }))
                        // One main action: every recommendation at once.
                        .when(recommends, |d| {
                            d.child(
                                div().flex_none().child(
                                    Button::new("decisions-accept", said::decisions_accept_all())
                                        .primary()
                                        .small()
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.accept_all(cx);
                                        })),
                                ),
                            )
                        }),
                )
            })
            .into_any_element()
    }

    /// A question answered (taken on its own, or by the user; told to the agent, or going once
    /// the turn ends): one quiet line (a secret's answer hidden), "Change", and "Always" in a
    /// conversation tied to a folder.
    fn render_taken(&self, s: &Set, key: Key, folders: bool, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme();
        let q = &s.questions[key.1];
        let line = said::taken_line(q);
        // Allocated: the buttons' ids and their line's group, stable for their question.
        let change = SharedString::from(format!("decision-change-{}-{}", key.0, key.1));
        let group = SharedString::from(format!("decision-taken-{}-{}", key.0, key.1));
        // Quieter than the line: on hover and on the keyboard's focus (no tooltip: the notice
        // that follows the click says where it wrote, without one over it).
        let always = alpaa_engine::questions::always_offered_in(folders, q).then(|| {
            Button::new(
                SharedString::from(format!("decision-always-{}-{}", key.0, key.1)),
                said::decisions_always(),
            )
            .link()
            .small()
            .reveal_on_hover(group.clone())
            .on_click(cx.listener(move |this, _, _, cx| {
                // Copied: the model takes the id past the view's borrow.
                if let Some(id) = this.id.clone() {
                    this.model
                        .update(cx, |m, cx| m.always(&id, key.0, key.1, cx));
                }
            }))
        });
        div()
            .flex()
            .items_center()
            .gap(space::S2)
            .group(group)
            .text_scale(TextSize::Sm)
            .text_color(theme.text_faint)
            .child(
                Icon::new(IconName::Check)
                    .size(IconSize::Sm)
                    .color(theme.text_faint),
            )
            .child(div().min_w_0().child(OneLine::new(line)))
            .child(
                div().flex_none().child(
                    Button::new(change, said::decisions_change())
                        .link()
                        .small()
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if let Some(id) = this.id.as_deref() {
                                this.model.read(cx).engine.change_question(id, key.0, key.1);
                            }
                        })),
                ),
            )
            .children(always.map(|b| div().flex_none().child(b)))
            .into_any_element()
    }

    /// "Accept all": every question waiting that carries a recommended choice takes it.
    pub fn accept_all(&mut self, cx: &mut Context<Self>) {
        if let Some(id) = self.id.as_deref() {
            let model = self.model.read(cx);
            // Allocated: the numbers of the sets shown, a few: those only are accepted.
            let sets: Vec<u32> = model
                .meta(id)
                .map(|m| m.questions.iter().map(|s| s.n).collect())
                .unwrap_or_default();
            model.engine.accept_questions(id, &sets);
        }
        self.cards.picks.clear();
        cx.notify();
    }

    /// The keys' way into the block: the first card waiting has the focus. Whether one did.
    pub fn focus_decisions(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let first = {
            let model = self.model.read(cx);
            self.id
                .as_deref()
                .and_then(|id| model.meta(id))
                .and_then(|m| waiting_after(&m.questions, (0, 0)))
        };
        match first {
            Some(k) => {
                // Made here when the card has not drawn yet (a conversation just opened): the
                // card tracks this same handle when it draws.
                let f = self
                    .cards
                    .focus
                    .entry(k)
                    .or_insert_with(|| cx.focus_handle().tab_stop(true));
                window.focus(f);
                true
            }
            None => false,
        }
    }

    /// Whether the conversation shown has questions to show, as the model has it now.
    pub(super) fn decisions_now(&self, cx: &gpui::App) -> bool {
        self.decisions_in(self.model.read(cx))
    }

    pub(super) fn decisions_in(&self, model: &crate::model::Model) -> bool {
        let Some((id, m)) = self
            .id
            .as_deref()
            .and_then(|id| Some((id, model.meta(id)?)))
        else {
            return false;
        };
        if m.questions.is_empty() {
            return false;
        }
        // While a reply is written the block waits for its end (it would push its buttons under
        // the pointer), unless a CLI's call waits on its answers.
        let writing = model
            .threads
            .get(id)
            .is_some_and(|t| t.running() || !t.streaming.is_empty());
        !writing || m.questions.iter().any(|s| s.cli && s.open() > 0)
    }

    /// Another conversation shown: what the block kept goes.
    pub(super) fn forget_cards(&mut self) {
        self.cards = Cards::default();
    }
}

/// The first question waiting after `key` (its set, then its place there; `(0, 0)` for the
/// first of all).
fn waiting_after(sets: &[Set], key: Key) -> Option<Key> {
    sets.iter()
        .flat_map(|s| {
            s.questions
                .iter()
                .enumerate()
                .filter(|(_, q)| q.answer.is_none())
                .map(move |(k, _)| (s.n, k))
        })
        .find(|k| *k > key)
}
