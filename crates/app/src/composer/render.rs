//! The composer drawn: the lists over it, what waits above it (the room, the conversation that
//! started this one, its goal, its plan, the background work, the queue), the folder chip, the
//! card (its files, the field, the "+" button, the model's and the mode's, the microphone, the
//! main button), and the line reserved under it.

use alpaa_ui::{ActiveTheme, Button, radius, size, space};
use gpui::{
    Context, Focusable, InteractiveElement, IntoElement, ParentElement, Render, Styled, Window,
    div, prelude::FluentBuilder,
};

use super::{Composer, MODEL_KEYS, picker};
use crate::actions::{EditLastMessage, EditQueued, SendNow, SendQueuedNow, StashDraft};

impl Render for Composer {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // The `/` commands' list, while a command's word is typed in the focused field: drawn
        // above the card, and the field's keys drive it.
        self.slash.focused = self.focus_handle(cx).is_focused(window);
        let slash_list = self.render_slash(cx);
        // Or the `@` list, while the caret types after one: the same keys drive it.
        let mention_list = match &slash_list {
            Some(_) => None,
            None => self.render_mention(cx),
        };
        let listing = slash_list.is_some() || mention_list.is_some();
        // The card's color, copied (a few floats): the parts drawn below borrow `cx` mutably.
        let surface = cx.theme().bg_surface;
        let model = self.model.read(cx);
        let running = model
            .thread_of(self.draft_of.as_deref())
            .is_some_and(|t| t.running());
        // A turn being written (settling its memory first, or its call retrying on its own):
        // what is sent waits in the queue. Unless a card waits on the user: a message answers it,
        // and goes now (docs/CONNECTORS.md §6.3).
        let writing = model.thread_of(self.draft_of.as_deref()).is_some_and(|t| {
            matches!(
                t.turn,
                Some(
                    alpaa_engine::TurnState::Running
                        | alpaa_engine::TurnState::Settling
                        | alpaa_engine::TurnState::Waiting { in_call: true, .. }
                )
            ) && !t.asks.take_message(model.typed_at)
        });
        let has_connector = !model.connectors.is_empty();
        let empty = self.input.read(cx).is_empty() && !self.has_files(cx);
        let inverted = self.inverted;
        let mut label = self.picker_label(cx);
        // A narrow card (a narrow window with the list open): the model's name keeps the room,
        // its effort shows in its panel, and the mode's button goes (its keys and the palette
        // still open its menu, which floats over the field).
        let narrow = picker::narrow(self.card_top.get());
        if narrow {
            label.detail = None;
        }
        let menu_open = self.panel.is_some() || self.picker_open;
        // The signature's stroke along its top, always (AGENTS.md §4, the user's choice); never
        // right under a failure the conversation shows, where a red would read as the error's.
        // With panes side by side, on the active one's only: it says where one types.
        let failing = model
            .thread_of(self.draft_of.as_deref())
            .is_some_and(|t| t.failure.is_some());
        let active = model.panes.len() < 2 || model.panes.active_key() == self.pane;
        let edge = (!failing && active)
            .then(|| alpaa_ui::signature_edge("composer-edge", radius::LG, cx.theme()))
            .flatten();
        // A room: its members above, and no model, mode, folder nor goal (no turn runs there).
        let room = self.in_room(cx);
        div()
            .w_full()
            .flex()
            .flex_col()
            .items_center()
            .px(space::S6)
            .pb(space::S4)
            // One context, both names while the picker is open: a second `key_context` would
            // replace the first, and Cmd/Ctrl+Enter would no longer send now.
            .key_context(if self.stash_menu.is_some() {
                "Composer Picking Stashing"
            } else if self.picker_open {
                "Composer Picking"
            } else if listing {
                "Composer Slashing"
            } else {
                "Composer"
            })
            .on_action(cx.listener(|this, _: &SendNow, window, cx| this.send_now(window, cx)))
            .on_action(
                cx.listener(|this, _: &EditLastMessage, window, cx| this.edit_last(window, cx)),
            )
            .on_action(cx.listener(|this, _: &EditQueued, window, cx| {
                if let Some(q) = this.first_queued(cx) {
                    this.unqueue(q, window, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &SendQueuedNow, _, cx| {
                if let Some(q) = this.first_queued(cx) {
                    this.send_queued(q, cx);
                }
            }))
            // Instead of the field's own paste: an image or files on the clipboard are joined,
            // words go into the field (`paste`). Only the field's: the model list's filter, in
            // the card too, takes its own.
            .capture_action(cx.listener(
                |this, _: &alpaa_ui::text_area::keymap::Paste, window, cx| {
                    if !this.input.read(cx).focus_handle(cx).is_focused(window) {
                        return;
                    }
                    this.paste(window, cx);
                    cx.stop_propagation();
                },
            ))
            // And its plain paste: the clipboard read beside the UI thread, words only (`folds`).
            .capture_action(cx.listener(
                |this, _: &alpaa_ui::text_area::keymap::PastePlain, window, cx| {
                    if !this.input.read(cx).focus_handle(cx).is_focused(window) {
                        return;
                    }
                    this.paste_plain(window, cx);
                    cx.stop_propagation();
                },
            ))
            .on_action(cx.listener(|this, _: &StashDraft, window, cx| this.stash_key(window, cx)))
            .when(self.stash_menu.is_some(), |d| self.stash_keys(d, cx))
            .when(slash_list.is_some(), |d| self.slash_keys(d, cx))
            .when(mention_list.is_some(), |d| self.mention_keys(d, cx))
            // The conversation that started this one, then its goal, above what waits to go.
            .children(self.render_room(cx))
            .children(self.room_menu.as_ref().map(|m| m.render()))
            .when(!room, |d| {
                d.children(self.render_lineage(cx))
                    .children(self.render_fresh(cx))
                    .children(self.render_track(cx))
                    .children(self.render_goal(window, cx))
                    .children(self.render_plan(window, cx))
                    .children(self.render_held_copy(cx))
                    .children(self.render_wakes(cx))
                    .children(self.render_jobs(cx))
            })
            .children(self.render_queue(cx))
            // While the list is open, its filter's arrows and Enter drive it.
            .when(self.picker_open, |d| self.picker_keys(d, cx))
            // The folder the conversation works in, just above the field.
            .when(!room, |d| d.children(self.render_folder_chip(window, cx)))
            .child(
                div()
                    .w_full()
                    .max_w(size::READING_WIDTH)
                    .flex()
                    .flex_col()
                    .gap(space::S2)
                    .px(space::S4)
                    .pt(space::S3)
                    .pb(space::S2)
                    .rounded(radius::LG)
                    .bg(surface)
                    .relative()
                    // Files dragged over it: it lights up where they land.
                    .drag_over::<gpui::ExternalPaths>(|style, _, _, cx| {
                        style.bg(cx.theme().bg_active)
                    })
                    .children(edge)
                    .child(self.card_probe())
                    .children(self.card_floats(slash_list.or(mention_list), window, cx))
                    .children(self.render_files(window, cx))
                    // The field's entity handle (a count, not its text): the tree takes its own.
                    .child(self.input.clone())
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .min_w_0()
                                    .gap(space::S1)
                                    .children((!room).then(|| self.render_plus_button(cx)))
                                    .children((!room).then(|| {
                                        Button::new("model-picker", label.name)
                                            .ghost()
                                            .small()
                                            .detail(label.detail)
                                            .trail(label.speed)
                                            .menu(menu_open)
                                            // Open, the panel says it all: the tooltip would
                                            // cover it.
                                            .when(!menu_open, |b| {
                                                b.tooltip(label.words).shortcut(MODEL_KEYS)
                                            })
                                            // Its keys end where it ends: clear of the `+`'s.
                                            .hint_end(true)
                                            .disabled(!has_connector)
                                            .on_click(cx.listener(|this, _, window, cx| {
                                                this.open_picker(window, cx)
                                            }))
                                    }))
                                    .children(
                                        (!room && !narrow)
                                            .then(|| self.render_mode_button(cx))
                                            .flatten(),
                                    )
                                    .children(
                                        (!room).then(|| self.render_agent_button(cx)).flatten(),
                                    ),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(space::S1)
                                    .child(self.render_mic(cx))
                                    .child(self.main_button(running, writing, empty, inverted, cx)),
                            ),
                    ),
            )
            // A line reserved under the composer: what shows there never moves anything.
            .child(self.status_line(empty, window, cx))
    }
}
