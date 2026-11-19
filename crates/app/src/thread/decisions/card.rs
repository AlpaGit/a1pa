//! A question waiting, as its card: what it asks, why, what the agent does meanwhile, its choices
//! as buttons (the recommended one first), "Other…" for the user's own words, hidden at rest for a
//! secret. Tab reaches the card; Enter on it takes its recommended choice.

use alpaa_core::Answer;
use alpaa_engine::questions::{Set, said};
use alpaa_ui::markdown::{Body, Tone};
use alpaa_ui::{
    ActiveTheme, Button, ButtonVariant, IconName, Markdown, StyledExt, TextArea, TextAreaEvent,
    TextSize, focus_visible, radius, space,
};
use gpui::{
    AnyElement, AppContext, Context, Entity, Focusable, FontWeight, InteractiveElement,
    IntoElement, MouseButton, ParentElement, SharedString, Styled, Window, div,
    prelude::FluentBuilder,
};

use super::{Key, waiting_after};
use crate::actions::{AcceptAllDecisions, FocusComposer, LeaveDecision, TakeRecommended};
use crate::thread::ThreadView;

impl ThreadView {
    /// A question waiting: what it asks, why, its choices, the user's own words.
    pub(super) fn render_question(
        &mut self,
        s: &Set,
        key: Key,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = cx.theme().clone();
        let q = &s.questions[key.1].question;
        // Copied: the places picked (a few), past the borrow of the view. A question that takes
        // several starts with its recommended choices picked: "Answer" takes them as they are.
        let chosen: Vec<usize> = match s.questions[key.1].answer.as_ref().map(|t| &t.answer) {
            Some(Answer::Picked(at)) => at.clone(),
            _ if q.multi => self
                .cards
                .picks
                .entry(key)
                .or_insert_with(|| q.recommended())
                .clone(),
            _ => Vec::new(),
        };
        // Shared: the card tracks the handle the view keeps for its keys.
        let focus = self
            .cards
            .focus
            .entry(key)
            .or_insert_with(|| cx.focus_handle().tab_stop(true))
            .clone();
        let ring = focus_visible(cx) && focus.is_focused(window);
        let own = self
            .cards
            .own
            .as_ref()
            .filter(|(k, _)| *k == key)
            // Shared: the card draws the field the view keeps.
            .map(|(_, field)| field.clone());
        // Allocated: the card's quiet head (its tag, whether the agent waits), once per frame.
        let head = [
            q.head.as_str(),
            if q.blocks {
                said::decisions_blocks()
            } else {
                ""
            },
        ]
        .into_iter()
        .filter(|t| !t.is_empty())
        .collect::<Vec<_>>()
        .join(", ");
        // Its words, selected and copied as a reply's are: the question, why, and what the
        // agent does meanwhile, as the tool told it.
        let texts = self.cards.texts.entry(key).or_default();
        let text = selectable(&mut texts.text, &q.text, ASKED, cx);
        let context = selectable(&mut texts.context, &q.context, WHY, cx);
        let meanwhile = said::meanwhile(s, q);
        let meanwhile = selectable(
            &mut texts.meanwhile,
            meanwhile.as_deref().unwrap_or_default(),
            MEANWHILE,
            cx,
        );
        let multi = q.multi;
        // Allocated: one button per choice, with its stable id, drawn once per frame.
        let choices: Vec<AnyElement> = q
            .choices
            .iter()
            .enumerate()
            .map(|(c, choice)| {
                let picked = chosen.contains(&c);
                let id = SharedString::from(format!("decision-{}-{}-{c}", key.0, key.1));
                // Copied: the button owns its label (a few words).
                let label = choice.label.clone();
                let variant = match (picked, choice.recommended) {
                    (true, _) | (false, true) => ButtonVariant::Secondary,
                    _ => ButtonVariant::Ghost,
                };
                let mut b = Button::new(id, label)
                    .variant(variant)
                    .small()
                    .detail(choice.recommended.then_some(said::decisions_recommended()))
                    .on_click(cx.listener(move |this, _, _, cx| this.pick(key, c, multi, cx)));
                // A box on each choice of a question that takes several, ticked when picked: the
                // same width either way, nothing moves.
                if multi {
                    b = b.icon(match picked {
                        true => IconName::SquareCheck,
                        false => IconName::Square,
                    });
                }
                if !choice.detail.is_empty() {
                    // Copied: the tooltip owns its words.
                    b = b.tooltip(choice.detail.clone());
                }
                b.into_any_element()
            })
            .collect();
        let confirm = multi.then(|| {
            // Allocated: the button's id, stable for its question.
            Button::new(
                SharedString::from(format!("decision-confirm-{}-{}", key.0, key.1)),
                said::decisions_answer(),
            )
            .variant(ButtonVariant::Secondary)
            .small()
            .disabled(chosen.is_empty())
            .on_click(cx.listener(move |this, _, _, cx| this.confirm(key, cx)))
        });
        let other = own.is_none().then(|| {
            // Allocated: the button's id, stable for its question.
            Button::new(
                SharedString::from(format!("decision-other-{}-{}", key.0, key.1)),
                said::decisions_other(),
            )
            .variant(ButtonVariant::Ghost)
            .small()
            .on_click(cx.listener(move |this, _, window, cx| this.open_own(key, window, cx)))
        });
        let secret = q.secret;
        div()
            .id(SharedString::from(format!(
                "decision-card-{}-{}",
                key.0, key.1
            )))
            .track_focus(&focus)
            .key_context("Decision")
            // On the card itself only: Enter on one of its buttons clicks that button.
            .on_action(cx.listener(move |this, _: &TakeRecommended, window, cx| {
                let on_card = this
                    .cards
                    .focus
                    .get(&key)
                    .is_some_and(|f| f.is_focused(window));
                if on_card {
                    this.take_recommended(key, window, cx);
                } else {
                    cx.propagate();
                }
            }))
            .on_action(cx.listener(|this, _: &AcceptAllDecisions, window, cx| {
                this.accept_all(cx);
                window.dispatch_action(Box::new(FocusComposer), cx);
            }))
            .on_action(cx.listener(|_, _: &LeaveDecision, window, cx| {
                window.dispatch_action(Box::new(FocusComposer), cx);
            }))
            .relative()
            .flex()
            .flex_col()
            .gap(space::S2)
            .px(space::S4)
            .py(space::S3)
            .rounded(radius::MD)
            .bg(theme.bg_surface)
            // Its choices are kept clear of the notice (`crate::clear`).
            .child(crate::clear::keep_clear(false))
            .when(!head.is_empty(), |d| {
                d.child(
                    div()
                        .text_scale(TextSize::Xs)
                        .text_color(theme.text_faint)
                        .child(head),
                )
            })
            .children(text)
            .children(context)
            .children(meanwhile)
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(space::S2)
                    .children(choices)
                    .children(other)
                    .children(confirm),
            )
            .when_some(own, |d, field| {
                // A secret's words hide while their field has not the focus in the window in
                // front, as a sensitive value does; a click on the cover gives it the focus.
                let shown =
                    field.read(cx).focus_handle(cx).is_focused(window) && window.is_window_active();
                let hidden = secret && !shown && !field.read(cx).is_empty();
                // Shared: the cover's handler keeps the field's handle.
                let focus_field = field.clone();
                let cover = hidden.then(|| {
                    div()
                        .id(SharedString::from(format!(
                            "decision-cover-{}-{}",
                            key.0, key.1
                        )))
                        .absolute()
                        .inset_0()
                        .flex()
                        .items_center()
                        .px(space::S3)
                        .rounded(radius::SM)
                        .bg(theme.bg_app)
                        .text_scale(TextSize::Sm)
                        .text_color(theme.text_muted)
                        .child(said::decisions_hidden())
                        .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                            focus_field.read(cx).focus(window);
                            window.prevent_default();
                        })
                });
                d.child(
                    div()
                        .flex()
                        .items_end()
                        .gap(space::S2)
                        .child(
                            div()
                                .relative()
                                .flex_1()
                                .min_w_0()
                                .px(space::S3)
                                .py(space::S2)
                                .rounded(radius::SM)
                                .bg(theme.bg_app)
                                .child(field)
                                .children(cover),
                        )
                        .child(
                            Button::new(
                                SharedString::from(format!("decision-own-{}-{}", key.0, key.1)),
                                said::decisions_answer(),
                            )
                            .variant(ButtonVariant::Secondary)
                            .small()
                            .on_click(cx.listener(move |this, _, _, cx| this.send_own(key, cx))),
                        ),
                )
            })
            .when(ring, |d| {
                d.child(alpaa_ui::focus::focus_ring(radius::MD, cx))
            })
            .into_any_element()
    }

    /// A choice clicked: the answer of a question that takes one; on one that takes several,
    /// picked or let go until "Answer".
    fn pick(&mut self, key: Key, c: usize, multi: bool, cx: &mut Context<Self>) {
        if multi {
            let picks = self.cards.picks.entry(key).or_default();
            match picks.iter().position(|&p| p == c) {
                Some(at) => {
                    picks.remove(at);
                }
                None => picks.push(c),
            }
            cx.notify();
            return;
        }
        self.answer(key, Answer::Picked(vec![c]), cx);
    }

    /// The choices picked on a question that takes several, its answer.
    fn confirm(&mut self, key: Key, cx: &mut Context<Self>) {
        let mut picked = self.cards.picks.remove(&key).unwrap_or_default();
        picked.sort_unstable();
        if !picked.is_empty() {
            self.answer(key, Answer::Picked(picked), cx);
        }
    }

    pub(super) fn answer(&mut self, key: Key, answer: Answer, cx: &mut Context<Self>) {
        if let Some(id) = self.id.as_deref() {
            self.model
                .read(cx)
                .engine
                .answer_question(id, key.0, key.1, answer);
        }
        cx.notify();
    }

    /// Enter on a card: its recommended choice, then the next card waiting has the focus (the
    /// composer, after the last); a card that recommends nothing opens the user's own words.
    fn take_recommended(&mut self, key: Key, window: &mut Window, cx: &mut Context<Self>) {
        let (recommended, next) = {
            let model = self.model.read(cx);
            let sets = self
                .id
                .as_deref()
                .and_then(|id| model.meta(id))
                .map(|m| m.questions.as_slice())
                .unwrap_or_default();
            let recommended = sets
                .iter()
                .find(|s| s.n == key.0)
                .and_then(|s| s.questions.get(key.1))
                .map(|q| q.question.recommended())
                .unwrap_or_default();
            let next = waiting_after(sets, key);
            (recommended, next)
        };
        if recommended.is_empty() {
            self.open_own(key, window, cx);
            return;
        }
        self.answer(key, Answer::Picked(recommended), cx);
        match next.and_then(|k| self.cards.focus.get(&k)) {
            Some(f) => window.focus(f),
            None => window.dispatch_action(Box::new(FocusComposer), cx),
        }
    }

    /// "Other…": the card's field for the user's own words, focused.
    fn open_own(&mut self, key: Key, window: &mut Window, cx: &mut Context<Self>) {
        let field = cx.new(|cx| {
            TextArea::new(window, cx)
                .placeholder_fn(said::decisions_own_hint)
                .max_lines(6)
                .submit_on_enter(true)
        });
        let sub = cx.subscribe(
            &field,
            move |this: &mut Self, _, ev: &TextAreaEvent, cx| match ev {
                TextAreaEvent::Submit => this.send_own(key, cx),
                TextAreaEvent::Cancel => {
                    this.cards.own = None;
                    this.cards._own = None;
                    cx.notify();
                }
                _ => {}
            },
        );
        field.read(cx).focus(window);
        self.cards.own = Some((key, field));
        self.cards._own = Some(sub);
        cx.notify();
    }

    /// The user's own words, their answer.
    fn send_own(&mut self, key: Key, cx: &mut Context<Self>) {
        let Some((_, field)) = self.cards.own.take_if(|(k, _)| *k == key) else {
            return;
        };
        self.cards._own = None;
        // Owned: the answer travels to the engine.
        let text = field.read(cx).text().trim().to_string();
        if !text.is_empty() {
            self.answer(key, Answer::Own(text), cx);
        }
        cx.notify();
    }
}

/// A card's words, kept between frames so that a selection in them stays while the card is
/// drawn again: its question, why, what the agent does meanwhile (each when it has words).
#[derive(Default)]
pub(super) struct Texts {
    text: Option<Entity<Markdown>>,
    context: Option<Entity<Markdown>>,
    meanwhile: Option<Entity<Markdown>>,
}

impl Texts {
    /// Whether `md` is one of the card's words.
    pub(super) fn holds(&self, md: &Entity<Markdown>) -> bool {
        [&self.text, &self.context, &self.meanwhile]
            .into_iter()
            .any(|t| t.as_ref() == Some(md))
    }
}

/// What a card asks: the card's first words, a step above the rest.
const ASKED: Body = Body {
    size: TextSize::Md,
    weight: FontWeight::MEDIUM,
    tone: Tone::Text,
};
/// Why it asks, quieter.
const WHY: Body = Body {
    size: TextSize::Sm,
    weight: FontWeight::NORMAL,
    tone: Tone::Muted,
};
/// What the agent does meanwhile, quieter still.
const MEANWHILE: Body = Body {
    size: TextSize::Sm,
    weight: FontWeight::NORMAL,
    tone: Tone::Faint,
};

/// `words` as text the pointer selects, kept in `slot`: made the first time, read again only
/// when the words change; nothing when there are none.
fn selectable(
    slot: &mut Option<Entity<Markdown>>,
    words: &str,
    body: Body,
    cx: &mut Context<ThreadView>,
) -> Option<Entity<Markdown>> {
    if words.is_empty() {
        *slot = None;
        return None;
    }
    match slot {
        Some(md) if md.read(cx).source() != words => {
            // Owned: the text keeps its words; made only when they change.
            md.update(cx, |md, cx| md.set_source(words.to_string(), cx));
        }
        Some(_) => {}
        // Owned: the text keeps its words, made once per card, shown as written, as they
        // always were (no Markdown read in what the agent asks).
        None => *slot = Some(cx.new(|_| Markdown::plain(words.to_string()).body(body))),
    }
    // Shared: the card draws the text its slot keeps.
    slot.clone()
}
