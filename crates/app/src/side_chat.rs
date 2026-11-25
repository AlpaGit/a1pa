//! A side question (`alpaa_engine::side`), in a dialog above the thread: asked beside the
//! conversation shown, answered from what it holds, without touching it. Enter asks (a question
//! asked while another is answered replaces it), Escape stops an answer being written (else
//! closes); "Bring back" sends the last exchange to the conversation as a message of the user's,
//! the trash empties the side chat at once and the notice can undo it. What the engine keeps of
//! it comes back when the dialog opens again, here or in another front end. Its words are the
//! engine's (`side::said`), the same in every interface. Holding an exchange, the dialog keeps
//! its height: what streams never moves its field or its buttons.

use alpaa_ui::Autoscroll;
use alpaa_ui::scrollbar::Scrollbars;
use std::collections::HashMap;

use alpaa_engine::side::{SideChat, said as w};
use alpaa_ui::{
    ActiveTheme, Button, IconButton, IconName, Markdown, StyledExt, TextArea, TextAreaEvent,
    TextSize, radius, size, space,
};
use gpui::{
    AppContext, Context, Entity, EventEmitter, FocusHandle, InteractiveElement, IntoElement,
    ParentElement, Pixels, Render, ScrollHandle, SharedString, StatefulInteractiveElement, Styled,
    Subscription, Window, div, prelude::FluentBuilder, px,
};

use crate::model::{Change, Model};

pub enum SideChatEvent {
    Dismiss,
    /// What was answered was cleared: the notice offers to undo it.
    Cleared,
    /// The failure is mended in the settings (a connector to add, to sign in again).
    Settings,
    /// Words selected in an answer, searched for in the conversations (its menu).
    Search(String),
    /// A reply's link follows the browser chosen in the window's settings, or the other one when
    /// its click asks for the other way.
    OpenLink(String, alpaa_ui::markdown::LinkWay),
}

pub struct SideChatView {
    model: Entity<Model>,
    /// The conversation it is beside.
    id: String,
    input: Entity<TextArea>,
    /// The questions as drawn, by the moment they were asked, in their order; their answers
    /// rendered once each; the one being written.
    questions: Vec<(i64, SharedString)>,
    answers: HashMap<i64, Entity<Markdown>>,
    /// One keyboard stop per answer, created with the exchange and removed with it.
    answer_focus: HashMap<i64, FocusHandle>,
    live: Entity<Markdown>,
    scroll: ScrollHandle,
    /// The menu of an answer's selection, code block or link, while open (`menu`).
    menu: Option<alpaa_ui::PointerMenu>,
    /// A selection's menu goes away when its selection does; other targets survive streaming.
    menu_selection: bool,
    /// Stable exchange id: the keyboard menu survives replacement of live Markdown at turn end.
    menu_answer: Option<i64>,
    _subs: Vec<Subscription>,
}

#[path = "side_chat_menu.rs"]
mod menu;

impl EventEmitter<SideChatEvent> for SideChatView {}

/// How close to the end the body counts as at its end: it then follows what is written.
const AT_END: Pixels = px(4.);

impl SideChatView {
    pub fn new(
        model: Entity<Model>,
        id: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let input = cx.new(|cx| {
            TextArea::new(window, cx)
                .placeholder_fn(w::side_placeholder)
                .max_lines(6)
                .submit_on_enter(true)
        });
        let subs = vec![
            cx.subscribe(
                &input,
                |this: &mut Self, _, ev: &TextAreaEvent, cx| match ev {
                    TextAreaEvent::Submit => this.ask(cx),
                    TextAreaEvent::Cancel => this.escape(cx),
                    _ => {}
                },
            ),
            cx.subscribe(&model, |this: &mut Self, _, change: &Change, cx| {
                if matches!(change, Change::Side(id) if *id == this.id) {
                    this.told(cx);
                }
            }),
        ];
        model.read(cx).engine.side_chat(&id);
        let mut view = SideChatView {
            model,
            id,
            input,
            questions: Vec::new(),
            answers: HashMap::new(),
            // Owned by this dialog: stable focus handles follow the exchanges, never their rank.
            answer_focus: HashMap::new(),
            live: {
                let view = cx.entity().downgrade();
                // Owned by the Markdown entity; its empty source grows with the reply.
                cx.new(|_| Markdown::new(String::new()).on_link(menu::reply_link(view)))
            },
            scroll: ScrollHandle::new(),
            menu: None,
            menu_selection: false,
            menu_answer: None,
            _subs: subs,
        };
        // What another front end left here shows at once; the engine's answer follows.
        view.told(cx);
        view.scroll.scroll_to_bottom();
        view
    }

    pub fn focus(&self, window: &mut Window, cx: &gpui::App) {
        self.input.read(cx).focus(window);
    }

    /// Text selected in a reply, quoted in the question being written (as the composer quotes),
    /// the focus in its field.
    pub fn quote(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        let field = self.input.read(cx);
        let at = field.selection().end;
        let inserted = crate::composer::quoted(&field.text()[..at], text);
        self.focus(window, cx);
        self.input
            .update(cx, |i, cx| i.insert_at(at, &inserted, cx));
    }

    /// The conversation it is beside.
    pub fn id(&self) -> &str {
        &self.id
    }

    /// The question being written, not asked yet (kept by the window while the dialog is closed:
    /// AGENTS.md §3, nothing typed is lost).
    pub fn typed<'a>(&self, cx: &'a gpui::App) -> &'a str {
        self.input.read(cx).text()
    }

    /// The question as it was being written when the dialog closed, before what came back to the
    /// field since (a question left unanswered): both are kept.
    pub fn retype(&mut self, text: String, cx: &mut Context<Self>) {
        self.input.update(cx, |i, cx| {
            let back = i.text().trim();
            // Joined once, when the dialog opens again.
            let whole = if back.is_empty() || text.trim() == back {
                text
            } else {
                format!("{text}\n\n{back}")
            };
            i.set_text(whole, cx);
        });
    }

    fn chat<'a>(&self, cx: &'a gpui::App) -> Option<&'a SideChat> {
        self.model.read(cx).sides.get(&self.id)
    }

    fn ask(&mut self, cx: &mut Context<Self>) {
        // Owned: the question travels to the engine, the field is emptied.
        let question = self.input.read(cx).text().trim().to_string();
        if question.is_empty() {
            return;
        }
        self.input.update(cx, |i, cx| i.clear(cx));
        // Asked here: if it gets no answer, it comes back to this field (the id owned by the
        // map the first time only).
        self.model.update(cx, |m, _| {
            m.sides.entry(self.id.clone()).or_default().asked(&question)
        });
        self.model.read(cx).engine.side_ask(&self.id, question);
        // The user asked: the latest exchange shows, wherever the body was.
        self.scroll.scroll_to_bottom();
    }

    /// Escape: stops the answer being written, else closes.
    fn escape(&mut self, cx: &mut Context<Self>) {
        if self.chat(cx).is_some_and(SideChat::answering) {
            self.model.read(cx).engine.side_stop(&self.id);
        } else {
            cx.emit(SideChatEvent::Dismiss);
        }
    }

    /// Whether the body shows its end: what is written then keeps showing.
    fn at_end(&self) -> bool {
        let max = self.scroll.max_offset().height;
        -self.scroll.offset().y >= max - AT_END
    }

    /// The engine told something: the questions and answers drawn follow, a question without an
    /// answer comes back to an empty field (else it waits there for one), and the body follows
    /// what is written while it shows its end.
    fn told(&mut self, cx: &mut Context<Self>) {
        if self.input.read(cx).is_empty() {
            let back = self.model.update(cx, |m, _| {
                m.sides.get_mut(&self.id).and_then(SideChat::take_back)
            });
            if let Some(question) = back {
                self.input.update(cx, |i, cx| i.set_text(question, cx));
            }
        }
        let follow = self.at_end();
        // The questions as drawn and the answers not yet rendered (copies: a Markdown owns its
        // source, a question is drawn every frame), read once per change; the one being written.
        type Read = (Vec<(i64, SharedString)>, Vec<(i64, String)>, String);
        let (questions, new, live): Read = match self.chat(cx) {
            Some(chat) => (
                chat.kept
                    .iter()
                    .map(|a| (a.at, SharedString::from(a.q.clone())))
                    .collect(),
                chat.kept
                    .iter()
                    .filter(|a| !a.a.is_empty() && !self.answers.contains_key(&a.at))
                    .map(|a| (a.at, a.a.clone()))
                    .collect(),
                chat.live.clone(),
            ),
            None => (Vec::new(), Vec::new(), String::new()),
        };
        // Exchanges brought back or cleared leave their rendering too.
        self.answers
            .retain(|k, _| questions.iter().any(|(at, _)| at == k));
        self.answer_focus
            .retain(|k, _| questions.iter().any(|(at, _)| at == k));
        for (at, _) in &questions {
            self.answer_focus
                .entry(*at)
                .or_insert_with(|| cx.focus_handle().tab_stop(true));
        }
        for (at, answer) in new {
            let view = cx.entity().downgrade();
            let md = cx.new(|_| Markdown::new(answer).on_link(menu::reply_link(view)));
            self.answers.insert(at, md);
        }
        self.questions = questions;
        self.live.update(cx, |m, cx| m.set_source(live, cx));
        // A selection's menu whose answer or selection is gone goes too (dropped: drawn no more).
        if self.menu.is_some()
            && (self.questions.is_empty()
                || (self.menu_selection && self.held_answer(cx).is_none()))
        {
            self.menu = None;
            self.menu_answer = None;
        }
        if follow {
            self.scroll.scroll_to_bottom();
        }
        cx.notify();
    }
}

impl Render for SideChatView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let room = window.viewport_size().height - size::PALETTE_TOP - space::S8;
        // What the frame needs of the side chat, read from the model without copying it.
        let (state, answering, can_bring, mend, live_at) = match self.chat(cx) {
            Some(chat) => (
                // A shared string for the frame: borrowed for the fixed sentences.
                chat.state().map(SharedString::from),
                chat.answering(),
                chat.can_bring(),
                chat.failed.as_ref().is_some_and(|f| f.in_settings()),
                chat.kept
                    .last()
                    .map(|a| a.at)
                    .filter(|at| chat.live_of(*at).is_some()),
            ),
            None => (None, false, false, false, None),
        };
        let empty = self.questions.is_empty();
        // The answer holding the selection whose menu the keyboard opened: the menu goes under it.
        let menu_under = self
            .menu
            .as_ref()
            .filter(|m| !m.at_pointer())
            .and(self.menu_answer);
        let body = div()
            .id("side-body")
            .track_scroll(&self.scroll)
            .autoscroll(&self.scroll)
            .scrollbar("side-body-bar", &self.scroll)
            .overflow_y_scroll()
            .flex_1()
            .min_h_0()
            .mt(space::S3)
            .mb(space::S3)
            .px(space::S4)
            .flex()
            .flex_col()
            .gap(space::S4)
            // A selection, code block or link in an answer: its menu at the pointer.
            .on_mouse_down(
                gpui::MouseButton::Right,
                cx.listener(|this, e: &gpui::MouseDownEvent, window, cx| {
                    this.right_press(e.position, window, cx)
                }),
            )
            .when(empty, |d| {
                d.child(
                    div()
                        .text_scale(TextSize::Sm)
                        .text_color(theme.text_faint)
                        .child(w::side_empty()),
                )
            })
            .children(self.questions.iter().map(|(at, q)| {
                let answer = match self.answers.get(at) {
                    // Shares of the rendered answers, for this frame.
                    Some(md) => Some(md.clone()),
                    None if live_at == Some(*at) => Some(self.live.clone()),
                    None => None,
                };
                let menu = self
                    .menu
                    .as_ref()
                    .filter(|_| Some(*at) == menu_under)
                    .map(|m| m.render());
                div()
                    .id(("side-answer", *at as u64))
                    .key_context("SideAnswer")
                    .when_some(self.answer_focus.get(at), |d, focus| d.track_focus(focus))
                    .when(
                        alpaa_ui::focus_visible(cx)
                            && self
                                .answer_focus
                                .get(at)
                                .is_some_and(|focus| focus.contains_focused(window, cx)),
                        |d| d.bg(theme.bg_surface).rounded(radius::MD),
                    )
                    .relative()
                    .flex()
                    .flex_col()
                    .gap(space::S2)
                    .child(
                        div()
                            .text_scale(TextSize::Md)
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(theme.text)
                            // A share of the question drawn.
                            .child(q.clone()),
                    )
                    .children(answer)
                    .when_some(menu, |d, menu| {
                        d.child(
                            div()
                                .absolute()
                                .top_full()
                                .right_0()
                                .w(size::MENU_WIDTH)
                                .child(menu),
                        )
                    })
            }));
        // While an answer is written, Stop takes the place of Bring back (one action at a time);
        // after each, the field has the focus again.
        let lead = if answering {
            Button::new("side-stop", w::side_stop())
                .small()
                .on_click(cx.listener(|this, _, window, cx| {
                    this.model.read(cx).engine.side_stop(&this.id);
                    this.focus(window, cx);
                }))
        } else {
            Button::new("side-bring", w::side_bring())
                .small()
                .disabled(!can_bring)
                .on_click(cx.listener(|this, _, window, cx| {
                    this.model.read(cx).engine.side_bring(&this.id);
                    this.focus(window, cx);
                }))
        };
        let clear = IconButton::new("side-clear", IconName::Trash, w::side_clear())
            .disabled(empty)
            .on_click(cx.listener(move |this, _, window, cx| {
                this.model.read(cx).engine.side_clear(&this.id);
                // Only what was answered can come back: nothing else to offer.
                if can_bring {
                    cx.emit(SideChatEvent::Cleared);
                }
                this.focus(window, cx);
            }));
        let footer = div()
            .flex()
            .items_center()
            .justify_between()
            .gap(space::S2)
            .px(space::S4)
            .pb(space::S3)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(space::S2)
                    .min_w_0()
                    .child(
                        div()
                            .min_w_0()
                            .text_scale(TextSize::Sm)
                            .text_color(theme.text_faint)
                            .children(state),
                    )
                    .when(mend, |d| {
                        d.child(
                            Button::new("side-settings", w::side_settings())
                                .ghost()
                                .small()
                                .on_click(
                                    cx.listener(|_, _, _, cx| cx.emit(SideChatEvent::Settings)),
                                ),
                        )
                    }),
            )
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(space::S2)
                    .child(lead)
                    .child(clear),
            );
        let height = size::PALETTE_HEIGHT.min(room);
        div()
            .absolute()
            .inset_0()
            .flex()
            .items_start()
            .justify_center()
            .pt(size::PALETTE_TOP)
            .px(space::S4)
            .child(
                div()
                    .id("side-chat")
                    .key_context("Overlay SideChat")
                    // Shift+F10 and the Menu key, before the field takes them: the menu of text
                    // selected in an answer, if the field has no selection of its own.
                    .capture_action(cx.listener(
                        |this, _: &alpaa_ui::text_area::keymap::ShowContextMenu, window, cx| {
                            this.key_menu(window, cx)
                        },
                    ))
                    .on_action(
                        cx.listener(|this, _: &crate::actions::ContextMenu, window, cx| {
                            this.key_menu(window, cx)
                        }),
                    )
                    .w(size::PALETTE_WIDTH)
                    .max_w_full()
                    .max_h(height)
                    // Holding an exchange, its height stays: what streams moves nothing.
                    .when(!empty, |d| d.h(height))
                    .flex()
                    .flex_col()
                    .rounded(radius::LG)
                    .bg(theme.bg_raised)
                    .shadow(theme.floating_shadow())
                    .occlude()
                    .on_mouse_down_out(cx.listener(|_, e: &gpui::MouseDownEvent, _, cx| {
                        // A click on its field's context menu, drawn above it, is not one beside;
                        // nor one on the notice, which offers the Undo of its "Clear".
                        if !alpaa_ui::context_menu_open()
                            && !crate::clear::on_notice(e.position, cx)
                        {
                            cx.emit(SideChatEvent::Dismiss)
                        }
                    }))
                    // The notice keeps out of it while it has room (`crate::clear`).
                    .relative()
                    .child(crate::clear::keep_clear(true))
                    .child(
                        div()
                            .px(space::S4)
                            .pt(space::S3)
                            .text_scale(TextSize::Sm)
                            .text_color(theme.text_muted)
                            .child(w::side_title()),
                    )
                    .child(body)
                    .child(
                        div()
                            .mx(space::S4)
                            .mb(space::S2)
                            .px(space::S3)
                            .py(space::S2)
                            .rounded(radius::MD)
                            .bg(theme.bg_surface)
                            .child(self.input.clone()),
                    )
                    .child(footer),
            )
            .children(
                self.menu
                    .as_ref()
                    .filter(|m| m.at_pointer())
                    .map(|m| m.render()),
            )
    }
}
