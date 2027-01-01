//! The window: the conversations on the left, the page in the middle, the git panel on the right,
//! overlays above (AGENTS.md §3: at rest, three things: the list, the conversation, the
//! composer).

mod agent_open;
pub(crate) mod attention;
mod bindings;
mod browser_size;
mod call_back;
mod chrome;
mod create;
mod diff_page;
mod export_open;
mod fresh_open;
mod gestures;
mod list_size;
pub(crate) use chrome::{MovesWindow, decorations_asked, frame, window_buttons};
mod hints;
mod import_open;
mod keys;
mod nav;
mod notice;
#[cfg(test)]
mod notice_tests;
mod notice_undo;
mod notice_view;
mod overlays;
mod pages;
mod pane_drop;
mod pane_tabs;
mod pane_view;
mod panes;
mod phone_entry;
pub(crate) use phone_entry::asking_card;
mod pins;
mod press;
mod preview;
mod preview_text;
mod project_menu;
mod redo;
mod redo_guard;
mod removals;
mod rename;
mod reset;
mod rest;
mod room_side;
mod row_menu;
mod selection;
mod settings_side;
mod shortcuts;
mod side_card;
mod side_foot;
mod side_grid;
mod side_keys;
mod side_list;
mod side_marks;
mod side_order;
mod side_project;
mod side_rows;
mod side_section;
mod side_spend;
mod side_tree;
mod sidebar;
mod slash;
mod stash;
mod taskbar;
mod tasks;
mod titlebar;
mod track;
mod undoable;
mod update_notice;
mod view;
mod zones;

use std::time::{Duration, Instant};

use alpaa_ui::{TextArea, size};
use gpui::{
    App, AppContext, Context, Entity, FocusHandle, Focusable, ListAlignment, ListState,
    Subscription, Window, px,
};

use crate::composer::Composer;
use crate::git_panel::{DiffEvent, DiffView, GitPanel, GitPanelEvent};
use crate::model::{Change, Model};
use crate::palette::Palette;
use crate::phone::{PhoneEvent, PhonePage};
use crate::settings::{Settings, SettingsEvent};
use crate::spend::{Spend, SpendEvent};
use crate::strings as s;
use crate::thread::ThreadView;
use crate::trash::{TrashEvent, TrashView};
use notice::{Notice, Undoable};
use sidebar::SideRow;

/// The accounts are looked at again on coming back to the window, at most this often.
const ACCOUNTS_EVERY: Duration = Duration::from_secs(60);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    Thread,
    Settings,
    Trash,
    /// "Connect a phone": its QR code's token lives as long as the page shows (`view`).
    Phone,
    /// What was consumed, day by day over the year (`spend`).
    Analytics,
    /// What each account and key has left (`spend`).
    Usage,
    /// A changed file's lines, beside the git panel (`diff_page`).
    Diff,
    /// The processes the agents started, by conversation (`crate::machine`).
    Machine,
}

pub struct Workspace {
    model: Entity<Model>,
    /// The active pane's thread and composer: what the window's keys, menus and pages act on.
    thread: Entity<ThreadView>,
    composer: Entity<Composer>,
    /// Every pane's views, in the panes' order (`panes`), and the active one's key.
    panes: Vec<panes::PaneViews>,
    composer_key: u64,
    /// The room of the conversation shown, for the title bar's button (`room_side`).
    room_beside: Option<room_side::RoomBeside>,
    /// The conversation whose pane that room took when none was left (`room_side`).
    room_took: Option<room_side::RoomTook>,
    /// A conversation dragged from the list, while its chip lives: the drop places show.
    conv_drag: Option<gpui::WeakEntity<pane_drop::DraggedConversation>>,
    /// The panes show as tabs (too small side by side), and the window's size they are laid
    /// out for (`pane_view`).
    tabs: bool,
    viewport: gpui::Size<gpui::Pixels>,
    /// The pane that was the active one before a press made another one so (`pane_pressed`).
    pressed_from: Option<u64>,
    settings: Entity<Settings>,
    /// The settings' index, in the list's place while the settings show in a wide window.
    settings_nav: Entity<crate::settings::SettingsNav>,
    trash: Entity<TrashView>,
    /// The agents' processes (`crate::machine`): read only while it shows.
    machine: Entity<crate::machine::MachineView>,
    /// The machine's processors and memory at the foot of the list (`crate::meter`).
    meter: Entity<crate::meter::MachineMeter>,
    phone: Entity<PhonePage>,
    /// The Analytics and Usage pages, opened from the foot of the list.
    spend: Entity<Spend>,
    /// The pairing is open in the engine: it follows the phone's page (`view`).
    pairing: bool,
    /// Closes the pairing a moment after its code stopped showing (`view::PAIRING_LINGERS`).
    _pairing_close: Option<gpui::Task<()>>,
    git: Entity<GitPanel>,
    /// The native browser uses the same right-hand place as the other panels.
    browser: Entity<crate::browser_panel::BrowserPanel>,
    browser_width: gpui::Pixels,
    /// The list's width as last dragged (`list_size`), within bounds where it is read.
    list_width: gpui::Pixels,
    /// Keeps the list's width in the settings once it stops changing.
    _list_kept: Option<gpui::Task<()>>,
    progress: Entity<crate::progress_panel::ProgressPanel>,
    bench: Entity<crate::bench_panel::BenchPanel>,
    /// The work lists' panel, in the git panel's place when it is open (`worklist_panel`).
    worklist: Entity<crate::worklist_panel::WorklistPanel>,
    /// External project requests panel, in the same right-hand slot (`requests_panel`).
    requests: Entity<crate::requests_panel::RequestsPanel>,
    /// A changed file's lines, as `git diff` shows them (`Page::Diff`).
    diff: Entity<DiffView>,
    palette: Option<Entity<Palette>>,
    _palette_sub: Option<Subscription>,
    /// A side question beside the conversation shown, while its dialog is open, and what it tells
    /// (dropped with it).
    side: Option<(Entity<crate::side_chat::SideChatView>, gpui::Subscription)>,
    /// A CLI's own subagent's thread, read only, while its dialog is open (`agent_open`).
    cli_agent: Option<(
        Entity<crate::cli_agent_view::CliAgentView>,
        gpui::Subscription,
    )>,
    /// What was typed in a side question's field and not asked, by conversation, while its
    /// dialog is closed (`close_side`).
    side_typed: std::collections::HashMap<String, String>,
    /// "Import conversations", while its dialog is open, and what it tells (`import_open`).
    import_pick: Option<(Entity<crate::import_pick::ImportPick>, gpui::Subscription)>,
    /// Starting fresh from the conversation shown, while its brief's dialog is open, and what it
    /// tells (`fresh_open`).
    fresh: Option<(Entity<crate::fresh::FreshView>, gpui::Subscription)>,
    /// The global plus button's choice, without creating a conversation on opening.
    create_choice: Option<create::CreateChoice>,
    /// The conversation shown being exported, while its dialog is open (`export_open`).
    export: Option<(Entity<crate::export::ExportView>, gpui::Subscription)>,
    /// What was typed in a brief's field, by conversation, while its dialog is closed.
    fresh_typed: std::collections::HashMap<String, String>,
    page: Page,
    /// The pages other than the conversation take the focus, so Escape closes them.
    page_focus: FocusHandle,
    /// An image opened whole takes the focus (Escape closes it), and gives it back after.
    preview: preview::Preview,
    /// The conversation list in a wide window, and in a narrow one: they are remembered apart,
    /// so a window made narrow folds the list away and a wide one brings it back.
    sidebar: bool,
    sidebar_narrow: bool,
    /// The window is narrower than `size::NARROW_WINDOW` (kept as it is resized): which of the
    /// two choices of the list holds, for what follows it outside a frame (the foot's code).
    narrow: bool,
    side_rows: Vec<SideRow>,
    /// Visible tree rows and the user's folds, kept for this window only.
    side_tree: std::collections::HashMap<String, side_tree::Node>,
    side_closed: std::collections::HashSet<String>,
    side_selected: Option<String>,
    side_list: ListState,
    /// The list is under the pointer: it holds its order until the pointer leaves.
    side_held: bool,
    /// The conversations of the list under which something calls the user in a track, by the
    /// badge's rule (`attention::risen`): their row's disc counts it. Made again when the list or
    /// a turn changes.
    side_risen: std::collections::HashSet<String>,
    /// Each conversation that lives in a track, and the conversation of the list it shows under
    /// (`Tracks::top`): a child shown marks that row. Made with `side_risen`.
    side_tops: std::collections::HashMap<String, String>,
    /// The list as one tab stop, and the row its keyboard cursor is on (`SideRow::stop`: a
    /// family's root, a section's or a project's own key).
    side_focus: FocusHandle,
    side_cursor: Option<String>,
    /// The sections the user folded or unfolded (else as each starts); and the conversation shown
    /// when the list was last made (one opened from elsewhere unfolds what hides it).
    side_open: std::collections::HashMap<alpaa_engine::sections::Section, bool>,
    /// The projects whose "Show more" the user opened, while the app runs.
    side_more: std::collections::HashSet<std::path::PathBuf>,
    /// The projects' icons as read, by project (`side_project`).
    project_icons: std::collections::HashMap<std::path::PathBuf, side_project::ShownIcon>,
    /// What the list's layout last read of the conversations' states (`side_order::facts`): a
    /// turn, a failure or a mark changed, it is laid out again.
    side_facts: u64,
    /// Digest of thread-side attention states feeding the taskbar badge (`side_order::badge_facts`):
    /// skips rescanning thousands of conversations on routine `Logged` tool events.
    badge_facts: u64,
    /// A row's card, asked for or showing (`side_card`).
    side_card: Option<side_card::SideCard>,
    /// Draws the list again when a row's time changes words (`side_card`).
    _row_times: Option<gpui::Task<()>>,
    listed_current: Option<String>,
    /// Live branch ids of the conversation shown, kept with the sidebar's list snapshot.
    branch_family: Vec<String>,
    /// A conversation's menu, open on its row.
    row_menu: Option<row_menu::RowMenu>,
    notice: Option<Notice>,
    /// Where the notice shows on each page, and the one that went, drawn leaving.
    notice_place: notice_view::NoticePlace,
    /// Where the window says a newer version is in place (`update_notice`), and the end of its
    /// notice's time.
    update_shown: update_notice::UpdateShown,
    _update_end: Option<gpui::Task<()>>,
    /// Cmd/Ctrl+Z undoes the action the notice tells, even from a field, until the user types
    /// in one (AGENTS.md §3: undo rather than confirm).
    undo_armed: bool,
    /// Cmd/Ctrl+Z undoes once per press.
    undo_key: notice::OncePerPress,
    /// What Redo does again, the panes Cmd/Ctrl+Shift+T reopens (`gestures`).
    gestures: gestures::Gestures,
    /// How many times what the user's keys file leaves out changed, as last followed
    /// (`follow_keys`).
    keys_told: u64,
    /// The conversations shown before and after (Alt+Left, Alt+Right).
    history: nav::History,
    /// The conversation shown last from the Analytics' ranking: going back from it shows the
    /// page again (`nav`).
    from_analytics: Option<String>,
    /// The zones F6 goes through, and the focus each had.
    zones: zones::Zones,
    /// Cmd/Ctrl held alone: the shortcut hints show once this ends.
    _hint_hold: Option<gpui::Task<()>>,
    /// The title asked again, until it comes (`regenerate_title`).
    _retitle: Option<gpui::Task<()>>,
    /// When the user's git actions began: what typing counts against for their notices.
    git_starts: notice::GitStarts,
    /// When the accounts were last looked at on coming back to the window.
    accounts_checked: Option<Instant>,
    /// The window is the user's (active, so shown): a notice's time runs only then.
    window_active: bool,
    /// The list's mark of a conversation at work, a step at a time, and what moves it on
    /// while one is (`side_marks`).
    side_pulse: u32,
    _side_pulse: Option<gpui::Task<()>>,
    /// What the badge on the window's button in the taskbar says (`taskbar`), and whether a look
    /// at the list for it is already planned.
    badge: crate::badge::Tally,
    badge_planned: bool,
    /// Draws the list again at midnight, when "Today" becomes "Yesterday": no tick meanwhile.
    _midnight: gpui::Task<()>,
    /// The conversation being renamed, and the field in place of its title.
    renaming: Option<(String, Entity<TextArea>, Vec<Subscription>)>,
    /// A project of the list renamed in place (`project_menu`): its key, its name's field.
    project_rename: Option<(std::path::PathBuf, Entity<TextArea>, Vec<Subscription>)>,
    focus: FocusHandle,
    _subs: Vec<Subscription>,
    /// The machine's memory in use, read while the window is active (`follow_load`).
    _load: Option<gpui::Task<()>>,
}

impl Workspace {
    pub fn new(model: Entity<Model>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let settings = cx.new(|cx| Settings::new(model.clone(), window, cx));
        // A share of the page, which the index reads and drives.
        let settings_nav = cx.new(|cx| crate::settings::SettingsNav::new(settings.clone(), cx));
        let trash = cx.new(|cx| TrashView::new(model.clone(), cx));
        // A handle to the model (a count), as each page holds one.
        let machine = cx.new(|_| crate::machine::MachineView::new(model.clone()));
        // A share of the model, for its card's reads.
        let meter = cx.new(|cx| crate::meter::MachineMeter::new(model.clone(), window, cx));
        let phone = cx.new(|cx| PhonePage::new(model.clone(), cx));
        let spend = cx.new(|cx| Spend::new(model.clone(), cx));
        let git_open = model.read(cx).engine.config().git_panel;
        let git = cx.new(|cx| GitPanel::new(model.clone(), git_open, window, cx));
        // A counted handle to the shared model; the panel never owns a second browser.
        let browser =
            cx.new(|cx| crate::browser_panel::BrowserPanel::new(model.clone(), window, cx));
        // The gallery shares the model and reads only the current project folders.
        let progress = cx.new(|cx| crate::progress_panel::ProgressPanel::new(model.clone(), cx));
        // Counted handle to the same model, without a second engine or app desktop.
        let bench = cx.new(|cx| crate::bench_panel::BenchPanel::new(model.clone(), window, cx));
        let worklist =
            cx.new(|cx| crate::worklist_panel::WorklistPanel::new(model.clone(), window, cx));
        let requests =
            cx.new(|cx| crate::requests_panel::RequestsPanel::new(model.clone(), window, cx));
        let diff = cx.new(|cx| DiffView::new(model.clone(), cx));
        // A handle to the window's own view, for its observer (which keeps only a weak one).
        let me = cx.entity();
        let side_focus = cx.focus_handle().tab_stop(true);
        // Each pane's views, as the panes were left (`panes`); the window's `thread` and
        // `composer` are the active one's.
        // Allocated: the panes' keys and views, four at most, once as the window opens (the
        // keys copied out: making a pane's views borrows the app).
        let keys: Vec<u64> = model.read(cx).panes.slots().iter().map(|s| s.key).collect();
        let active_key = model.read(cx).panes.active_key();
        let mut pane_views: Vec<panes::PaneViews> = keys
            .into_iter()
            .map(|key| panes::make_pane(&model, key, window, cx))
            .collect();
        if pane_views.is_empty() {
            pane_views.push(panes::make_pane(&model, active_key, window, cx));
        }
        let at = pane_views
            .iter()
            .position(|p| p.key == active_key)
            .unwrap_or(0);
        // INVARIANT: `pane_views` holds one pane at least (made so just above), `at` is one of
        // its places. Shared: the window's handles on the active pane's views.
        let (thread, composer) = (
            pane_views[at].thread.clone(),
            pane_views[at].composer.clone(),
        );
        let active_key = pane_views[at].key;
        let subs = vec![
            cx.subscribe_in(
                &settings,
                window,
                |this: &mut Workspace, _, ev: &SettingsEvent, window, cx| match ev {
                    SettingsEvent::Close => this.show(Page::Thread, window, cx),
                    SettingsEvent::Browser => {
                        this.show(Page::Thread, window, cx);
                        if !this.browser.read(cx).open {
                            this.toggle_browser(window, cx);
                        }
                    }
                    SettingsEvent::Remove(id) => this.remove_connector(id, cx),
                    SettingsEvent::UndoImport => this.undo_import(cx),
                    SettingsEvent::RemovePhone(key) => this.remove_phone(key, cx),
                    SettingsEvent::RemovePreset(name) => this.remove_preset(name, cx),
                    SettingsEvent::RemoveRedirect(from) => this.remove_redirect(from, cx),
                    SettingsEvent::ReadyBack(agent) => this.ready_back(*agent, cx),
                    SettingsEvent::SetKeys {
                        action,
                        label,
                        keys,
                        // Copied: the event is lent, the keys go to the thread that writes.
                    } => this.set_keys(action, label, keys.clone(), cx),
                    SettingsEvent::RemoveSchedule(id) => this.remove_schedule(id, cx),
                    SettingsEvent::Open(id) => {
                        this.select(id, window, cx);
                        this.show(Page::Thread, window, cx);
                    }
                    SettingsEvent::Started(title) => this.started_task(title, cx),
                    SettingsEvent::RemoveModel { connector, model } => {
                        this.remove_server_model(connector, model, cx)
                    }
                },
            ),
            cx.subscribe_in(
                &spend,
                window,
                |this: &mut Workspace, _, ev: &SpendEvent, window, cx| match ev {
                    SpendEvent::Close => this.show(Page::Thread, window, cx),
                    SpendEvent::Open(id) => {
                        this.select(id, window, cx);
                        this.show(Page::Thread, window, cx);
                        // Alt+Left goes back to the page, as it was.
                        // Owned: kept until another conversation shows.
                        this.from_analytics = Some(id.clone());
                    }
                    SpendEvent::UseReset(id) => this.ask_reset(id.clone(), cx),
                    SpendEvent::AddConnector => this.show_setting(
                        alpaa_engine::setting_list::Setting::Connectors,
                        window,
                        cx,
                    ),
                },
            ),
            cx.subscribe_in(
                &trash,
                window,
                |this: &mut Workspace, _, ev: &TrashEvent, window, cx| match ev {
                    TrashEvent::Restored(id) => this.select(id, window, cx),
                },
            ),
            cx.subscribe_in(
                &phone,
                window,
                |this: &mut Workspace, _, ev: &PhoneEvent, window, cx| match ev {
                    PhoneEvent::Close => this.show(Page::Thread, window, cx),
                    PhoneEvent::Another => this.follow_pairing(cx),
                },
            ),
            // Streamed text redraws only the reply being written: the window redraws for the rest.
            cx.subscribe_in(
                &model,
                window,
                |this: &mut Workspace, _, ch: &Change, window, cx| match ch {
                    // The imports' progress redraws the settings only.
                    Change::Stream(_) | Change::Older(_) | Change::Import => {}
                    // A pane opened, closed or made active: the views follow.
                    Change::Panes => {
                        this.follow_panes(window, cx);
                        this.follow_room(cx);
                        this.follow_side_pulse(cx);
                    }
                    // A room opened from the palette: beside the conversation shown.
                    Change::Beside(id) => this.open_room(id, window, cx),
                    Change::List => {
                        this.relist(cx);
                        this.follow_room(cx);
                        this.follow_badge(window, cx);
                        cx.notify();
                    }
                    Change::Config => cx.notify(),
                    Change::Requests => cx.notify(),
                    Change::RequestsArrived(notice) => {
                        this.requests_arrived(notice, window, cx);
                    }
                    Change::Git(folder) => {
                        this.follow_git(folder, cx);
                        cx.notify();
                    }
                    // A track's children tidied, a child detached: offered back, like every
                    // undoable action, by the one path the palette takes too.
                    // Copied: the notice's Undo keeps them.
                    Change::Tidy { parent } => this.tidy_children_of(parent.clone(), cx),
                    Change::Detach { id } => this.detach_child(id.clone(), cx),
                    // Copied: the selection takes the id past the change's borrow.
                    Change::Open { id } => this.select(&id.clone(), window, cx),
                    // A fork made: opened, offered back (5 s, Cmd/Ctrl+Z), the original then shown.
                    Change::Forked { id, from } => {
                        // Copied: the change is borrowed while the workspace changes.
                        this.select(&id.clone(), window, cx);
                        // Copied: the notice keeps them for its Undo.
                        let undo = Undoable::Fork {
                            id: id.clone(),
                            from: from.clone(),
                        };
                        this.notify(alpaa_engine::fork::said::fork_made(), Some(undo), cx);
                    }
                    Change::OpenCliAgent { id, call } => {
                        // Copied: the dialog keeps what it shows.
                        this.open_cli_agent(id.clone(), call.clone(), window, cx)
                    }
                    Change::StopWake { id, name } => this.stop_wake(id, name, cx),
                    // A folder left the list, from the chip, the "+" menu or the git panel:
                    // offered back, like every undoable action (5 s, Cmd/Ctrl+Z).
                    Change::Unlinked {
                        id,
                        before,
                        gone,
                        by,
                    } => {
                        let name = crate::git_panel::folder_name(gone);
                        let text = match by {
                            Some(new) => s::folder_replaced()
                                .replace("{name}", &name)
                                .replace("{new}", &crate::git_panel::folder_name(new)),
                            None => s::git_folder_removed().replace("{name}", &name),
                        };
                        // Copied: the notice keeps them for its Undo.
                        let undo = Undoable::Folder {
                            conversation: id.clone(),
                            before: before.clone(),
                            folder: gone.clone(),
                            by: by.clone(),
                        };
                        this.notify(&text, Some(undo), cx);
                    }
                    // A gesture that did not go through: said, on every page.
                    Change::Told(said) => this.notify(said, None, cx),
                    // A gesture on the rooms: said, offered back when it changed one.
                    Change::Room { said, undo } => {
                        // Copied: the notice keeps what it puts back.
                        let undo = undo.clone().map(Undoable::Room);
                        this.notify(said, undo, cx);
                    }
                    // "Always" on an answer: the rule written, offered back (or why none was).
                    Change::Always { said, rule } => {
                        // Copied: the notice keeps the rule for its Undo.
                        let undo = rule.clone().map(Undoable::Always);
                        this.notify(said, undo, cx);
                    }
                    // The files of an optimizing work put back: offered back the other way.
                    Change::Optimized { id, undone } => {
                        let text = alpaa_engine::optimize::said::undone(undone);
                        // Copied: the notice keeps it for its Undo.
                        let undo = Undoable::Optimize {
                            conversation: id.clone(),
                        };
                        this.notify(&text, Some(undo), cx);
                    }
                    // Rules added to a shared file: offered back, like every undoable action.
                    Change::RulesAdded { added } => {
                        let n = added.iter().map(|a| a.rules).sum();
                        let text = alpaa_engine::tool_rules::said::added(n);
                        // Copied: the notice keeps what its Undo takes back.
                        this.notify(&text, Some(Undoable::Rules(added.clone())), cx);
                    }
                    // A review comment taken out: offered back, like every undoable action.
                    Change::CommentGone { id, at, comment } => {
                        // Copied: the notice keeps the comment for its Undo.
                        let undo = Undoable::Comment {
                            conversation: id.clone(),
                            at: *at,
                            comment: comment.clone(),
                        };
                        this.notify(s::comment_removed(), Some(undo), cx);
                    }
                    // A goal cleared or replaced: offered back, like every undoable action.
                    Change::GoalGone { id, goal, replaced } => {
                        use alpaa_engine::goal::said;
                        let text = match (*replaced, goal.by) {
                            (false, _) => said::goal_cleared(),
                            // The user's goal: the agent took its place.
                            (true, alpaa_engine::goal::By::User)
                                if this.model.read(cx).meta(id).is_some_and(|m| {
                                    m.goal
                                        .as_ref()
                                        .is_some_and(|g| g.by == alpaa_engine::goal::By::Agent)
                                }) =>
                            {
                                said::goal_by_agent_changed()
                            }
                            (true, _) => said::goal_replaced(),
                        };
                        // Copied: the notice keeps the goal for its Undo.
                        let undo = Undoable::Goal {
                            conversation: id.clone(),
                            goal: goal.clone(),
                        };
                        this.notify(text, Some(undo), cx);
                    }
                    Change::Phones => {
                        this.follow_phones(cx);
                        cx.notify();
                    }
                    Change::Update => this.follow_update(cx),
                    // An item of a work list verified: said calmly, nothing to undo.
                    Change::WorklistDone(text) => this.notify(text, None, cx),
                    Change::ResetSpent { connector, said } => this.reset_said(connector, said, cx),
                    Change::CallBack { id, moment } => this.call_back(id, *moment, window, cx),
                    // A turn began or ended somewhere: update sidebar facts, risen marks, and the
                    // taskbar badge only when relevant state changed, avoiding full-archive badge
                    // scans and full-window repaints on routine background tool logs.
                    Change::Thread(id) => {
                        this.follow_side_pulse(cx);
                        let risen_changed = this.refresh_risen(id, cx);
                        let facts_changed = this.follow_side_facts(cx);
                        let badge_now = side_order::badge_facts(this.model.read(cx));
                        let badge_changed = badge_now != this.badge_facts;
                        if badge_changed {
                            this.badge_facts = badge_now;
                            this.follow_badge(window, cx);
                        }
                        let affects_view = risen_changed || facts_changed || badge_changed || {
                            let model = this.model.read(cx);
                            let root = model.root_of(id).unwrap_or(id);
                            model.panes.holds(id)
                                || this.side_tree.contains_key(root)
                                || this.side_tops.get(id).is_some_and(|top| {
                                    let top_root = model.root_of(top).unwrap_or(top);
                                    this.side_tree.contains_key(top_root)
                                })
                        };
                        if affects_view {
                            cx.notify();
                        }
                    }
                    _ => cx.notify(),
                },
            ),
            cx.subscribe_in(
                &git,
                window,
                |this: &mut Workspace, _, ev: &GitPanelEvent, window, cx| match ev {
                    GitPanelEvent::Close => this.close_git(window, cx),
                    // Copied: the view keeps them while the lines show.
                    GitPanelEvent::Diff {
                        folder,
                        path,
                        against,
                    } => this.show_diff(folder.clone(), path.clone(), against.clone(), window, cx),
                    GitPanelEvent::Undoable { text, folder, undo } => {
                        let undo = Undoable::Git {
                            folder: folder.clone(),
                            op: undo.clone(),
                        };
                        // It comes when the action ends, maybe while the user types elsewhere.
                        this.notify_after_git(text, Some(undo), folder, cx);
                    }
                    GitPanelEvent::Undone(op) => this.withdraw_git_undo(op, cx),
                    GitPanelEvent::Refused { text, folder } => {
                        this.notify_after_git(text, None, folder, cx)
                    }
                },
            ),
            cx.subscribe_in(
                &worklist,
                window,
                |this: &mut Workspace, _, ev: &crate::worklist_panel::WorklistEvent, window, cx| {
                    use crate::worklist_panel::WorklistEvent;
                    match ev {
                        WorklistEvent::Close => {
                            this.set_worklist(false, cx);
                            // Never on what is no longer drawn.
                            this.composer.read(cx).focus(window, cx);
                        }
                        WorklistEvent::Open(id) => {
                            this.select(id, window, cx);
                            this.show(Page::Thread, window, cx);
                        }
                        WorklistEvent::Notice { text, undo } => {
                            // Copied: the notice keeps what its Undo applies.
                            let undo = undo
                                .clone()
                                .map(|(list, edits)| Undoable::Worklist { list, edits });
                            this.notify(text, undo, cx);
                        }
                    }
                },
            ),
            cx.subscribe_in(
                &requests,
                window,
                |this: &mut Workspace, _, ev: &crate::requests_panel::RequestsEvent, window, cx| {
                    use crate::requests_panel::RequestsEvent;
                    match ev {
                        RequestsEvent::Close => {
                            this.set_requests(false, cx);
                            this.composer.read(cx).focus(window, cx);
                        }
                        RequestsEvent::Open(id) => {
                            this.select(id, window, cx);
                            this.show(Page::Thread, window, cx);
                        }
                        RequestsEvent::Prepare {
                            project,
                            id,
                            pick,
                            text,
                        } => {
                            this.prepare_request(
                                project.clone(),
                                *id,
                                pick.clone(),
                                text.clone(),
                                window,
                                cx,
                            );
                        }
                        RequestsEvent::Send {
                            project,
                            id,
                            pick,
                            text,
                        } => {
                            this.send_request_now(
                                project.clone(),
                                *id,
                                pick.clone(),
                                text.clone(),
                                window,
                                cx,
                            );
                        }
                        RequestsEvent::Notice(text) => this.notify(text, None, cx),
                    }
                },
            ),
            cx.subscribe_in(
                &browser,
                window,
                |this: &mut Workspace,
                 _,
                 event: &crate::browser_panel::BrowserEvent,
                 window,
                 cx| {
                    match event {
                        crate::browser_panel::BrowserEvent::Close => {
                            this.browser.update(cx, |b, cx| b.set_open(false, cx));
                            this.composer.read(cx).focus(window, cx);
                        }
                    }
                    cx.notify();
                },
            ),
            cx.subscribe_in(
                &bench,
                window,
                |this: &mut Workspace, _, event: &crate::bench_panel::BenchEvent, window, cx| {
                    if matches!(event, crate::bench_panel::BenchEvent::Close) {
                        this.bench.update(cx, |b, cx| b.set_open(false, cx));
                        this.composer.read(cx).focus(window, cx);
                    }
                    // A waiting dialog updates its quiet affordance without taking keyboard focus.
                    cx.notify();
                },
            ),
            // Back to the window, the repository may have moved meanwhile (a commit in a terminal).
            cx.subscribe_in(
                &diff,
                window,
                |this: &mut Workspace, _, ev: &DiffEvent, window, cx| match ev {
                    DiffEvent::Close => this.show(Page::Thread, window, cx),
                    // A comment's field closed: the page's keys again.
                    DiffEvent::Unfocus => {
                        if this.page == Page::Diff {
                            window.focus(&this.page_focus);
                        }
                    }
                },
            ),
            // Whatever changes the page notifies the window: the git panel's mark and the lines'
            // reading follow it (`diff_page`), and the panes' room (the list, the git panel).
            cx.observe(&me, |this: &mut Workspace, _, cx| {
                this.follow_diff(cx);
                this.follow_machine(cx);
                this.follow_meter(cx);
                this.follow_tabs(cx);
            }),
            // The user's keys file left lines out: said once, with the file a click away.
            cx.observe_global::<crate::user_keys::UserKeys>(|this: &mut Workspace, cx| {
                this.follow_keys(cx)
            }),
            cx.observe_window_activation(window, |this: &mut Workspace, window, cx| {
                let active = window.is_window_active();
                this.window_active = active;
                // Back in front: the system's notification left for the user goes (`call_back`),
                // and the user's keys apply as they were saved meanwhile.
                if active {
                    crate::notify::withdraw();
                    crate::user_keys::look(cx);
                    // Back by a way of the system's while a1pa worked behind it (macOS's Cmd+Tab,
                    // Wayland's taskbar): its sign goes.
                    crate::background::back_in_front(cx);
                }
                // The foot's phone code lives only while the window is shown and active.
                this.follow_pairing(cx);
                // The machine's memory in use is read only while the window is active.
                this.follow_load(active, cx);
                this.follow_meter(cx);
                this.meter.update(cx, |m, cx| m.back(cx));
                // Back to the window: the conversation shown is seen (`side_marks`), and the
                // taskbar's badge follows.
                this.follow_looking(cx);
                this.follow_badge(window, cx);
                // A key held while the window went away may never be seen let go.
                this.undo_key.release();
                this.gestures.redo_key.release();
                if !active {
                    this.hints_off(window, cx);
                    this.composer.update(cx, |c, cx| c.set_inverted(false, cx));
                }
                this.notice_seen(active, cx);
                this.update_seen(active, cx);
                this.git.update(cx, |g, cx| g.set_active(active, cx));
                // Back to the window, the TEMP markers of the conversation shown's folders, which
                // an agent or an editor outside may have changed (`unfinished`).
                if active {
                    let m = this.model.read(cx);
                    m.look_unfinished(m.current.as_deref());
                }
                // Back to the window, an account may have been signed in or out meanwhile
                // (docs/CONNECTORS.md §5.2): looked at again, at most once a minute.
                if active
                    && this
                        .accounts_checked
                        .is_none_or(|t| t.elapsed() >= ACCOUNTS_EVERY)
                {
                    this.accounts_checked = Some(Instant::now());
                    this.model.read(cx).engine.check_accounts();
                    // And, while none is set up, the CLIs installed or signed in meanwhile;
                    // and the folders a CLI worked in meanwhile.
                    this.model.update(cx, |m, cx| {
                        m.look_for_clis(cx);
                        m.look_for_worked();
                        m.look_for_editors(cx);
                    });
                }
            }),
            cx.observe(&progress, |_: &mut Workspace, _, cx| cx.notify()),
            cx.subscribe_in(
                &progress,
                window,
                |this: &mut Workspace, _, _: &crate::progress_panel::ProgressEvent, window, cx| {
                    this.progress.update(cx, |p, cx| p.set_open(false, cx));
                    this.composer.read(cx).focus(window, cx);
                    this.follow_tabs(cx);
                    cx.notify();
                },
            ),
            Workspace::watch_edits(cx),
            // A window made narrow or wide again shows the list as that width last had it: the
            // foot's code follows.
            cx.observe_window_bounds(window, |this: &mut Workspace, window, cx| {
                // The panes' room follows the window: tabs below their least size.
                this.viewport = window.viewport_size();
                this.follow_tabs(cx);
                let narrow = window.viewport_size().width < size::NARROW_WINDOW;
                if narrow != this.narrow {
                    this.narrow = narrow;
                }
                // Narrow or wide, short or tall: the foot's code shows or not (`phone_entry`).
                this.follow_pairing(cx);
                // Minimized windows come back by a change of size, in front or not.
                this.follow_meter(cx);
                this.meter.update(cx, |m, cx| m.back(cx));
            }),
            cx.on_focus(&side_focus, window, |this: &mut Workspace, _, cx| {
                this.side_focus_in(cx)
            }),
            cx.on_blur(&side_focus, window, |_: &mut Workspace, _, cx| cx.notify()),
            // Where the user reads, kept for the next run (before the engine writes its files).
            // Any keystroke, a shortcut's too (bindings take theirs before key listeners).
            cx.observe_keystrokes(|this: &mut Workspace, _, window, cx| this.hints_off(window, cx)),
            cx.on_app_quit(|this: &mut Workspace, cx| {
                for p in &this.panes {
                    p.thread.update(cx, |t, cx| t.keep_place(cx));
                }
                async {}
            }),
        ];
        let list_width = Self::kept_list_width(model.read(cx).engine.list_width());
        let mut this = Workspace {
            model,
            thread,
            composer,
            panes: pane_views,
            composer_key: active_key,
            room_beside: None,
            room_took: None,
            conv_drag: None,
            tabs: false,
            viewport: window.viewport_size(),
            pressed_from: None,
            settings,
            settings_nav,

            trash,
            machine,
            meter,
            phone,
            spend,
            pairing: false,
            _pairing_close: None,
            git,
            browser,
            browser_width: size::SIDE_PANEL,
            list_width,
            _list_kept: None,
            progress,
            bench,
            worklist,
            requests,
            diff,
            palette: None,
            _palette_sub: None,
            side: None,
            cli_agent: None,
            side_typed: Default::default(),
            import_pick: None,
            fresh: None,
            create_choice: None,
            export: None,
            fresh_typed: Default::default(),
            page: Page::Thread,
            page_focus: cx.focus_handle(),
            preview: preview::Preview::new(cx),
            sidebar: true,
            sidebar_narrow: false,
            narrow: window.viewport_size().width < size::NARROW_WINDOW,
            side_rows: Vec::new(),
            side_tree: Default::default(),
            side_closed: Default::default(),
            side_selected: None,
            side_list: ListState::new(0, ListAlignment::Top, px(400.)),
            side_held: false,
            side_risen: Default::default(),
            side_tops: Default::default(),
            side_focus,
            side_cursor: None,
            side_open: Default::default(),
            side_more: Default::default(),
            project_icons: Default::default(),
            side_facts: 0,
            badge_facts: 0,
            side_card: None,
            _row_times: None,
            listed_current: None,
            branch_family: Vec::new(),
            row_menu: None,
            notice: None,
            notice_place: Default::default(),
            update_shown: Default::default(),
            _update_end: None,
            undo_armed: false,
            undo_key: notice::OncePerPress::default(),
            gestures: gestures::Gestures::default(),
            keys_told: 0,
            history: nav::History::default(),
            from_analytics: None,
            zones: zones::Zones::new(cx),
            _hint_hold: None,
            _retitle: None,
            git_starts: notice::GitStarts::default(),
            // The engine looks at them once the window shows.
            accounts_checked: Some(Instant::now()),
            window_active: window.is_window_active(),
            side_pulse: 0,
            _side_pulse: None,
            badge: crate::badge::Tally::default(),
            badge_planned: false,
            _midnight: side_order::redraw_at_midnight(cx),
            renaming: None,
            project_rename: None,
            focus: cx.focus_handle(),
            _subs: subs,
            _load: None,
        };
        this.relist(cx);
        this.badge_facts = side_order::badge_facts(this.model.read(cx));
        this.follow_room(cx);
        crate::badge::watch(window);
        this.follow_badge(window, cx);
        this.hear_clicks(window, cx);
        this.follow_load(this.window_active, cx);
        // Focus given before the first frame does not stick: give it after.
        cx.on_next_frame(window, |this, window, cx| {
            this.composer.read(cx).focus(window, cx);
            // The window as it starts: whether the user looks at the conversation shown.
            this.follow_looking(cx);
            this.follow_meter(cx);
            this.meter.update(cx, |m, cx| m.first(cx));
            // The account CLIs and the folders worked in, once the first frame is on its way,
            // never before (AGENTS.md §8).
            this.model.update(cx, |m, cx| {
                m.look_for_clis(cx);
                m.look_for_worked();
                m.look_for_editors(cx);
            });
            // The version installed did not start and this is the one before: said once,
            // calmly (AGENTS.md §3.9: repaired first, then explained).
            if alpaa_engine::versions::put_back() {
                this.notify(alpaa_engine::versions::put_back_said(), None, cx);
            }
            // A newer version already in place (said before this window followed the engine).
            this.follow_update(cx);
            // The user's keys file, read before this window followed it.
            this.follow_keys(cx);
        });
        this
    }
}

impl Focusable for Workspace {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}
