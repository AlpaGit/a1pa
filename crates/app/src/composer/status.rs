//! The line reserved under the composer: what the field is doing (an edit, the memory settling,
//! what Enter allows, files being joined), else why the last call ran slower than the speed the
//! conversation asks for, else the hint of the drafts put aside. What shows there never moves
//! anything.

use alpaa_ui::{ActiveTheme, OneLine, StyledExt, TextSize, size, space};
use gpui::{
    Context, Div, ParentElement, SharedString, Styled, Window, div, prelude::FluentBuilder,
};

use super::Composer;
use crate::strings as s;

impl Composer {
    /// The status line, under the composer's card.
    pub(super) fn status_line(
        &self,
        empty: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let theme = cx.theme().clone();
        let model = self.model.read(cx);
        let settling = model
            .thread_of(self.draft_of.as_deref())
            .is_some_and(|t| matches!(t.turn, Some(alpaa_engine::TurnState::Settling)));
        // The last call ran slower than the speed the conversation still asks for: why.
        let asked = self.current_pick(cx).and_then(|p| p.speed);
        let slower = model
            .thread_of(self.draft_of.as_deref())
            .and_then(|t| t.slower.as_ref())
            .filter(|(speed, _)| asked.as_ref() == Some(speed))
            .map(|(speed, why)| alpaa_engine::speed::ran_slower(speed, why.as_deref()));
        // Shared: a fixed text is borrowed as it is; only the line of a slower turn is made.
        // Dictation first while the user speaks, or the words are written; its notes after what
        // the conversation itself says.
        let status: SharedString = if let Some(dictation) = self.dictation_status(cx) {
            dictation
        } else if self.editing.is_some() {
            s::editing().into()
        } else if settling {
            s::memory_settling().into()
        } else if empty
            && model
                .asks_of(self.draft_of.as_deref())
                .and_then(|a| a.on_enter(false))
                .is_some()
        {
            s::enter_allows().into()
        } else if let Some(note) = self.dictation_note(cx) {
            note
        } else if let Some(files) = self.files_status(model) {
            files.into()
        } else if let Some(editor) = self.editor_status(model) {
            editor
        } else if let Some(context) = self.context_status(model) {
            context.into()
        } else if let Some((_, line)) = model
            .optimize_said
            .as_ref()
            .filter(|(of, _)| Some(of.as_str()) == self.draft_of.as_deref())
            .or(model
                .forge_said
                .as_ref()
                .filter(|(of, _)| Some(of.as_str()) == self.draft_of.as_deref()))
        {
            // Copied: the line is drawn past the model's borrow (a short line).
            line.clone().into()
        } else if let Some(also) = self.also_status(cx) {
            also.into()
        } else {
            slower.unwrap_or_default().into()
        };
        let meter = self.level_meter(cx);
        div()
            .w_full()
            .max_w(size::READING_WIDTH)
            .h(size::STATUS_LINE)
            .pt(space::S1)
            .px(space::S4)
            .text_scale(TextSize::Xs)
            .text_color(theme.text_faint)
            .when(status.is_empty(), |d| {
                d.children(self.stash_hint(window, cx))
            })
            .when(!status.is_empty(), |d| {
                d.flex()
                    .items_center()
                    .gap(space::S2)
                    .children(meter)
                    .child(div().flex_1().min_w_0().child(OneLine::new(status)))
            })
    }
}
