//! The line reserved under the composer: what the field is doing (an edit, the memory settling,
//! what Enter allows, files being joined), else why the last call ran slower than the speed the
//! conversation asks for, else the machine's memory almost full (a click opens the agents'
//! processes), else the hint of the drafts put aside, else, in a window too narrow for
//! the folder chip, the hard cutover's reminder. What shows there never moves anything.

use alpaa_ui::{ActiveTheme, OneLine, StyledExt, TextSize, size, space};
use gpui::{
    App, Context, Div, InteractiveElement, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, Window, div, prelude::FluentBuilder,
};

use super::Composer;
use crate::strings as s;

/// Bytes from which the status line's words also show whole on hover: a line that long may be
/// cut at the column's width.
const TIP_FROM: usize = 64;

impl Composer {
    /// A line that starts with `!`: where Enter runs it (`alpaa_engine::bang`); none in a room,
    /// which runs nothing, nor with files joined (the line goes as a message).
    pub(super) fn command_hint(&self, cx: &App) -> Option<String> {
        let text = self.input.read(cx).text();
        if !text.trim_start().starts_with('!') {
            return None;
        }
        let meta = self
            .draft_of
            .as_deref()
            .and_then(|id| self.model.read(cx).meta(id));
        if meta.is_some_and(|m| m.room.is_some()) {
            return None;
        }
        let files = meta.is_some_and(|m| !m.files.is_empty());
        let folder = meta.and_then(|m| m.folders.first()).map(|f| f.as_path());
        alpaa_engine::bang::hint(text, files, folder)
    }

    /// The status line, under the composer's card.
    pub(super) fn status_line(
        &self,
        empty: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        // One color, copied out of the theme: no copy of the theme itself.
        let faint = cx.theme().text_faint;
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
        // The machine's memory almost full, said last: a click opens the agents' processes.
        let mut opens_page = false;
        // A sync's line that asks something of the user: a click opens the git panel, where its
        // actions are.
        let mut opens_git = false;
        // Shared: a fixed text is borrowed as it is; only the line of a slower turn is made.
        // Dictation first while the user speaks, or the words are written; its notes after what
        // the conversation itself says.
        let status: SharedString = if let Some(dictation) = self.dictation_status(cx) {
            dictation
        } else if self.editing.is_some() {
            s::editing().into()
        } else if let Some(hint) = self.command_hint(cx) {
            hint.into()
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
        } else if let Some(line) = model.copy_preparing(self.draft_of.as_deref()) {
            line.into()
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
        } else if let Some(line) = self
            .draft_of
            .as_deref()
            .and_then(|id| model.copy_said.get(id))
        {
            // Copied: as above.
            line.clone().into()
        } else if let Some((line, asks)) = self
            .draft_of
            .as_deref()
            .and_then(|id| model.sync_said.get(id))
        {
            opens_git = *asks;
            // Copied: as above.
            line.clone().into()
        } else if let Some(also) = self.also_status(cx) {
            also.into()
        } else if let Some(slower) = slower {
            slower.into()
        } else if let Some(line) = alpaa_engine::machine::said::pressed_line(model.load) {
            opens_page = true;
            line.into()
        } else {
            SharedString::default()
        };
        // Too narrow a window for the folder chip: the hard cutover's reminder, last of all.
        let reminder = self.cutover_reminder(window, cx);
        let meter = self.level_meter(cx);
        div()
            .w_full()
            .max_w(size::READING_WIDTH)
            .h(size::STATUS_LINE)
            .pt(space::S1)
            .px(space::S4)
            .text_scale(TextSize::Xs)
            .text_color(faint)
            .when(status.is_empty(), |d| {
                let hint = self.stash_hint(window, cx).or_else(|| {
                    // Whole on hover, whatever the width cuts of it (a fixed, short text).
                    reminder.map(|r| {
                        div()
                            .id("composer-reminder")
                            .tooltip(alpaa_ui::Tooltip::text(r))
                            .child(OneLine::new(r))
                            .into_any_element()
                    })
                });
                d.children(hint)
            })
            .when(!status.is_empty(), |d| {
                // A long line (a copy's setup that failed, git's or a forge's words) may be cut at
                // the column's width: it reads whole on hover.
                // Shared: the tooltip keeps the same text the line draws.
                let whole = (status.len() > TIP_FROM).then(|| status.clone());
                // One tooltip at most (GPUI takes one an element): the page a click opens, else
                // the long line whole, else the git panel a click opens.
                let tip: Option<SharedString> = if opens_page {
                    Some(alpaa_engine::machine::said::title().into())
                } else if opens_git {
                    // Where a click goes: the panel then says the line whole.
                    Some(s::does_git_panel().into())
                } else {
                    whole
                };
                d.flex()
                    .items_center()
                    .gap(space::S2)
                    .children(meter)
                    .child(
                        div()
                            .id("composer-status")
                            .flex_1()
                            .min_w_0()
                            .when_some(tip, |d, tip| d.tooltip(alpaa_ui::Tooltip::text(tip)))
                            .when(opens_git, |d| {
                                d.cursor_pointer().on_click(|_, window, cx| {
                                    window.dispatch_action(Box::new(crate::actions::OpenGit), cx)
                                })
                            })
                            .when(opens_page, |d| {
                                d.cursor_pointer().on_click(|_, window, cx| {
                                    window
                                        .dispatch_action(Box::new(crate::actions::OpenMachine), cx)
                                })
                            })
                            .child(OneLine::new(status)),
                    )
            })
    }
}
