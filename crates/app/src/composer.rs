//! The composer: where the user writes, picks the model and account, sends or stops
//! (AGENTS.md §3: Enter sends, Shift+Enter a new line, Escape stops, Up edits the last message;
//! one can always write and send; what was typed is never lost).
//!
//! - `adds`: the "+" button and its menu, the folder chip over the field, another
//!   conversation's context.
//! - `also`: the other models the next message goes to (Shift+click in the model list).
//! - `dictate`: the microphone, what was said written in the field.
//! - `draft`: each conversation's draft, and what comes back to it.
//! - `effort`: the reasoning effort of the model shown, always a real level, after its name.
//! - `favorites`: favorite and hidden models, from the open picker.
//! - `files`: the files joined to the draft (pasted, dropped, picked), above the field.
//! - `floats`: what floats over the card (lists, panel, menus), never over the field.
//! - `mention`: `@` and another conversation, its key points joined.
//! - `mode`: the coding agent's mode, picked beside the model where it has an effect.
//! - `panel`: the model's panel (speed, defaults, effort); `picker`, the model list it opens,
//!   with `pick_list`, `pick_rows` and `smart`; `speed`, the speed; `step`, the next model.
//! - `primary`: the one main button, in its one place.
//! - `queue`: the messages waiting for the turn to end, above the field.
//! - `stash`: drafts put aside (Cmd/Ctrl+S), taken back from the field or the palette.
//! - `status`: the line reserved under the composer; `send`, Enter and Cmd/Ctrl+Enter.

mod adds;
mod also;
mod clipboard;
mod dictate;
mod draft;
mod edit;
mod effort;
mod favorites;
mod files;
mod floats;
mod folds;
mod goal;
mod jobs;
mod lineage;
mod mention;
mod mode;
mod pane;
mod panel;
mod pick_list;
mod pick_presets;
mod pick_rows;
mod picker;
mod plan;
mod primary;
mod profile;
mod queue;
mod quote;
mod recent;
mod room;
mod rotation;
mod send;
mod slash;
mod smart;
mod speed;
mod stash;
mod status;
mod step;
mod wakes;

pub use adds::{FOLDER_KEYS, PLUS_KEYS};
pub(crate) use adds::{children_of, state_of};
pub use dictate::DICTATE_KEYS;
pub use draft::{drafted, flush_drafts};
pub use edit::LeftEdit;
pub use effort::EFFORT_KEYS;
pub use mode::MODE_KEYS;
pub use panel::MODEL_KEYS;
pub use quote::quoted;
pub use recent::{NEXT_MODEL_KEYS, PREVIOUS_MODEL_KEYS};
pub use speed::{SPEED_KEYS, speed_icon};
pub use stash::{StashNews, stash_key};
pub use step::{STEP_BACK_MODEL_KEYS, STEP_MODEL_KEYS, STEP_MODEL_KEYS_AZERTY};

use std::collections::HashMap;
use std::time::Instant;

use alpaa_ui::{ActiveTheme, Button, TextArea, TextAreaEvent, radius, size, space};
use gpui::{
    App, AppContext, Context, Entity, FocusHandle, Focusable, InteractiveElement, IntoElement,
    ParentElement, Render, ScrollHandle, Styled, Subscription, Task, Window, div,
    prelude::FluentBuilder,
};

use crate::actions::{EditLastMessage, EditQueued, SendNow, SendQueuedNow, StashDraft};
use crate::hooks::{BranchHook, Hook};
use crate::model::{Change, Model};
use crate::strings as s;

pub struct Composer {
    model: Entity<Model>,
    /// The pane it is the composer of (`Model::panes`): its conversation's draft is the field's.
    pane: u64,
    input: Entity<TextArea>,
    /// The model's panel, while it is open (`panel`).
    panel: Option<panel::ModelPanel>,
    /// The model list is open (over the panel, when that is open too).
    picker_open: bool,
    /// The goal's line is opened in place (`goal`).
    goal_open: Option<String>,
    /// The goal's line, a stop of Tab: Enter or Space opens it in place.
    goal_focus: FocusHandle,
    /// The model highlighted in the list, by its place among all its models.
    picker_sel: usize,
    /// The stars as the list opened: its order holds while it is open.
    picker_favorites: Option<Vec<String>>,
    /// When a click outside closed the panel or the list: the click on its own button that
    /// follows must not open it again.
    picker_closed_at: Option<Instant>,
    /// The list's filter (it has the keys while the list is open), and its scroll.
    picker_filter: Entity<TextArea>,
    picker_scroll: ScrollHandle,
    /// Where the card's top was last drawn: what floats above grows up to it, never over the
    /// field.
    card_top: picker::CardTop,
    /// The message being edited: its first id (a branch is made on send), and the draft that
    /// was in the field before, which comes back after.
    editing: Option<(u64, String)>,
    /// Each conversation's edit, handed to the engine a moment after its last keystroke.
    edit_saves: HashMap<String, Task<()>>,
    /// The conversation whose draft the field holds.
    draft_of: Option<String>,
    /// Each conversation's draft, handed to the engine a moment after its last keystroke: one
    /// wait per conversation, so typing in another never cancels it.
    draft_saves: HashMap<String, Task<()>>,
    /// Text given back to the draft while the user was typing (AGENTS.md §3, "Focus"): it
    /// lands in the field, before what they wrote, once they pause. The draft holds it meanwhile.
    held_back: Option<String>,
    _held_until_pause: Option<Task<()>>,
    /// The list of the drafts put aside, while it is open.
    stash_menu: Option<stash::StashMenu>,
    /// The background work's lines: the one shown open, its output (`jobs`).
    jobs: jobs::JobsView,
    /// A connector head's menu in the model list, while it is open (`rotation`).
    rotation_menu: Option<alpaa_ui::PointerMenu>,
    /// A room member's menu, while it is open (`room`).
    room_menu: Option<alpaa_ui::PointerMenu>,
    /// The width the members' row of a room was painted at (`room`).
    room_width: room::Width,
    /// Cmd/Ctrl is held: the main button shows what Cmd/Ctrl+Enter does (`set_inverted`).
    inverted: bool,
    /// The coding agent's mode menu, while it is open (`mode`).
    mode_menu: mode::ModeMenu,
    /// The "+" menu, the folder chip's menu, another conversation's picker (`adds`).
    adds: adds::Adds,
    /// Going round the conversation's recent models (`recent`).
    recent_models: alpaa_engine::recent::Cycle,
    /// The other models the next message goes to (`also`).
    also: also::Also,
    pub on_branch: BranchHook,
    pub on_settings: Hook,
    /// Tells the workspace what the stash did, for its notice.
    pub on_stash: stash::StashHook,
    /// Tells the workspace a model was hidden from the picker, for its notice.
    pub on_hidden: favorites::HiddenHook,
    /// Tells the workspace an edit was left, for its notice.
    pub on_edit_left: edit::EditLeftHook,
    /// Runs one of a1pa's `/` commands (`slash`).
    pub on_slash: slash::SlashHook,
    /// The `/` commands' list (`slash`).
    slash: slash::SlashState,
    /// The `@` list (`mention`).
    mention: mention::MentionState,
    /// Tells the workspace a file left the draft, for its notice.
    pub on_file_removed: files::RemovedHook,
    /// The focus of each file chip shown, by file id (`files`).
    chip_focus: HashMap<String, FocusHandle>,
    /// A send made while files were still being added: its conversation, and whether it goes
    /// now; it goes once the last file is kept (`files::files_changed`).
    send_when_joined: Option<(String, bool)>,
    _subs: Vec<Subscription>,
}

impl Composer {
    pub fn new(
        model: Entity<Model>,
        pane: u64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let input = cx.new(|cx| {
            TextArea::new(window, cx)
                .placeholder_fn(s::composer_placeholder)
                .max_lines(12)
                .submit_on_enter(true)
                // A pasted picture joins the draft (`Paste` caught below).
                .rich_paste(true)
                // Its Markdown drawn as it is typed (bold, code, headings, lists).
                .markdown(true)
                // Its card's width is capped in a column: measured at the width it shows.
                .fit_painted_width()
        });
        let (picker_filter, filter_sub) = pick_list::filter_field(window, cx);
        let dictating = model.read(cx).dictating.clone();
        let subs = vec![
            filter_sub,
            // What was said in this pane comes into its field; the microphone's states redraw it.
            cx.subscribe_in(
                &dictating,
                window,
                |this: &mut Composer, _, ev: &crate::dictation::Dictated, window, cx| match ev {
                    crate::dictation::Dictated::Text { pane, text, send } if *pane == this.pane => {
                        this.write_heard(text, window, cx);
                        if *send {
                            this.send_field(window, cx);
                        }
                    }
                    _ => {}
                },
            ),
            cx.observe(&dictating, |_, _, cx| cx.notify()),
            // A pane closed while it listens: the microphone stops.
            cx.on_release(|this: &mut Composer, cx| {
                let pane = this.pane;
                // A handle of the window's dictation, updated once the model's borrow ends.
                let dictating = this.model.read(cx).dictating.clone();
                dictating.update(cx, |d, cx| d.pane_gone(pane, cx));
            }),
            cx.subscribe_in(
                &input,
                window,
                |this: &mut Composer, _, ev: &TextAreaEvent, window, cx| {
                    this.on_input(ev, window, cx)
                },
            ),
            cx.subscribe_in(
                &model,
                window,
                |this: &mut Composer, _, change: &Change, window, cx| {
                    if matches!(change, Change::List | Change::Thread(_) | Change::Panes) {
                        this.follow_conversation(cx);
                    }
                    if let Change::Files(id) = change {
                        this.files_changed(id, window, cx);
                    }
                    if let Change::Thread(id) = change {
                        this.jobs_changed(id, cx);
                    }
                    if let Change::ShowJobOutput { id, job } = change {
                        this.show_job_output(id, job, cx);
                    }
                    if let Change::Draft(id) = change {
                        this.draft_came_back(id, cx);
                    }
                    if !matches!(
                        change,
                        Change::Stream(_)
                            | Change::Memory(_)
                            | Change::Context(_)
                            | Change::Git(_)
                            | Change::Split
                    ) {
                        // Files and pictures too: the chips above the field follow.
                        cx.notify();
                    }
                },
            ),
        ];
        // The edits a quit or a crash interrupted wait with their conversations, taken in once
        // for all the panes.
        model.update(cx, |m, cx| {
            if !std::mem::replace(&mut m.edits_kept, true) {
                m.edits_aside = edit::kept(m, cx);
            }
        });
        let mut this = Composer {
            model,
            pane,
            input,
            panel: None,
            picker_open: false,
            goal_open: None,
            goal_focus: cx.focus_handle().tab_stop(true),
            picker_sel: 0,
            picker_favorites: None,
            picker_closed_at: None,
            picker_filter,
            picker_scroll: ScrollHandle::new(),
            card_top: Default::default(),
            editing: None,
            edit_saves: HashMap::new(),
            draft_of: None,
            draft_saves: HashMap::new(),
            held_back: None,
            _held_until_pause: None,
            stash_menu: None,
            jobs: Default::default(),
            rotation_menu: None,
            room_menu: None,
            room_width: Default::default(),
            inverted: false,
            mode_menu: Default::default(),
            adds: Default::default(),
            recent_models: Default::default(),
            also: Default::default(),
            on_branch: None,
            on_settings: None,
            on_stash: None,
            on_hidden: None,
            on_edit_left: None,
            on_slash: None,
            slash: Default::default(),
            mention: Default::default(),
            on_file_removed: None,
            chip_focus: HashMap::new(),
            send_when_joined: None,
            _subs: subs,
        };
        this.follow_conversation(cx);
        this
    }

    pub fn focus(&self, window: &mut Window, cx: &App) {
        self.input.read(cx).focus(window);
    }

    /// Cmd/Ctrl held down or let go (the window tells): during a turn being written, the main
    /// button turns into "Send now" while it is held, and back.
    pub fn set_inverted(&mut self, held: bool, cx: &mut Context<Self>) {
        if self.inverted != held {
            self.inverted = held;
            cx.notify();
        }
    }

    /// The field: while the window itself has the focus, what the platform types goes there.
    pub fn field(&self) -> Entity<TextArea> {
        self.input.clone()
    }

    /// Text typed or pasted while no field had the focus: the field takes the focus and it.
    pub fn type_text(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.focus(window, cx);
        self.input.update(cx, |i, cx| i.insert(text, cx));
    }

    /// Escape: closes the model list or the drafts put aside, else leaves the edit, else stops
    /// the commit message being written or the conflicts being resolved, else the generation (the
    /// panel takes its own Escape).
    pub fn cancel(&mut self, cx: &mut Context<Self>) {
        // The `/` commands' list or the `@` list goes first: the field keeps its words.
        if !self.picker_open
            && self.stash_menu.is_none()
            && (self.hide_slash(cx) || self.hide_mention(cx))
        {
            return;
        }
        // Dictation listening here, or its offer: dropped first (an offer gives way to Stop).
        if !self.offer_yields_escape(cx) && self.cancel_dictation(cx) {
            return;
        }
        // Escape acts where it is pressed: this pane is the active one, its folder the git
        // panel's.
        self.act(cx, |_, _| {});
        let repo = self.model.read(cx).repo();
        let writing = repo.and_then(|r| r.draft.as_ref());
        let resolving = repo
            .and_then(|r| r.resolve.as_ref())
            .is_some_and(crate::model::resolving);
        if self.picker_open {
            self.close_picker(cx);
        } else if self.stash_menu.is_some() {
            self.close_stash(cx);
        } else if self.editing.is_some() {
            self.leave_edit(cx);
        } else if self.goal_open.take().is_some() {
            // The goal opened in place closes first: Escape never pauses it from there.
        } else if writing.is_some_and(crate::model::writing) {
            self.model.update(cx, |m, cx| m.stop_commit_message(cx));
        } else if resolving {
            self.model.update(cx, |m, cx| m.stop_resolving(cx));
        } else {
            self.model
                .update(cx, |m, cx| m.stop_in(self.draft_of.as_deref(), cx));
        }
        cx.notify();
    }

    fn on_input(&mut self, ev: &TextAreaEvent, window: &mut Window, cx: &mut Context<Self>) {
        // The user writes: the drafts' list goes, and Enter is theirs again.
        if matches!(ev, TextAreaEvent::Changed) {
            self.close_stash(cx);
            self.slash_typed(cx);
            self.mention_typed(cx);
            self.forget_unfolded(cx);
        }
        match ev {
            TextAreaEvent::Submit => self.send(window, cx),
            TextAreaEvent::Cancel => self.cancel(cx),
            TextAreaEvent::EditLast
                if !self
                    .model
                    .read(cx)
                    .queue_of(self.draft_of.as_deref())
                    .is_empty() =>
            {
                let last = self
                    .model
                    .read(cx)
                    .queue_of(self.draft_of.as_deref())
                    .last()
                    .map(|q| q.id);
                if let Some(q) = last {
                    self.unqueue(q, window, cx);
                }
            }
            TextAreaEvent::EditLast => self.edit_last(window, cx),
            // An edit in progress is not a draft: the draft is what waits aside.
            TextAreaEvent::Changed if self.editing.is_none() => self.save_draft(cx),
            TextAreaEvent::Changed => self.save_edit(cx),
            _ => {}
        }
    }

    /// Whether the shown conversation's draft has files joined, or on their way.
    fn has_files(&self, cx: &App) -> bool {
        self.draft_of.as_ref().is_some_and(|id| {
            let m = self.model.read(cx);
            !m.files(id).is_empty() || m.joining(id) > 0
        })
    }
}

impl Focusable for Composer {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.input.read(cx).focus_handle(cx)
    }
}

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
        let theme = cx.theme().clone();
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
            ) && !t.asks.take_message()
        });
        let has_connector = !model.connectors.is_empty();
        let empty = self.input.read(cx).is_empty() && !self.has_files(cx);
        let inverted = self.inverted;
        let label = self.picker_label(cx);
        let menu_open = self.panel.is_some() || self.picker_open;
        // The signature's stroke along its top, always (AGENTS.md §4, the user's choice); never
        // right under a failure the conversation shows, where a red would read as the error's.
        // With panes side by side, on the active one's only: it says where one types.
        let failing = model
            .thread_of(self.draft_of.as_deref())
            .is_some_and(|t| t.failure.is_some());
        let active = model.panes.len() < 2 || model.panes.active_key() == self.pane;
        let edge = (!failing && active)
            .then(|| alpaa_ui::signature_edge("composer-edge", radius::LG, &theme))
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
                let first = this
                    .model
                    .read(cx)
                    .queue_of(this.draft_of.as_deref())
                    .first()
                    .map(|q| q.id);
                if let Some(q) = first {
                    this.unqueue(q, window, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &SendQueuedNow, _, cx| {
                let first = this
                    .model
                    .read(cx)
                    .queue_of(this.draft_of.as_deref())
                    .first()
                    .map(|q| q.id);
                if let Some(q) = first {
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
                    .children(self.render_track(cx))
                    .children(self.render_goal(window, cx))
                    .children(self.render_plan(cx))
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
                    .bg(theme.bg_surface)
                    .relative()
                    // Files dragged over it: it lights up where they land.
                    .drag_over::<gpui::ExternalPaths>(|style, _, _, cx| {
                        style.bg(cx.theme().bg_active)
                    })
                    .children(edge)
                    .child(self.card_probe())
                    .children(self.card_floats(slash_list.or(mention_list), window, cx))
                    .children(self.render_files(window, cx))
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
                                    .children(self.render_mode_button(cx).filter(|_| !room)),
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
