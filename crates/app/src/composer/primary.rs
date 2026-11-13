//! The composer's one main button (AGENTS.md §3): Send, Queue, Stop, Send now, and Write what
//! was said while dictating, in one place.

use alpaa_ui::{ButtonSize, ButtonVariant, IconButton, IconButtonShape, IconName};
use gpui::Context;

use super::Composer;
use crate::strings as s;

impl Composer {
    /// The one main button, in one place: Stop while a turn runs (or waits to ask again) and
    /// nothing is written, else what Enter does (send, queue behind the turn being written, or
    /// send an edit on a new branch). While a turn waits between calls (an outage, a usage
    /// limit), Enter sends: the message goes at once with what waited, and is tried at once.
    /// Escape still stops.
    /// `inverted`: Cmd/Ctrl is held, and what Cmd/Ctrl+Enter does shows in its place: during a
    /// turn being written, "Send now" instead of "Queue", its icon changed on the spot.
    pub(super) fn main_button(
        &self,
        running: bool,
        writing: bool,
        empty: bool,
        inverted: bool,
        cx: &mut Context<Self>,
    ) -> IconButton {
        // Dictating: what Enter does is write what was said (nothing is sent).
        if self.listening(cx) {
            return IconButton::new("send", IconName::Check, s::dictate_done())
                .shortcut("enter")
                .variant(ButtonVariant::Primary)
                .shape(IconButtonShape::Circle)
                .size(ButtonSize::Md)
                .on_click(cx.listener(|this, _, window, cx| this.send(window, cx)));
        }
        if running && empty {
            return IconButton::new("stop", IconName::Square, s::stop())
                .shortcut("escape")
                .variant(ButtonVariant::Secondary)
                .shape(IconButtonShape::Circle)
                .size(ButtonSize::Md)
                .on_click(cx.listener(|this, _, _, cx| {
                    this.model
                        .update(cx, |m, cx| m.stop_in(this.draft_of.as_deref(), cx))
                }));
        }
        // A card that takes no message yet: Cmd/Ctrl+Enter queues the message too, the button
        // says so (never "send now" for what will wait).
        let beside = {
            let model = self.model.read(cx);
            model
                .asks_of(self.draft_of.as_deref())
                .is_some_and(|a| a.waits_beside(model.typed_at))
        };
        if writing && inverted && self.editing.is_none() && !beside {
            return IconButton::new("send", IconName::ArrowUp, s::queue_send_now())
                .shortcut("secondary-enter")
                .variant(ButtonVariant::Primary)
                .shape(IconButtonShape::Circle)
                .size(ButtonSize::Md)
                .disabled(empty)
                .on_click(cx.listener(|this, _, window, cx| this.send_now(window, cx)));
        }
        // A card waiting on the user takes the message as its answer: the button says so.
        let model = self.model.read(cx);
        let answers = running
            && model
                .asks_of(self.draft_of.as_deref())
                .is_some_and(|a| a.take_message(model.typed_at));
        let command = self.command_hint(cx).is_some();
        let (icon, label) = if self.editing.is_some() {
            (IconName::ArrowUp, s::send_edit())
        } else if command {
            // A line that starts with `!` runs now, during a turn too (`alpaa_engine::bang`).
            (IconName::ArrowUp, alpaa_engine::bang::said::run())
        } else if writing {
            (IconName::ListPlus, s::queue())
        } else if answers {
            (IconName::ArrowUp, s::answer_by_message())
        } else {
            (IconName::ArrowUp, s::send())
        };
        IconButton::new("send", icon, label)
            .shortcut("enter")
            .variant(ButtonVariant::Primary)
            .shape(IconButtonShape::Circle)
            .size(ButtonSize::Md)
            .disabled(empty)
            .on_click(cx.listener(|this, _, window, cx| this.send(window, cx)))
    }
}
