//! The agent's questions to the user, at the end of the thread (`alpaa_engine::questions`): one
//! block, "Decisions (N)", a card for each question waiting (`card`), the "Auto decisions"
//! switch, "Accept all", and the chip
//! that has the agent go on with its next step. Nothing here takes the focus by itself; Tab, or
//! the block's keys, reach the cards, and Enter on one takes its recommended choice.

mod card;
mod menu;

use std::collections::HashMap;

use alpaa_engine::questions::{Set, said};
use alpaa_ui::{
    ActiveTheme, Button, ButtonVariant, IconName, StyledExt, TextArea, TextSize, space,
};
use gpui::{
    AnyElement, Context, Entity, FocusHandle, FontWeight, InteractiveElement, IntoElement,
    MouseButton, MouseDownEvent, ParentElement, Styled, Subscription, Window, div,
    prelude::FluentBuilder,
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
    /// Each card's words, as text the pointer selects and copies, by its question.
    texts: HashMap<Key, card::Texts>,
    /// The menu of words selected in a card or in a turn's steps, while it is open (`menu`).
    menu: Option<alpaa_ui::PointerMenu>,
}

impl Cards {
    /// Whether `md` is the words of one of the cards.
    pub(super) fn holds(&self, md: &Entity<alpaa_ui::Markdown>) -> bool {
        self.texts.values().any(|t| t.holds(md))
    }

    /// The menu of words selected in a card or in a turn's steps, drawn over the thread while
    /// it is open.
    pub(super) fn menu(&self) -> Option<AnyElement> {
        self.menu.as_ref().map(alpaa_ui::PointerMenu::render)
    }
}

impl ThreadView {
    /// The block, for the conversation shown; nothing when it has no questions.
    pub(super) fn render_decisions(
        &mut self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        // Owned: rendering the cards mutably borrows the view after reading the model.
        let Some(id) = self.id.clone() else {
            return div().into_any_element();
        };
        let (sets, auto) = {
            let model = self.model.read(cx);
            let Some(m) = model.meta(&id) else {
                return div().into_any_element();
            };
            if alpaa_engine::questions::open(&m.questions) == 0 {
                return div().into_any_element();
            }
            // Cloned: the block's few questions, read once per frame it is drawn, past the
            // model's borrow (its buttons call back into it).
            let sets = m.questions.clone();
            (sets, model.auto_answers(&id))
        };
        let theme = cx.theme().clone();
        let open = alpaa_engine::questions::open(&sets);
        let recommends = sets
            .iter()
            .flat_map(|s| &s.questions)
            .any(|q| q.answer.is_none() && !q.question.recommended().is_empty());
        // Copied: the chip's words, moved into its click.
        let next = sets
            .iter()
            .rev()
            .filter(|s| s.open() > 0)
            .find_map(|s| s.next.clone());
        // Allocated: the title, once per frame the block is drawn.
        let title = said::decisions_title().replace("{n}", &open.to_string());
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
                if q.answer.is_none() {
                    rows.push(self.render_question(s, key, window, cx));
                }
            }
        }
        div()
            .flex()
            .flex_col()
            .gap(space::S3)
            // A right press on words selected in a card: their menu (`menu`).
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|this, e: &MouseDownEvent, window, cx| {
                    this.card_right_press(e.position, window, cx)
                }),
            )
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
        let Some(m) = self.id.as_deref().and_then(|id| model.meta(id)) else {
            return false;
        };
        // `ask` lets the agent continue: waiting for the turn's end would hide the very cards
        // its answer says are shown. The list preserves the reader's place when this row comes.
        alpaa_engine::questions::open(&m.questions) > 0
    }

    /// Another conversation shown: what the block kept goes.
    pub(super) fn forget_cards(&mut self) {
        self.cards = Cards::default();
    }

    /// The questions changed (answered here, on their own, from another interface): the words of
    /// the cards answered go, whether the block is drawn or not, and words selected in them too
    /// (nothing shows them any more; the copy and the quote would take them).
    pub(super) fn prune_cards(&mut self, cx: &mut Context<Self>) {
        if self.cards.texts.is_empty() {
            return;
        }
        let held = alpaa_ui::markdown::held_selection(cx);
        let mut let_go = false;
        {
            let model = self.model.read(cx);
            let sets = self
                .id
                .as_deref()
                .and_then(|id| model.meta(id))
                .map(|m| m.questions.as_slice())
                .unwrap_or_default();
            self.cards.texts.retain(|k, texts| {
                let open = sets
                    .iter()
                    .find(|s| s.n == k.0)
                    .and_then(|s| s.questions.get(k.1))
                    .is_some_and(|q| q.answer.is_none());
                let_go |= !open && held.as_ref().is_some_and(|h| texts.holds(h));
                open
            });
        }
        if let_go {
            alpaa_ui::markdown::clear_selection(cx);
        }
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
