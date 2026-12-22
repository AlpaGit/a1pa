//! The wake-ups of every conversation, in their own card under the scheduled tasks: a row each,
//! its name, then its cadence, state, next time and conversation in one line; the row opens its
//! conversation, and its actions (open it, pause or resume, stop with Undo) show on hover and on
//! the keyboard's focus. With none, one row says what they are.

use alpaa_engine::wake::{self, said};
use alpaa_ui::{ActiveTheme, IconButton, IconName, OneLine, StyledExt, TextSize, size, space};
use gpui::{
    AnyElement, Context, Div, InteractiveElement, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, div,
};

use crate::model::Change;
use crate::settings::{Settings, SettingsEvent, rows};
use crate::strings as s;

impl Settings {
    /// The wake-ups' card: a row each, those that run first, the soonest first, then those
    /// paused; with none, one row that says what they are.
    pub(in crate::settings) fn render_wakes(&self, cx: &mut Context<Self>) -> Div {
        let model = self.model.read(cx);
        // Owned: what each row draws and its handlers name, taken while the model is read (the
        // handlers are made past its borrow); a few rows, once per frame.
        let shown: Vec<(String, String, bool, String)> = wake::all(&model.list)
            .into_iter()
            .map(|(m, w)| {
                let title = match m.title.is_empty() {
                    true => s::untitled(),
                    false => m.title.as_str(),
                };
                let line = said::listed(w, said::moment, title);
                (m.id.clone(), w.name.clone(), w.paused, line)
            })
            .collect();
        if shown.is_empty() {
            let row = rows::row(said::wakes_none(), Some(said::wakes_empty()), div(), cx);
            // Allocated: the card's one row, once per frame.
            return rows::card(Some(said::wakes_title()), vec![row.into_any_element()], cx);
        }
        let text = cx.theme().text;
        // Allocated: a row per wake-up, once per frame.
        let mut parts: Vec<AnyElement> = Vec::with_capacity(shown.len());
        for (conv, name, paused, line) in shown {
            // Allocated: the ids of its group and its controls, once per drawing.
            let group = SharedString::from(format!("wake-{conv}-{name}"));
            let id_of = |what: &str| SharedString::from(format!("wake-{what}-{conv}-{name}"));
            // Owned: each handler names the wake-up it acts on.
            let (open_id, row_id) = (conv.clone(), conv.clone());
            let (pause_id, pause_name) = (conv.clone(), name.clone());
            let (stop_id, stop_name) = (conv.clone(), name.clone());
            let open = IconButton::new(
                id_of("open"),
                IconName::MessageSquare,
                said::wake_open_chat(),
            )
            .reveal_on_hover(group.clone())
            .on_click(cx.listener(move |_, _, _, cx| {
                // The row's own click opens it too: once.
                cx.stop_propagation();
                // Cloned: each click hands the event its own id.
                cx.emit(SettingsEvent::Open(open_id.clone()));
            }));
            let (pause_icon, pause_label) = match paused {
                true => (IconName::Play, said::wake_resume()),
                false => (IconName::Pause, said::wake_pause()),
            };
            let pause = IconButton::new(id_of("pause"), pause_icon, pause_label)
                .reveal_on_hover(group.clone())
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    let engine = &this.model.read(cx).engine;
                    engine.pause_wake(&pause_id, &pause_name, !paused);
                }));
            let stop = IconButton::new(
                id_of("stop"),
                IconName::Trash,
                said::wake_stop_entry_plain(),
            )
            .reveal_on_hover(group.clone())
            .on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                // Copied: the click may come more than once.
                let (id, name) = (stop_id.clone(), stop_name.clone());
                // The workspace stops it, with its Undo.
                this.model
                    .update(cx, |_, cx| cx.emit(Change::StopWake { id, name }));
            }));
            let row = div()
                .id(group.clone())
                .group(group)
                .w_full()
                .px(space::S4)
                .py(space::S3)
                .flex()
                .flex_col()
                .gap(space::S1)
                .cursor_pointer()
                .on_click(cx.listener(move |_, _, _, cx| {
                    // Cloned: each click hands the event its own id.
                    cx.emit(SettingsEvent::Open(row_id.clone()));
                }))
                .child(
                    div()
                        .w_full()
                        .min_h(size::CONTROL_SM)
                        .flex()
                        .items_center()
                        .gap(space::S1)
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .text_scale(TextSize::Md)
                                .text_color(text)
                                .child(OneLine::new(name)),
                        )
                        .child(open)
                        .child(pause)
                        .child(stop),
                )
                .child(rows::hint_line(line.into(), cx));
            parts.push(row.into_any_element());
        }
        rows::card(Some(said::wakes_title()), parts, cx)
    }
}
