//! A conversation's thread: messages, the reply being written, failures in place (AGENTS.md §3).
//!
//! A virtualized list that follows its end until the user moves up (the wheel, a key, the bar):
//! never on its own, and by the pixel (`wheel`). Sending follows the end of the conversation,
//! with no blank space added below the reply.
//! A conversation is found again where it was left. Nearing the top loads older messages, the
//! position held, from the wheel as from the keyboard: a conversation that never ends can be
//! read back to its first message, while pages far from what is read are given back.

mod asks;
mod autoscroll;
mod bar;
mod cache;
mod changes;
mod commands;
mod content;
mod controls;
#[cfg(test)]
mod copy_tests;
mod cursor;
mod decisions;
pub(crate) mod element_menu;
mod failure;
mod find;
mod flash;
mod folds;
mod live;
mod marks;
mod menu;
mod pictures;
mod reports;
mod request;
pub(crate) use request::{REQUEST_DOWN_KEYS, REQUEST_UP_KEYS};
mod rows;
mod scroll;
mod sent_files;
mod shape;
mod shown;
mod steps;
mod sync;
mod timeline;
mod todos;
mod tool_details;
mod user_row;
mod waiting_line;
pub(crate) use waiting_line::mark as work_mark;
mod welcome;
mod wheel;
mod worked;
pub(crate) use wheel::{Glide, TOUCHPAD_GAP, wheel_step};

use std::collections::{HashMap, HashSet, VecDeque};
use std::rc::Rc;
use std::time::Duration;

use alpaa_engine::reading::ReadAt;
use alpaa_ui::scrollbar::Scrollbars;
use alpaa_ui::{
    ActiveTheme, Icon, IconName, IconSize, Markdown, StyledExt, TextSize, radius, size, space,
};
use gpui::{
    App, AppContext, Context, Entity, InteractiveElement, IntoElement, ListAlignment, ListState,
    ParentElement, Render, SharedString, StatefulInteractiveElement, Styled, Subscription, Task,
    Window, canvas, div, list, prelude::FluentBuilder, px,
};

use crate::family::Forks;
use crate::hooks::{Hook, IdHook, MessageHook, ProviderHook, SelectionHook};
use crate::model::{Change, Item, Model};
use crate::strings as s;
use cache::Cache;
use shape::{Row, Rows};

/// The reply being written is drawn at most this often: smooth to read, cheap to lay out (the
/// frame its pace counts in, `stream::Pace`).
const STREAM_FRAME: Duration = alpaa_engine::stream::FRAME;
/// "Jump to bottom" shows only once the user has really left the end: no flash on a switch.
const PILL_DELAY: Duration = Duration::from_millis(150);
/// Conversations whose reading position is remembered.
const REMEMBERED: usize = 100;
/// Rows from the top (or from a window's end) within which the next page is asked for: the
/// reader goes on without waiting for it.
const PREFETCH: usize = 24;

pub struct ThreadView {
    model: Entity<Model>,
    /// The pane it is the thread of (`Model::panes`): its conversation is the one it shows.
    pane: u64,
    /// The conversation the rows are in step with (its pane's, as of the last sync).
    id: Option<String>,
    rows: Rows,
    timeline_focus: gpui::FocusHandle,
    timeline_at: Option<u64>,
    /// The scrollbar's thumb length, in positions, and the view's height it was taken at: kept
    /// while the view follows the end (a reply being written leaves it as it was); read while
    /// drawing, hence a cell.
    bar_size: std::cell::Cell<Option<(f32, gpui::Pixels)>>,
    /// Counts the conversations shown: a press held on the bar acts on the one it began on.
    bar_gen: u64,
    /// The place the thumb asked for past the pages held while one was on its way.
    bar_goal: Option<u64>,
    timeline_preview: Option<alpaa_engine::timeline::Preview>,
    _timeline: Option<Task<()>>,
    list: ListState,
    /// The items' epoch and edit the rows are in step with (`Thread::epoch`, `Thread::rev`).
    epoch: Option<u64>,
    seen_rev: u64,
    /// What ends the rows: the reply being written and its status.
    shows_live: bool,
    shows_failure: bool,
    /// The agent's questions end the rows (`decisions`), and what their block keeps.
    shows_decisions: bool,
    /// The agent's list of the turn at work, folded to its step at work (`todos`).
    todos_folded: bool,
    cards: decisions::Cards,
    /// The thread shown holds a window, not the conversation's end (as of the last sync).
    in_window: bool,
    /// Rendered replies, by conversation and first message, kept across switches.
    markdowns: Cache<Entity<Markdown>>,
    /// What the replies of the conversation shown know of the commands they write.
    commands: commands::Offered,
    live: Entity<Markdown>,
    /// How much of the reply being written is drawn, and which start of it.
    live_len: usize,
    live_gen: u64,
    /// The model's thought while it thinks, whole, as it comes (its whole words only), and how
    /// much of it is drawn: never a cut tail.
    thought: Entity<Markdown>,
    thinking_len: usize,
    /// The pace the reply being written shows at, its source's rhythm learned for the
    /// conversation shown.
    pace: alpaa_engine::stream::Pace,
    _stream_frame: Option<Task<()>>,
    /// The list sticks to its end; only the user's move up lets go.
    following: bool,
    /// A notch of the wheel gliding to its place, and when the last turn of the wheel came and
    /// whether it was a notch (`wheel`).
    glide: Option<wheel::Glide>,
    last_wheel: Option<(std::time::Instant, bool)>,
    /// "Jump to bottom" is offered (the user left the end), and was drawn in the last frame:
    /// checked again once the list is laid out.
    pill: bool,
    pill_drawn: bool,
    _pill_timer: Option<Task<()>>,
    /// Where the rows were drawn in the last frame, noted by each row's probe (shared with
    /// them, on this thread), the request shown at the top for it, and that request's words
    /// (`request`).
    drawn: Rc<request::Drawn>,
    /// What each row of an item showed when it was last measured (`scroll::shape_of`): a row
    /// above the view that changed since is measured again (`remeasure_above`).
    measured_as: std::collections::HashMap<u64, u64>,
    request_drawn: Option<u64>,
    request: request::Words,
    /// The wait's end the count-down is drawn for, and what draws it again when its text changes.
    count_down_to: Option<i64>,
    _count_down: Option<Task<()>>,
    /// The "at work" pulse's step, moved on by `_pulse` while the window is shown.
    pulse: u32,
    _pulse: Option<Task<()>>,
    /// When the turn at work began (ms since the epoch, as the engine says, `waiting::at_work`):
    /// the waiting line's timer counts from there.
    turn_began: Option<i64>,
    /// The message each conversation's last turn started from, as seen here.
    turns: HashMap<String, u64>,
    /// Where the user was reading, by conversation (absent: at the end), the oldest first.
    positions: HashMap<String, ReadAt>,
    visits: VecDeque<String>,
    /// A place to come back to (left earlier in this run, or in an earlier one), once its
    /// messages are loaded.
    restoring: Option<(String, ReadAt)>,
    _keep_place: Option<Task<()>>,
    /// Words a search found, to show on their message once it is on screen, and the message
    /// showing them now.
    flash: Option<flash::Flash>,
    flashing: Option<(u64, String)>,
    _flash_end: Option<Task<()>>,
    /// The message whose words were just marked, to bring the first one into view once it is
    /// painted (`flash::land`), and the frames tried so far.
    landing: Option<(u64, u8)>,
    /// The find bar, while it is open (Cmd/Ctrl+F).
    find: Option<find::Find>,
    /// The keyboard's cursor on a message (by its first page), the focus that holds the thread
    /// (it shows while the thread has it), and a message's menu (`cursor`).
    cursor: Option<u64>,
    zone: Option<gpui::FocusHandle>,
    message_menu: Option<menu::MessageMenu>,
    /// The image a right press fell on, and where: its message's menu, opened by the row after,
    /// offers it first (`menu`).
    pointed_image: Option<(gpui::Point<gpui::Pixels>, usize)>,
    /// Asks the workspace to open these.
    pub on_pick_model: Hook,
    pub on_settings: Hook,
    /// Opens a provider's row in the settings (the welcome's rows).
    pub on_provider: ProviderHook,
    pub on_edit: MessageHook,
    /// Opens another conversation: a version of an edited message.
    pub on_open: IdHook,
    pub on_browser: IdHook,
    /// Spends a banked reset of an account at its limit (its countdown first, `workspace`).
    pub on_reset: IdHook,
    /// The forks of every conversation (indexed once per list change), and the versions of the
    /// user's messages found with them as they show.
    forks: Forks,
    forks_rev: u64,
    versions: HashMap<u64, Option<(usize, Vec<String>)>>,
    /// Asks for a new answer to a user message: a branch at it (AGENTS.md §3).
    pub on_regenerate: MessageHook,
    /// Text selected in a reply, used from its menu (quoted, asked about, searched).
    pub on_selection: SelectionHook,
    /// Reports whose default openness the reader toggled, by first message.
    open_steps: HashSet<u64>,
    /// An explicit choice for a tool group survives its first ordinary call after memory work.
    step_open: HashMap<u64, bool>,
    /// Finished turns folded (the setting "Thread"), and those opened (`folds`).
    folds: folds::Folds,
    /// The files the steps unfolded changed, by their first message, with the last message they
    /// were read to: read once per new call, not at each frame (`shown_changes`).
    step_changes: changes::Cache,
    step_lines: steps::Lines,
    /// Tool details whose default openness the reader toggled, and their lazily parsed bodies.
    tool_toggles: HashSet<u64>,
    tool_details: tool_details::Cache,
    /// The web searches whose pages show all, past the first few (by the steps' first message
    /// and the call's place among them): the user asked.
    all_pages: HashSet<(u64, usize)>,
    /// The copy button just used: it shows a check for a moment.
    copied: Option<SharedString>,
    _copied_reset: Option<Task<()>>,
    _subs: Vec<Subscription>,
}

impl ThreadView {
    pub fn new(
        model: Entity<Model>,
        pane: u64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        // The wheel moves it through the thread's own listener (`wheel`), never its own.
        let list = ListState::new(0, ListAlignment::Bottom, px(800.));
        let timeline_focus = cx.focus_handle().tab_stop(true);
        // Subscriptions belong to this view; a blur releases only its temporary preview.
        let subs = vec![
            cx.on_blur(&timeline_focus, window, |this: &mut ThreadView, _, cx| {
                this.clear_timeline(cx);
            }),
            // Another text size: every row measures again, the reader kept where they are.
            cx.observe_global::<alpaa_ui::theme::TextScale>(|this: &mut ThreadView, cx| {
                let n = this.rows.len();
                this.splice_rows(0..n, n);
                cx.notify();
            }),
            cx.subscribe(&model, |this: &mut ThreadView, _, change: &Change, cx| {
                this.on_change(change, cx)
            }),
        ];
        let live = cx.new(|_| Markdown::new(""));
        let thought = cx.new(|_| {
            Markdown::new("").body(alpaa_ui::markdown::Body {
                size: alpaa_ui::TextSize::Sm,
                weight: gpui::FontWeight::NORMAL,
                tone: alpaa_ui::markdown::Tone::Faint,
            })
        });
        let forks = Forks::new(&model.read(cx).list);
        let forks_rev = model.read(cx).forks_rev;
        let mut this = ThreadView {
            model,
            pane,
            id: None,
            rows: Rows::default(),
            timeline_focus,
            timeline_at: None,
            bar_size: std::cell::Cell::new(None),
            bar_gen: 0,
            bar_goal: None,
            timeline_preview: None,
            _timeline: None,
            list,
            epoch: None,
            seen_rev: 0,
            shows_live: false,
            shows_failure: false,
            shows_decisions: false,
            todos_folded: false,
            cards: Default::default(),
            in_window: false,
            markdowns: Cache::new(cache::OTHERS),
            commands: Default::default(),
            live,
            live_len: 0,
            live_gen: 0,
            thought,
            thinking_len: 0,
            pace: Default::default(),
            _stream_frame: None,
            following: true,
            glide: None,
            last_wheel: None,
            pill: false,
            pill_drawn: false,
            _pill_timer: None,
            drawn: Rc::default(),
            measured_as: std::collections::HashMap::new(),
            request_drawn: None,
            request: request::Words::default(),
            count_down_to: None,
            _count_down: None,
            pulse: 0,
            _pulse: None,
            turn_began: None,
            turns: HashMap::new(),
            positions: HashMap::new(),
            visits: VecDeque::new(),
            restoring: None,
            _keep_place: None,
            flash: None,
            flashing: None,
            _flash_end: None,
            landing: None,
            find: None,
            cursor: None,
            zone: None,
            message_menu: None,
            pointed_image: None,
            on_pick_model: None,
            on_settings: None,
            on_provider: None,
            on_edit: None,
            on_open: None,
            on_browser: None,
            on_reset: None,
            forks,
            forks_rev,
            versions: HashMap::new(),
            on_regenerate: None,
            on_selection: None,
            open_steps: HashSet::new(),
            // Empty until a reader folds or unfolds a tool group; the defaults need no entries.
            step_open: HashMap::new(),
            folds: Default::default(),
            step_changes: Default::default(),
            step_lines: Default::default(),
            tool_toggles: HashSet::new(),
            tool_details: Default::default(),
            all_pages: HashSet::new(),
            copied: None,
            _copied_reset: None,
            _subs: subs,
        };
        this.sync(true, cx);
        this
    }

    fn on_change(&mut self, change: &Change, cx: &mut Context<Self>) {
        // Its pane's conversation, not the one shown: four panes write at once. A pane closed:
        // nothing more, the window lets its views go.
        let model = self.model.read(cx);
        if model.panes.index_of(self.pane).is_none() {
            return;
        }
        let mine = |id: &String| model.pane_conv(self.pane) == Some(id);
        let (stream, thread) = match change {
            Change::Stream(id) => (mine(id), false),
            Change::Thread(id) | Change::Older(id) => (false, mine(id)),
            _ => (false, false),
        };
        if stream {
            self.stream(cx);
            return;
        }
        match change {
            Change::Thread(id) | Change::Older(id) if thread => {
                let switched = self.id.as_ref() != Some(id);
                self.sync(switched, cx);
                if switched {
                    self.find_elsewhere(cx);
                    self.cursor = None;
                    // Its items acted on the conversation left: it goes (the focus moves with
                    // the switch).
                    self.message_menu = None;
                    self.pointed_image = None;
                }
                self.reveal(cx);
                self.bar_resume(cx);
                self.restore_place(cx);
                self.show_flash(cx);
                self.unload_far(cx);
            }
            Change::Reveal(_) => {
                self.reveal(cx);
                self.show_flash(cx);
            }
            // Another version of a message may have appeared (a branch made elsewhere): the
            // forks are indexed again, once. The panes changed: this one may show another
            // conversation (the one it showed went to the trash).
            Change::List | Change::Panes => {
                // A folder or the model changed: what a reply offers follows
                // (its templates read again for other folders).
                self.sync_commands(cx);
                let model = self.model.read(cx);
                if model.forks_rev != self.forks_rev {
                    self.forks = Forks::new(&model.list);
                    self.forks_rev = model.forks_rev;
                    self.versions.clear();
                }
                // A question answered: its card's words go, drawn or not.
                self.prune_cards(cx);
                let model = self.model.read(cx);
                if model.pane_conv(self.pane) != self.id.as_ref() {
                    self.sync(true, cx);
                } else if self.decisions_now(cx) != self.shows_decisions {
                    // The agent asked, or what it asked went: the block comes or goes.
                    self.sync(false, cx);
                } else {
                    cx.notify();
                }
            }
            // The settings changed: the turns fold, or unfold, as the setting says now.
            Change::Connectors => {
                // The CLI's commands came, a connector changed: what a reply offers follows.
                self.tell_commands(cx);
                let view = self.model.read(cx).engine.thread_view();
                if self.folds.view() != Some(view) {
                    self.sync(false, cx);
                }
                cx.notify()
            }
            // A picture of a sent image was decoded: its square, the same size, is drawn again.
            Change::Pics => cx.notify(),
            // The templates of the conversation shown were read: what a reply offers follows.
            Change::Templates(id) if self.id.as_ref() == Some(id) => self.tell_commands(cx),
            _ => {}
        }
    }

    /// The conversation it shows (its pane's), as of the last sync.
    pub fn conversation(&self) -> Option<String> {
        // Copied: the caller acts on it past the borrow of the view.
        self.id.clone()
    }

    /// Gives back the pages far from what is read (AGENTS.md §8: memory is bounded by what is
    /// read, never by how far the reader went). Not while a place is still on its way.
    fn unload_far(&mut self, cx: &mut Context<Self>) {
        if self.restoring.is_some() || self.model.read(cx).reveal.is_some() {
            return;
        }
        let around = self.reading_message().unwrap_or(u64::MAX);
        self.model
            .update(cx, |m, cx| m.unload(self.id.as_deref(), around, cx));
    }

    /// The item starting at message `first`, as the model holds it (its text is shared).
    fn item(&self, first: u64, cx: &App) -> Option<Item> {
        let t = self.model.read(cx).thread_of(self.id.as_deref())?;
        t.item_index(first).map(|k| t.items[k].clone())
    }

    /// The user message an answer replies to: the nearest one before it. None when a report of
    /// another conversation opened its turn since (`work`): asking the user's earlier words again
    /// would redo what they asked, the conversations they had started included.
    fn asked_before(&self, first: u64, cx: &App) -> Option<(u64, SharedString)> {
        let items = &self.model.read(cx).thread_of(self.id.as_deref())?.items;
        match &items[request::request_index(items, first.checked_sub(1)?)?] {
            // Shared (a reference count): the caller keeps the words past the borrow.
            Item::User { first, text, .. } => Some((*first, text.clone())),
            _ => None,
        }
    }

    /// Opening: the messages are on their way, and an empty state would flash before them.
    fn loading(&self, cx: &App) -> bool {
        self.model
            .read(cx)
            .thread_of(self.id.as_deref())
            .is_some_and(|t| t.count.is_none() || (t.count.unwrap_or(0) > 0 && t.roots.is_empty()))
    }
}

impl Render for ThreadView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        if self.rows.is_empty() {
            if self.loading(cx) {
                return div().size_full();
            }
            return div().size_full().child(self.render_empty(cx));
        }
        // The window's first frame shows the chrome and the composer at once: the conversation,
        // whose layout takes the most time, comes on the next frame, in the place that waits for
        // it as for an opening (nothing else moves).
        if !crate::screen::first_frame_shown() {
            window.request_animation_frame();
            return div().size_full();
        }
        self.land(window, cx);
        let pill = self.pill && !self.at_end(cx);
        self.pill_drawn = pill;
        // The request to keep at the top, from where the rows were drawn last; they note
        // themselves again in this frame.
        let request = self.request_in_sight(cx);
        self.request_drawn = request;
        self.drawn.clear();
        let request = request.map(|first| self.render_request(first, cx));
        let this = cx.entity().downgrade();
        // A weak handle for the middle press, apart from the one the canvas below takes.
        let pressed = cx.entity().downgrade();
        let bar = bar::ThreadBar {
            // A weak handle for the scrollbar, apart from the others.
            view: cx.entity().downgrade(),
            shown: self.bar_gen,
        };
        div()
            .relative()
            .size_full()
            // The middle button's autoscroll, from anywhere on the thread that does not keep the
            // press (a link opens).
            .on_mouse_down(gpui::MouseButton::Middle, move |event, window, cx| {
                if ThreadView::autoscroll_press(&pressed, event, window, cx) {
                    cx.stop_propagation();
                }
            })
            // A menu opened at the pointer: here, not in its row, which the list stops drawing
            // once it scrolls out of view.
            .children(
                self.message_menu
                    .as_ref()
                    .filter(|m| m.menu.at_pointer())
                    .map(|m| m.menu.render()),
            )
            .children(self.cards.menu())
            .child(
                list(
                    self.list.clone(),
                    cx.processor(|this: &mut ThreadView, ix: usize, window, cx| {
                        this.render_row(ix, window, cx)
                    }),
                )
                .size_full()
                .pt(self.list_top())
                // Over the rows, under what floats over them (the search, the request line, "Jump
                // to bottom"); clear of a pane's split or the browser's handle at its right edge.
                .scrollbar("thread-bar", &bar)
                .clear_of_handles(),
            )
            .child(self.wheel_taker(cx))
            // Once the list is laid out: "Jump to bottom" decided from where it stood before
            // (a place restored, rows measured since) is decided again in the next frame.
            .child(
                canvas(
                    move |_, window, cx| {
                        let Some(this) = this.upgrade() else { return };
                        let this = this.read(cx);
                        // So is the request at the top, from where the rows were drawn now.
                        if (this.pill && this.pill_drawn == this.at_end(cx))
                            || this.request_drawn != this.request_in_sight(cx)
                        {
                            window.request_animation_frame();
                        }
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .top_0()
                .left_0()
                .size_full(),
            )
            .children(request)
            .children(self.render_timeline(window, cx))
            .children(self.render_find(cx))
            .when(pill, |d| {
                d.child(
                    div()
                        .absolute()
                        .bottom(space::S4)
                        .left_0()
                        .right_0()
                        .flex()
                        .justify_center()
                        .child(
                            div()
                                .id("jump-to-bottom")
                                .flex()
                                .items_center()
                                .gap(space::S2)
                                .px(space::S3)
                                .h(size::CONTROL_SM)
                                .rounded(radius::FULL)
                                .bg(theme.bg_raised)
                                .shadow(theme.floating_shadow())
                                .text_scale(TextSize::Sm)
                                .text_color(theme.text_muted)
                                .cursor_pointer()
                                .hover(|d| d.text_color(theme.text))
                                .child(
                                    Icon::new(IconName::ArrowDown)
                                        .size(IconSize::Sm)
                                        .color(theme.text_muted),
                                )
                                .child(s::jump_to_bottom())
                                .on_click(cx.listener(|this, _, _, cx| this.jump_to_bottom(cx))),
                        ),
                )
            })
    }
}

/// The ChatGPT account whose own limit holds the conversation shown, when it has banked resets:
/// what the palette's "Use a reset" spends one of.
pub(crate) fn resettable(model: &crate::model::Model) -> Option<String> {
    let now = chrono::Utc::now().timestamp_millis();
    let shown = model.current.as_deref();
    match failure::limit_held(model, shown, None, now) {
        failure::Held::Account => failure::resettable(model, shown, None),
        _ => None,
    }
}
