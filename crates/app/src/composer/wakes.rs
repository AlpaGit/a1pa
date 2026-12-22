//! Over the composer, the conversation's wake-ups (`alpaa_engine::wake`): one quiet line each,
//! its name, cadence and end, whether it is paused, waits for the turn or came late, its pause
//! or resume, and "Stop" (the notice can bring it back). Nothing while it has none.

use alpaa_engine::wake::said;
use alpaa_ui::{ActiveTheme, Icon, IconName, IconSize, OneLine, StyledExt, TextSize, size, space};
use gpui::{AnyElement, Context, IntoElement, ParentElement, SharedString, Styled, div};

use super::Composer;
use crate::model::Change;

impl Composer {
    pub(super) fn render_wakes(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let model = self.model.read(cx);
        let id = self.draft_of.as_deref()?;
        let wakes = &model.meta(id)?.wakes;
        if wakes.is_empty() {
            return None;
        }
        let theme = cx.theme().clone();
        let mut col = div()
            .w_full()
            .flex()
            .flex_col()
            // On the folder chip's and the track's edge.
            .px(space::S1);
        for w in wakes {
            let line = said::line(w, said::moment);
            // Owned: the clicks name the wake-up they act on, past the model's borrow.
            let (conv, name) = (id.to_string(), w.name.clone());
            let (pause_conv, pause_name, paused) = (id.to_string(), w.name.clone(), w.paused);
            // Allocated: the buttons' ids, once per line drawn.
            let stop = SharedString::from(format!("wake-stop-{}", w.name));
            let pause = SharedString::from(format!("wake-pause-{}", w.name));
            let (pause_icon, pause_label) = match paused {
                true => (IconName::Play, said::wake_resume()),
                false => (IconName::Pause, said::wake_pause()),
            };
            col = col.child(
                div()
                    .flex()
                    .items_center()
                    .gap(space::S2)
                    .min_h(size::CONTROL_SM)
                    .pl(space::S2)
                    .child(
                        Icon::new(IconName::Bell)
                            .size(IconSize::Sm)
                            .color(theme.text_faint),
                    )
                    .child(
                        // Flex: a line in a block is laid out at no width (`OneLine`).
                        div()
                            .flex()
                            .flex_1()
                            .min_w_0()
                            .text_scale(TextSize::Sm)
                            // Paused, it reads as asleep.
                            .text_color(match paused {
                                true => theme.text_faint,
                                false => theme.text_muted,
                            })
                            .child(OneLine::new(line)),
                    )
                    .child(
                        alpaa_ui::IconButton::new(pause, pause_icon, pause_label).on_click(
                            cx.listener(move |this, _, _, cx| {
                                let engine = &this.model.read(cx).engine;
                                engine.pause_wake(&pause_conv, &pause_name, !paused);
                            }),
                        ),
                    )
                    .child(
                        // Quiet, never read as the composer's own Stop.
                        alpaa_ui::IconButton::new(stop, IconName::X, said::wake_stop_entry_plain())
                            .on_click(cx.listener(move |this, _, _, cx| {
                                // Copied: the click may come more than once.
                                let (id, name) = (conv.clone(), name.clone());
                                this.model
                                    .update(cx, |_, cx| cx.emit(Change::StopWake { id, name }));
                            })),
                    ),
            );
        }
        Some(col.into_any_element())
    }
}
