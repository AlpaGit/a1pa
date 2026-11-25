//! Smart-Compact for the conversation shown, from the composer's menu (the model picker's
//! foot): one row that says its state, and flips it on a click (docs/MEMORY.md §9 bis). The
//! conversation's own choice wins over the setting; flipped back onto the setting's value, it
//! follows the settings again. The palette does the same from the keyboard.

use alpaa_engine::smart::Source;
use alpaa_ui::{Button, IconName};
use gpui::{AnyElement, Context, IntoElement, ParentElement, Styled, div};

use super::Composer;
use crate::strings as s;
use alpaa_ui::space;

impl Composer {
    /// The row, while a conversation is shown.
    pub(super) fn render_smart_row(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let model = self.model.read(cx);
        let id = self.draft_of.as_deref()?;
        let (on, source) = model.smart_of(id);
        let state = match source {
            Source::Own => s::smart_here_own(),
            Source::Settings => s::smart_here_settings(),
            Source::Model => s::smart_here_model(),
        };
        // Allocated: the row's label, filled in once per drawing while the menu is open (the
        // texts keep their holes for both languages).
        let state = state.replace("{state}", s::smart_word(on));
        let label = s::smart_here().replace("{state}", &state);
        Some(
            div()
                .px(space::S1)
                .child(
                    Button::new("picker-smart", label)
                        .ghost()
                        .small()
                        .icon(if on {
                            IconName::SquareCheck
                        } else {
                            IconName::Square
                        })
                        .full_width()
                        .tooltip(s::smart_compact_body())
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.act(cx, |m, cx| m.flip_smart(cx));
                            cx.notify();
                        })),
                )
                .into_any_element(),
        )
    }
}
