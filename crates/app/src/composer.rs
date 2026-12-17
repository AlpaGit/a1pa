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
//! - `mention`: `@` and another conversation, its short excerpt joined.
//! - `mode`: the coding agent's mode, picked beside the model where it has an effect.
//! - `panel`: the model's panel (speed, defaults, effort); `picker`, the model list it opens,
//!   with `pick_list` and `pick_rows`; `speed`, the speed; `step`, the next model.
//! - `primary`: the one main button, in its one place.
//! - `queue`: the messages waiting for the turn to end, above the field.
//! - `render`: the composer drawn, top to bottom, with the keys it takes.
//! - `stash`: drafts put aside (Cmd/Ctrl+S), taken back from the field or the palette.
//! - `status`: the line reserved under the composer; `send`, Enter and Cmd/Ctrl+Enter.

mod adds;
mod also;
mod clipboard;
mod command;
mod dictate;
mod draft;
mod edit;
mod effort;
mod favorites;
mod files;
mod floats;
mod folds;
mod goal;
mod goto;
mod held;
mod jobs;
mod lineage;
mod mention;
mod mode;
mod pane;
mod panel;
mod pick_accounts;
mod pick_keys;
mod pick_list;
mod pick_presets;
mod pick_rows;
mod pick_view;
mod picker;
mod plan;
mod primary;
mod profile;
mod queue;
mod quote;
mod recall;
mod recent;
mod render;
mod room;
mod rotation;
mod send;
mod slash;
mod speed;
mod stash;
mod status;
mod step;
mod subagents;
mod wakes;

pub use adds::{FOLDER_KEYS, PLUS_KEYS};
pub(crate) use adds::{children_of, state_of};
pub use dictate::DICTATE_KEYS;
pub use draft::{drafted, flush_drafts};
pub use edit::LeftEdit;
pub use effort::EFFORT_KEYS;
pub use goto::{GOTO_COPY_KEYS, GOTO_EDIT_KEYS};
pub use mode::MODE_KEYS;
pub use panel::MODEL_KEYS;
pub use quote::quoted;
pub use recent::{NEXT_MODEL_KEYS, PREVIOUS_MODEL_KEYS};
pub use speed::{SPEED_KEYS, speed_icon};
pub use stash::{StashNews, stash_key};
pub use step::{STEP_BACK_MODEL_KEYS, STEP_MODEL_KEYS, STEP_MODEL_KEYS_AZERTY};

use std::collections::HashMap;
use std::time::Instant;

use alpaa_ui::{TextArea, TextAreaEvent};
use gpui::{
    App, AppContext, Context, Entity, FocusHandle, Focusable, ScrollHandle, Subscription, Task,
    Window,
};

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
    /// The line highlighted in the list, by its place among those it goes through.
    picker_sel: usize,
    /// The account whose models the list shows, chosen in its first step (None: the accounts,
    /// or every model while words are typed).
    picker_account: Option<String>,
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
    /// The field's hint is a room's (`follow_hint`).
    hint_of_room: bool,
    /// Each conversation's draft, handed to the engine a moment after its last keystroke: one
    /// wait per conversation, so typing in another never cancels it.
    draft_saves: HashMap<String, Task<()>>,
    /// Text given back to the draft while the user was typing (AGENTS.md §3, "Focus"): it
    /// lands in the field, before what they wrote, once they pause. The draft holds it meanwhile.
    held_back: Option<String>,
    _held_until_pause: Option<Task<()>>,
    /// The list of the drafts put aside, while it is open.
    stash_menu: Option<stash::StashMenu>,
    /// The history of the messages sent and the texts cleared, while it is open (`recall`).
    recall: Option<recall::RecallMenu>,
    /// The list of the conversation's messages to go to, while it is open (`goto`).
    goto: Option<goto::GotoMenu>,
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
    subagent_limits: Option<subagents::Open>,
    subagent_counts: crate::subagent_limits::Counts,
    /// The "+" menu, the folder chip's menu, another conversation's picker (`adds`).
    adds: adds::Adds,
    /// Going round the conversation's recent models (`recent`).
    recent_models: alpaa_engine::recent::Cycle,
    /// The other models the next message goes to (`also`).
    also: also::Also,
    pub on_branch: BranchHook,
    /// Tells the window a message was gone to, for its thread to mark the words found.
    pub on_goto: goto::GotoHook,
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
                    if let Change::Thread(id) = change {
                        let relevant = {
                            let model = this.model.read(cx);
                            let mine = model.pane_conv(this.pane).map(String::as_str);
                            mine == Some(id.as_str())
                                || mine.is_some_and(|cur| {
                                    let cur_top = model.top_of(cur).unwrap_or(cur);
                                    let cur_root = model.root_of(cur_top).unwrap_or(cur_top);
                                    model
                                        .top_of(id)
                                        .is_some_and(|t| model.root_of(t).unwrap_or(t) == cur_root)
                                })
                        };
                        if relevant {
                            this.follow_conversation(cx);
                            this.jobs_changed(id, cx);
                            cx.notify();
                        }
                        return;
                    }
                    if matches!(change, Change::List | Change::Panes) {
                        this.follow_conversation(cx);
                    }
                    if matches!(change, Change::Connectors) {
                        this.account_gone(cx);
                    }
                    if let Change::Files(id) = change {
                        this.files_changed(id, window, cx);
                    }
                    if let Change::ShowJobOutput { id, job } = change {
                        this.show_job_output(id, job, cx);
                    }
                    if let Change::Draft(id) = change {
                        this.draft_came_back(id, cx);
                    }
                    if !matches!(change, Change::Stream(_) | Change::Git(_) | Change::Split) {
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
            picker_account: None,
            picker_favorites: None,
            picker_closed_at: None,
            picker_filter,
            picker_scroll: ScrollHandle::new(),
            card_top: Default::default(),
            editing: None,
            edit_saves: HashMap::new(),
            draft_of: None,
            hint_of_room: false,
            draft_saves: HashMap::new(),
            held_back: None,
            _held_until_pause: None,
            stash_menu: None,
            recall: None,
            goto: None,
            jobs: Default::default(),
            rotation_menu: None,
            room_menu: None,
            room_width: Default::default(),
            inverted: false,
            mode_menu: Default::default(),
            subagent_limits: None,
            subagent_counts: Default::default(),
            adds: Default::default(),
            recent_models: Default::default(),
            also: Default::default(),
            on_branch: None,
            on_goto: None,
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
        // The user writes: the drafts' list goes, and Enter is theirs again; a field they emptied
        // gives what it held to the history.
        if matches!(ev, TextAreaEvent::Changed) {
            self.close_stash(cx);
            self.kept_if_cleared(cx);
            self.slash_typed(cx);
            self.mention_typed(cx);
            self.forget_unfolded(cx);
        }
        match ev {
            TextAreaEvent::Submit => self.send(window, cx),
            TextAreaEvent::Cancel => self.cancel(cx),
            // The last message queued comes back first, else the last one sent is edited.
            TextAreaEvent::EditLast => match self.last_queued(cx) {
                Some(q) => self.unqueue(q, window, cx),
                None => self.edit_last(window, cx),
            },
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
