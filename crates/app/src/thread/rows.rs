//! The rows of a thread: the user's messages (with their versions), replies, folded steps, the
//! reply being written, a failure with its action, and the empty state.

use alpaa_engine::TurnState;
use alpaa_ui::{ActiveTheme, Button, IconButton, IconName, StyledExt, TextSize, size, space};
use gpui::{
    Context, HighlightStyle, InteractiveElement, IntoElement, ParentElement, SharedString, Styled,
    StyledText, Window, div, prelude::FluentBuilder,
};

use super::failure::{Held, limit_held};
use super::{Row, ThreadView};
use crate::model::Item;
use crate::strings as s;

impl ThreadView {
    pub(super) fn render_row(
        &mut self,
        ix: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        match self.rows.get(ix) {
            None => div().into_any_element(),
            // Folded away with its turn's details: nothing, not even its air.
            Some(row) if self.row_folded(row) => div().into_any_element(),
            Some(row) => {
                let body = self.render_marked(row, window, cx);
                self.frame(ix, body)
            }
        }
    }

    /// Whether `row` shows nothing: its turn's details are folded (`folds`).
    fn row_folded(&self, row: Row) -> bool {
        matches!(row, Row::Item(first) if self.folds.hidden(first))
    }

    /// A row's place: centered, at the reading width. Its probe notes where it is drawn: the
    /// request kept at the top follows what is read (`request`).
    fn frame(&self, ix: usize, body: gpui::AnyElement) -> gpui::AnyElement {
        // Shared with the probe, which writes where the row is drawn once it is laid out.
        let drawn = std::rc::Rc::clone(&self.drawn);
        div()
            .relative()
            .w_full()
            .flex()
            .justify_center()
            .pl(space::S8)
            .pr(space::S6)
            .pb(space::S4)
            // Never wider than its room, whatever it holds: a long path or address wraps.
            .child(div().w_full().min_w_0().child(body))
            .child(
                gpui::canvas(move |bounds, _, _| drawn.note(ix, bounds), |_, _, _, _| {})
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full(),
            )
            .into_any_element()
    }

    /// A row's content; `revealed`: the keyboard's cursor is on it, its buttons show as on hover.
    pub(super) fn render_body(
        &mut self,
        row: Row,
        revealed: bool,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let item = match row {
            Row::Item(first) => self.item(first, cx),
            _ => None,
        };
        match (row, item) {
            (
                _,
                Some(Item::User {
                    first,
                    text,
                    images,
                    files,
                }),
            ) => self.render_user(first, text, images, files, revealed, cx),
            (_, Some(Item::Agent { first, text })) => {
                let group: SharedString = format!("agent-{first}").into();
                let md = self.markdown(first, &text, cx);
                let asked = self.asked_before(first, cx);
                let running = self
                    .model
                    .read(cx)
                    .thread_of(self.id.as_deref())
                    .is_some_and(|t| t.running());
                // A long turn this reply ended keeps its duration, quiet, where its actions are.
                let took = self
                    .model
                    .read(cx)
                    .thread_of(self.id.as_deref())
                    .and_then(|t| {
                        let over =
                            matches!(t.turn, None | Some(TurnState::Idle)) && t.loaded_to.is_none();
                        alpaa_engine::waiting::kept(&t.roots, first, over, &t.begans)
                    });
                let faint = cx.theme().text_faint;
                // The reply's other versions (the same message answered by other models, or a
                // new answer): its turn starts with it.
                let versions = self
                    .versions_of(first)
                    .map(|(shown, all)| self.render_versions(first, shown, all, cx));
                div()
                    .group(group.clone())
                    .flex()
                    .flex_col()
                    .gap(space::S1)
                    .child(md)
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(space::S1)
                            .child(
                                self.copy_button(
                                    format!("copy-agent-{first}").into(),
                                    group.clone(),
                                    text,
                                    cx,
                                )
                                .revealed(revealed),
                            )
                            .when_some(asked.filter(|_| !running), |d, (at, question)| {
                                d.child(
                                    IconButton::new(
                                        ("regenerate", first as usize),
                                        IconName::RefreshCw,
                                        s::regenerate(),
                                    )
                                    .reveal_on_hover(group)
                                    .revealed(revealed)
                                    .on_click(cx.listener(
                                        move |this, _, window, cx| {
                                            if let Some(f) = &this.on_regenerate {
                                                f(at, question.to_string(), window, cx);
                                            }
                                        },
                                    )),
                                )
                            })
                            .children(versions)
                            // At the row's end: the buttons keep their place whether it shows
                            // or not. Its text, a few characters, made for the frame.
                            .when_some(took, |d, ms| {
                                d.child(
                                    div()
                                        .ml_auto()
                                        .text_scale(TextSize::Sm)
                                        .text_color(faint)
                                        .child(alpaa_engine::waiting::elapsed(ms)),
                                )
                            }),
                    )
                    .into_any_element()
            }
            (
                _,
                Some(Item::Steps {
                    first,
                    last,
                    activity,
                }),
            ) => {
                // A turn that starts with its steps: its other versions under them.
                let versions = self
                    .versions_of(first)
                    .map(|(shown, all)| self.render_versions(first, shown, all, cx));
                let steps = self.render_steps(first, last, &activity, revealed, cx);
                match versions {
                    Some(versions) => div()
                        .flex()
                        .flex_col()
                        .gap(space::S1)
                        .child(steps)
                        .child(versions)
                        .into_any_element(),
                    None => steps,
                }
            }
            // A turn cut when the app closed goes on after its note, or stays cut: one quiet
            // line, in the interface's language, never the words the model got.
            (_, Some(Item::Other { kind, text, .. }))
                if alpaa_engine::resume::is_note(kind, &text) =>
            {
                // Owned by the row's text element (a short static line copied).
                Self::quiet(alpaa_engine::resume::line(&text).to_string(), cx)
            }
            // A report of the goal's reviewer: one quiet line, in the interface's language.
            (_, Some(Item::Other { kind, text, .. }))
                if let Some(line) = alpaa_engine::goal::said::report_line(kind, &text) =>
            {
                Self::quiet(line, cx)
            }
            // The note that opens a fresh start: its head as a quiet line, in the interface's
            // language, the brief under it.
            (_, Some(Item::Other { first, kind, text }))
                if kind == alpaa_core::Kind::Note
                    && alpaa_engine::fresh::read_note(&text).is_some() =>
            {
                match alpaa_engine::fresh::read_note(&text) {
                    Some((title, brief)) => div()
                        .flex()
                        .flex_col()
                        .gap(space::S2)
                        .child(Self::quiet(alpaa_engine::fresh::note_head(title), cx))
                        .child(self.markdown(first, brief, cx))
                        .into_any_element(),
                    // The guard read it: never here, drawn as any note all the same.
                    None => div()
                        .child(self.markdown(first, &text, cx))
                        .into_any_element(),
                }
            }
            // A report or a message of another conversation: one quiet line that names who sent
            // it, its words under it (`reports`).
            (_, Some(Item::Other { first, kind, text }))
                if let Some(row) = self.render_report(first, kind, &text, revealed, cx) =>
            {
                row
            }
            (_, Some(Item::Other { first, text, .. })) => div()
                .child(self.markdown(first, &text, cx))
                .into_any_element(),
            (Row::Note(at), _) => Self::quiet(self.note_line(at, cx), cx),
            // Held by another a1pa process: one quiet line, never an error.
            (Row::Elsewhere, _) => Self::quiet(s::elsewhere().to_string(), cx),
            (Row::Live, _) => self.render_live(cx),
            (Row::Failure, _) => self.render_failure(cx),
            // Drawn with the window, before the body (`render_marked`).
            (Row::Decisions, _) => div().into_any_element(),
            // Turns are not nested; an item gone meanwhile shows nothing.
            (Row::Item(_), None) => div().into_any_element(),
        }
    }

    fn render_live(&self, cx: &mut Context<Self>) -> gpui::AnyElement {
        let theme = cx.theme().clone();
        let model = self.model.read(cx);
        let thread = model.thread_of(self.id.as_deref());
        // The latest lines of the thought only: never a copy of all of it at every frame.
        let thought = thread
            .filter(|t| t.streaming.is_empty())
            .map(|t| t.thinking.trim())
            .filter(|t| !t.is_empty())
            .map(|t| {
                let from = t.char_indices().rev().nth(599).map_or(0, |(at, _)| at);
                t[from..].to_string()
            });
        // Waiting says on what, and until when when it is known (a usage limit resets then): a
        // model's own limit names it, since the account's other models answer meanwhile.
        let now = chrono::Utc::now().timestamp_millis();
        let on_limit =
            thread.is_some_and(|t| matches!(t.turn, Some(TurnState::Waiting { limit: true, .. })));
        let held = if on_limit {
            limit_held(model, self.id.as_deref(), None, now)
        } else {
            Held::Nothing
        };
        let waiting: Option<String> = thread.and_then(|t| match &t.turn {
            Some(TurnState::Waiting {
                limit: true,
                until: Some(at),
                ..
            }) => Some(match &held {
                Held::Model(name) => s::model_limit_wait().replace("{model}", name),
                _ => s::limit_wait().to_string(),
            })
            .map(|text| text.replace("{in}", &s::duration(at - now))),
            Some(TurnState::Waiting { limit: true, .. }) => Some(s::limit_wait_soon().to_string()),
            // A folder that cannot be opened: named, and the turn goes on its own once it is back.
            Some(TurnState::Waiting {
                folder: Some(folder),
                ..
            }) => Some(alpaa_engine::waiting::folder_line(folder)),
            Some(TurnState::Waiting { .. }) => Some(s::retrying().to_string()),
            _ => None,
        });
        // Waiting for a folder, the conversation's folders are one click away (its folder menu:
        // another folder, or none), and changing them sends the turn at once.
        let on_folder = thread.is_some_and(|t| {
            matches!(
                t.turn,
                Some(TurnState::Waiting {
                    folder: Some(_),
                    ..
                })
            )
        });
        // While it waits, what answers now is one click away: another model of the account
        // when only this one is at its limit, else another account if there is one.
        let reset = match held {
            Held::Account => super::failure::resettable(model, self.id.as_deref(), None),
            _ => None,
        };
        let instead = match held {
            Held::Model(_) => Some(s::pick_model()),
            Held::Account if model.connectors.len() > 1 => Some(s::use_other_account()),
            _ => None,
        };
        let at_work = thread
            .is_some_and(|t| matches!(t.turn, Some(TurnState::Running | TurnState::Settling)));
        // The agent's own list of the turn, under what it writes (`todos`).
        let todos = self.render_todos(cx);
        if self.live_len > 0 {
            return div()
                .child(self.live.clone())
                .children(todos)
                .into_any_element();
        }
        // A wait with its reason says it; else the turn's verb, its mark turning and its letters
        // lit in turn (`waiting`), and how long the turn has run.
        let label = waiting;
        let verb = label.is_none().then(|| self.turn_verb(cx)).flatten();
        let moving = at_work && !theme.reduce_motion;
        let mark =
            super::waiting_line::mark(self.pulse, moving, theme.signature_or(theme.text_muted));
        // A few characters, made for the frame (the frame comes when the text changes).
        let timer = self
            .turn_began
            .map(|at| alpaa_engine::waiting::elapsed(now - at));
        // One line high. A reason longer than the thread is wide (a folder's long path) wraps
        // under its own width rather than run out of the thread, the mark and the timer on its
        // first line: the mark stands in a box one line high, the texts padded to it.
        let reasoned = label.is_some();
        let line = size::LIVE_LINE.max(TextSize::Sm.line_height());
        let pad = (line - TextSize::Sm.line_height()) / 2.;
        div()
            .flex()
            .flex_col()
            .gap(space::S1)
            .child(
                div()
                    .min_h(line)
                    .flex()
                    .when(reasoned, |d| d.items_start())
                    .when(!reasoned, |d| d.items_center())
                    .gap(space::S2)
                    .child(div().h(line).flex().items_center().child(mark))
                    .when_some(verb, |d, verb| {
                        d.child(super::waiting_line::verb(verb, self.pulse, moving, &theme))
                    })
                    .when_some(label, |d, label| {
                        d.child(
                            div()
                                .min_w_0()
                                .py(pad)
                                .text_scale(TextSize::Sm)
                                .text_color(theme.text_faint)
                                .child(label),
                        )
                    })
                    .when_some(timer, |d, timer| {
                        d.child(
                            div()
                                .py(pad)
                                .text_scale(TextSize::Sm)
                                .text_color(theme.text_faint)
                                .child(timer),
                        )
                    }),
            )
            .when(instead.is_some() || reset.is_some() || on_folder, |d| {
                d.child(
                    // The buttons' own padding lines their labels up with the line's text: a
                    // banked reset first where the account has one, then another account.
                    div()
                        .flex()
                        .gap(space::S2)
                        .when_some(reset, |d, id| {
                            d.child(
                                Button::new("wait-reset", alpaa_engine::usage::said::use_reset())
                                    .link()
                                    .small()
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        if let Some(f) = &this.on_reset {
                                            f(id.clone(), window, cx);
                                        }
                                    })),
                            )
                        })
                        .when_some(instead, |d, label| {
                            d.child(Button::new("wait-instead", label).link().small().on_click(
                                cx.listener(|this, _, window, cx| {
                                    if let Some(f) = &this.on_pick_model {
                                        f(window, cx);
                                    }
                                }),
                            ))
                        })
                        .when(on_folder, |d| {
                            d.child(
                                Button::new("wait-folder", s::wait_change_folder())
                                    .link()
                                    .small()
                                    .on_click(|_, window, cx| {
                                        // Boxed: GPUI dispatches an action as a trait object.
                                        window.dispatch_action(
                                            Box::new(crate::actions::OpenFolderMenu),
                                            cx,
                                        )
                                    }),
                            )
                        }),
                )
            })
            // The model's thought while it thinks: a few quiet lines, the latest ones.
            .when_some(thought, |d, tail| {
                d.child(
                    div()
                        .pl(space::S4)
                        .line_clamp(3)
                        .text_scale(TextSize::Sm)
                        .text_color(theme.text_faint)
                        .child(tail),
                )
            })
            .children(todos)
            .into_any_element()
    }

    /// A room nobody wrote in yet: what a room is for, without the question, the folders or
    /// the connectors of a new conversation (no turn runs in a room).
    fn render_empty_room(&self, cx: &mut Context<Self>) -> gpui::AnyElement {
        use alpaa_engine::rooms::said;
        let theme = cx.theme();
        div()
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(space::S3)
            .px(space::S6)
            .pb(space::S16)
            .child(
                div()
                    .text_scale(TextSize::Xl)
                    .text_color(theme.text)
                    .child(said::room_empty_title()),
            )
            .child(
                div()
                    .text_scale(TextSize::Md)
                    .text_color(theme.text_muted)
                    .child(said::room_empty_body()),
            )
            .into_any_element()
    }

    pub(super) fn render_empty(&self, cx: &mut Context<Self>) -> gpui::AnyElement {
        let in_room = {
            let model = self.model.read(cx);
            let shown = self.id.as_deref().and_then(|id| model.meta(id));
            shown.is_some_and(|m| m.room.is_some())
        };
        if in_room {
            return self.render_empty_room(cx);
        }
        let theme = cx.theme().clone();
        let no_connector = self.model.read(cx).connectors.is_empty();
        let (title, body) = if no_connector {
            (s::no_connector_title(), s::no_connector_body())
        } else {
            (s::empty_title(), s::empty_body())
        };
        // With no connector, the account CLIs on the machine; one already signed in takes the
        // main action from "Add a connector".
        let found = no_connector.then(|| self.render_found(cx));
        let found_ready = found.as_ref().is_some_and(|(_, ready)| *ready);
        // With a connector and no folder, the folders a CLI last worked in.
        let worked = (!no_connector).then(|| self.render_worked(cx)).flatten();
        div()
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(space::S3)
            .pb(space::S16)
            // a1pa's name over the question, its "1" in the signature color (AGENTS.md §4).
            .child({
                let name = s::app();
                let one = name.find('1').map(|at| {
                    let color = theme.signature_or(theme.text_muted);
                    let style = HighlightStyle {
                        color: Some(color),
                        ..Default::default()
                    };
                    (at..at + 1, style)
                });
                div()
                    .pb(space::S1)
                    .text_scale(TextSize::Md)
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_color(theme.text_muted)
                    .child(StyledText::new(name).with_highlights(one))
            })
            .child(
                div()
                    .text_scale(TextSize::Xl)
                    .text_color(theme.text)
                    .child(title),
            )
            .child(
                div()
                    .relative()
                    .w_full()
                    .flex()
                    .justify_center()
                    .child(
                        div()
                            .text_scale(TextSize::Md)
                            .text_color(theme.text_muted)
                            .child(body),
                    )
                    // The folders hang under the body without taking room: the centered text
                    // stays where it is when they come, change or go (AGENTS.md §3.5).
                    .when_some(worked, |d, line| {
                        d.child(div().absolute().top_full().left_0().right_0().child(line))
                    }),
            )
            .when_some(found.map(|(list, _)| list), |d, list| d.child(list))
            .when(no_connector, |d| {
                // The other providers, beyond the rows shown: the settings' list.
                let add = Button::new("add-connector", s::provider_others()).on_click(cx.listener(
                    |this, _, window, cx| {
                        if let Some(f) = &this.on_settings {
                            f(window, cx);
                        }
                    },
                ));
                // Kept clear of the notice (`crate::clear`).
                d.child(
                    div()
                        .relative()
                        .pt(space::S3)
                        .child(if found_ready {
                            add.ghost()
                        } else {
                            add.primary()
                        })
                        .child(crate::clear::keep_clear(false)),
                )
            })
            .into_any_element()
    }
}
