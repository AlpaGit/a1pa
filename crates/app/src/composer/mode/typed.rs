//! Type-ahead in the mode's and the agent's menus, as in every menu (`alpaa_ui::typed_to`): a
//! letter typed takes the highlight to the next row that begins with it.

use gpui::{Context, KeyDownEvent};

use super::{Choice, Composer};
use crate::strings as s;

/// The words a row begins with (the mode in its "as in settings" row comes after them).
fn first_words(choice: Choice) -> &'static str {
    match choice {
        Choice::Mode(m) => s::mode_label(m),
        Choice::Settings => s::mode_as_settings(),
        Choice::Review => alpaa_engine::skills::said::review_title(),
        Choice::AutoDecisions => alpaa_engine::questions::said::decisions_auto(),
        Choice::Subagents => alpaa_engine::subchats::limits::said::settings(),
        Choice::Python(on) => alpaa_engine::python::said::action(on),
    }
}

impl Composer {
    /// A key down in the open menu: a letter goes to the next row that begins with it.
    pub(super) fn mode_typed(&mut self, ev: &KeyDownEvent, cx: &mut Context<Self>) {
        let Some(typed) = alpaa_ui::typed_letter(&ev.keystroke) else {
            return;
        };
        cx.stop_propagation();
        // Allocated: the menu's rows, a handful, once per letter typed (and read once).
        let choices = self.mode_choices(cx);
        let from = self.mode_menu.open.as_ref().map(|o| o.sel);
        let n = choices.len();
        let to = alpaa_ui::typed_to(n, from, typed, |k| choices.get(k).copied().map(first_words));
        if let Some(k) = to {
            self.move_mode_sel(n, |_, _| k, cx);
        }
    }
}
