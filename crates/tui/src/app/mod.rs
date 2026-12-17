//! The terminal's state: what the engine told, what the user typed, where they look. It only
//! talks to the engine through a `Port` (AGENTS.md §6), so every state can be built in a test.
//!
//! The engine is the data folder's only one: run here, or by the window (or another terminal)
//! this one is a client of. A conversation open in both shows and moves live in both, and both
//! can write in it. Each has its own composer: a draft the other saved is taken in only if the
//! composer holds nothing it has not saved, once the user pauses; else the composer keeps its
//! text, and its next save keeps both (the rule: `alpaa_engine` drafts).

mod actions;
pub mod adds;
mod agent;
pub mod bench;
pub mod browser;
mod colors;
mod copies;
pub mod decisions;
mod dialog_keys;
mod dictation;
mod drafts;
mod events;
pub mod export;
mod files;
mod fork;
mod fresh;
mod goal;
mod goto;
mod images;
pub mod imports;
mod instance;
pub mod jobs;
mod keys;
pub mod layout;
mod link_list;
mod list;
pub mod machine;
mod mcp;
pub mod mention;
mod models;
mod mouse;
mod open;
mod optimize;
mod overlay;
mod own_editor;
pub mod panel;
mod phone;
mod picker;
mod presets;
mod providers;
mod python;
mod ready;
mod recall;
mod redirects;
mod registry;
mod rest;
mod rooms;
mod scripts;
mod select;
mod server;
mod settings;
mod shells;
mod side;
mod skills;
pub mod slash;
mod start;
pub mod subagent_limits;
mod subagents;
mod switch;
mod synced;
mod tab;
mod tasks;
mod thread;
mod track;
mod unfinished;
mod usage;
mod window;
mod worklists;

use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

use alpaa_core::{Approval, Decision, Mode, Pick};
use alpaa_engine::ConnectorView;
use alpaa_engine::config::TuiTheme;
use alpaa_engine::conversations::Meta;
use alpaa_engine::palette::Signature;
use chrono::NaiveDate;
use ratatui::layout::Rect;

pub use alpaa_engine::side::SideChat;
pub use decisions::{DecisionRow, DecisionsDialog};
pub use export::{ExportDialog, ExportRow};
pub use fresh::FreshDialog;
pub use goal::{GoalDialog, GoalRow};
pub use goto::{EditDialog, GotoDialog, Missed};
pub use imports::ImportPick;
pub use instance::{InstanceDialog, InstanceField};
pub use link_list::LinkList;
pub use list::{UNDO, Undo};
pub use mcp::McpDialog;
pub use models::{SPEED_KEY, STEP_BACK_KEY, STEP_KEY};
pub use overlay::{
    Action, Entry, Modes, Overlay, Palette, PickRow, Picker, Signatures, mode_detail, mode_label,
};
pub use phone::PhoneDialog;
pub use presets::{PresetEdit, PresetsDialog};
pub use providers::{Providers, provider_runs};
pub use ready::{
    Choice as ReadyChoice, Field as ReadyField, Open as ReadyOpen, ReadyDialog, Value as ReadyValue,
};
pub use recall::RecallDialog;
pub use redirects::{RedirectStep, RedirectsDialog, targets as redirect_targets};
pub use registry::RegistryDialog;
pub use scripts::{ScriptAct, ScriptsDialog};
pub use select::{Selection, Spot};
pub use server::{ServerDialog, ServerField, ServerForm, rows as server_rows};
pub use settings::{Line as SettingLine, SettingsDialog};
pub use shells::{CHOICES, Shells};
pub use side::SideDialog;
pub use skills::SkillsDialog;
pub use subagents::AgentDialog;
pub use switch::{SwitchDialog, SwitchRow, pct, rows as switch_rows};
pub use thread::{Asked, Scroll, Thread};
pub use unfinished::UnfinishedList;
pub use usage::{AnalyticsDialog, UsageDialog};
pub use worklists::{More, WorklistsDialog, Writes};

use crate::composer::Composer;
use crate::items::{self, Family};
use crate::port::Port;

/// Messages loaded at a time.
pub const PAGE: u64 = 200;
/// How often a conversation another process holds is tried again, while the user waits on it
/// (one engine runs per data folder: that happens only beside a run that could not claim it).
const RETRY: Duration = Duration::from_secs(3);
/// How long a draft waits before it goes to the engine: a burst of keys (a paste) is one write.
const SAVE: Duration = Duration::from_millis(300);
/// What comes on its own never lands in the composer while the user types (AGENTS.md §3,
/// "Focus"): it waits for this pause.
pub const TYPING: Duration = Duration::from_millis(1500);
/// The answers an approval card offers, in their order on it.
pub const ANSWERS: [Decision; 3] = [Decision::Allow, Decision::AllowTurn, Decision::Deny];
/// How often what shows a turn at work moves.
pub const FRAME: Duration = Duration::from_millis(100);
/// How often the settings' colors are looked at (the window may change them).
const LOOK: Duration = Duration::from_secs(1);
/// How long a colors setting changed here is kept while the settings still say otherwise.
const LOOK_ASKED: Duration = Duration::from_secs(5);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Focus {
    Composer,
    List,
    /// The approval the coding agent waits on, at the end of the thread.
    Approval,
}

/// Where things were drawn last: for the mouse, and for the page keys.
#[derive(Clone, Debug, Default)]
pub struct Areas {
    pub list: Rect,
    pub thread: Rect,
    /// The list's rows on screen and the conversation each one opens.
    pub rows: Vec<(u16, String)>,
    /// The composer's text width (its wrapping, for up and down).
    pub composer_width: usize,
    /// The approval card's answers on screen, in `ANSWERS` order.
    pub answers: Vec<Rect>,
    /// The thread's links on screen, with their targets (shared with the rendered lines): Ctrl
    /// and a click opens one.
    pub links: Vec<(Rect, std::sync::Arc<str>)>,
    /// The thread's links drawn this frame, also under a dialog (where `links` are the
    /// dialog's): what the palette's "Open a link" offers.
    pub thread_links: Vec<(Rect, std::sync::Arc<str>)>,
    /// The thread's line at the top of its area (its lines as drawn, item after item), each row's
    /// piece and line there (a buffer kept from frame to frame), and whether a selection shows:
    /// where a selection starts, and whether Ctrl+C copies it.
    pub thread_top: usize,
    pub thread_rows: Vec<(Option<u64>, usize)>,
    /// The thread's width when last drawn: another one cuts its lines elsewhere.
    pub thread_width: u16,
    pub selection_shown: bool,
    /// The dialog open, and its rows on screen with what each one chooses.
    pub dialog: Rect,
    pub dialog_rows: Vec<(u16, usize)>,
    /// The dialog's places that choose something on a row shared with others (the model's
    /// panel), and what each one chooses.
    pub dialog_spots: Vec<(Rect, usize)>,
    /// The model's name on the composer's card: a click opens its panel.
    pub model_at: Rect,
}

pub struct App<P: Port> {
    pub port: P,
    pub list: Vec<Meta>,
    /// The list's projects: each folder's, and what the user said of them.
    pub projects: alpaa_engine::projects::Projects,
    /// The scheduled tasks, as the engine last told them (`tasks`).
    pub schedules: Vec<alpaa_engine::schedules::Schedule>,
    /// The work lists, as the engine last told them (`worklist`).
    pub worklists: Vec<alpaa_engine::worklists::List>,
    /// An item verified, said in the status line a moment (`worklist`).
    pub worklist_line: Option<(String, Instant)>,
    /// A conversation's export is being made or written: said under the composer until it is.
    pub exporting: bool,
    /// Where the export on its way is saved (None: it is copied).
    pub export_file: Option<std::path::PathBuf>,
    pub connectors: Vec<ConnectorView>,
    pub default_pick: Option<Pick>,
    /// The starred and hidden models, as the picker orders them (read with the settings).
    pub order: alpaa_engine::config::Config,
    pub current: Option<String>,
    pub threads: HashMap<String, Thread>,
    /// What the user typed and has not sent, by conversation: current to the keystroke (the
    /// engine keeps it on disk a moment later).
    pub drafts: HashMap<String, Composer>,
    pub focus: Focus,
    /// The list beside the thread, on a screen wide enough (Ctrl+B).
    pub list_shown: bool,
    /// The row highlighted in the list (`listed`).
    pub list_sel: usize,
    /// The list's sections opened or closed here (else as each starts); after how many days
    /// without activity a conversation is settled, and how the list is laid out (the settings',
    /// read with the colors).
    pub side_open: HashMap<alpaa_engine::sections::Section, bool>,
    /// The projects whose "Show more" is open, while the terminal runs.
    pub side_more: std::collections::HashSet<std::path::PathBuf>,
    pub put_away_days: u32,
    pub grouping: alpaa_engine::sections::Grouping,
    /// How a thread shows its turns (the settings', read with the colors; one chosen here holds
    /// until the settings say it too, a few seconds at most), and the first turn seen at work in
    /// the conversation shown (its id, its opener): it and every turn after it stay whole until
    /// it shows again (`fold::whole_from`).
    pub thread_view: alpaa_engine::fold::ThreadView,
    pub thread_view_asked: Option<(alpaa_engine::fold::ThreadView, Instant)>,
    /// On a screen of its own, or in the terminal's own scrollback (`layout`).
    pub layout: layout::Layout,
    pub fold_whole: Option<(String, u64)>,
    /// The turns' steps shown unfolded, each call and what it changed (Ctrl+O): the thread has
    /// no cursor to unfold one turn alone, as a terminal has no pointer to click one.
    pub steps_open: bool,
    /// The side chats as the engine told them, by conversation (`side`).
    pub sides: HashMap<String, SideChat>,
    /// The briefs of a fresh start as the engine told them, by conversation (`fresh`), and what
    /// the user typed in one, kept as typed until the new conversation starts.
    pub briefs: HashMap<String, alpaa_engine::fresh::Brief>,
    pub fresh_typed: HashMap<String, String>,
    /// What Ctrl+Z undoes, and when it was done (`list::UNDO`).
    undo: Option<(Undo, Instant)>,
    /// A banked reset counting down (its account, since when): its own slot, so typing or
    /// another undo never takes it away; only Ctrl+Z does (`usage`).
    reset_wait: Option<(String, Instant)>,
    /// The Analytics dialog as it was when a conversation was opened from it: opened again, it
    /// comes back so (its period, its order, its row).
    analytics_kept: Option<crate::app::AnalyticsDialog>,
    /// What spending a banked reset came to, and when it was said (`usage`).
    reset_line: Option<(String, Instant)>,
    /// The account CLIs found on the machine while no connector is set up (None: not known yet),
    /// and when they were last looked for.
    pub found: Option<Vec<alpaa_engine::detect::Cli>>,
    found_at: Option<Instant>,
    /// What a1pa saw of each connector's program (its diagnostic), by connector, read when its
    /// provider is highlighted in the providers' dialog: None, one with no program.
    pub programs: HashMap<String, Option<alpaa_engine::providers::seen::Seen>>,
    pub overlay: Option<Overlay>,
    /// The settings' dialog, kept aside while a dialog it opened shows: its Escape comes
    /// back to it (`settings`).
    pub settings_back: Option<SettingsDialog>,
    pub subagent_limits: Option<(String, alpaa_engine::subchats::limits::Status)>,
    pub bench: bench::BenchState,
    /// Requests in flight, keyed by the source conversation to suppress repeated gestures.
    python_switches: HashSet<String>,
    subagent_limits_asked: u64,
    subagent_limits_at: Option<Instant>,
    /// What the coding agents wait on the user for, by conversation, in the order asked.
    pub approvals: HashMap<String, Vec<Approval>>,
    /// The answer highlighted on the card shown (an index in `ANSWERS`).
    pub choice: usize,
    /// The mode a conversation that names none works in.
    pub default_mode: Mode,
    /// When the screen started, and now: what moves while a turn runs.
    pub started: Instant,
    pub now: Instant,
    /// The approval card on screen and when it came up (its keys wait a moment).
    pub card_since: Option<(String, Instant)>,
    /// The card on screen once it showed 1.5 s without a keystroke since it came up: a message
    /// sent answers it from then on (AGENTS.md §3, "Focus").
    card_armed: Option<String>,
    /// The cards a send held back for its files answers, decided when Enter was pressed, with
    /// the conversation it goes to; a keystroke since forgets them.
    card_decided: Option<(String, Vec<String>)>,
    /// Dark or light (the window's setting) and the terminal's colors setting, as they stand.
    pub look: crate::look::Look,
    /// The colors setting changed here, until the settings say so too.
    look_asked: Option<(TuiTheme, Instant)>,
    /// The interfaces' theme and language changed here, until the settings say so too.
    theme_asked: Option<(alpaa_engine::config::ThemeChoice, Instant)>,
    language_asked: Option<(alpaa_engine::lang::LanguageChoice, Instant)>,
    /// The interfaces' language as the settings said it last (the one spoken, unless a capture
    /// fixed one).
    pub language: alpaa_engine::lang::LanguageChoice,
    /// What was found of the terminal and the system, for the colors.
    pub setup: crate::look::Setup,
    /// What the screen's loop asks next: the terminal's colors, the system's appearance.
    pub asks: crate::look::Asks,
    next_look: Instant,
    /// The signature color, as it stands (the settings', or the one just chosen here).
    pub signature: Signature,
    /// The signature chosen here, until the settings say so too.
    signature_asked: Option<(Signature, Instant)>,
    /// The automatic switch, as it stands (the settings', or as just changed here), and when
    /// it was changed here, until the settings say so too (`switch`).
    pub switch: alpaa_engine::config::SwitchConfig,
    switch_asked: Option<Instant>,
    /// Permanent model redirects as known here (or just edited here), until the host confirms.
    pub redirects: Vec<alpaa_engine::redirect::ModelRedirect>,
    redirects_asked: Option<Instant>,
    /// The skills and their states in the conversation shown, as last read (`skills`), and the
    /// number of the last read asked for: an answer to an earlier one is dropped.
    pub skills: alpaa_engine::skills::Skills,
    pub skills_asked: u64,
    /// The user's MCP servers for the conversation shown, as last read (None: not read yet),
    /// and the number of the last read asked (`mcp`).
    pub mcp: Option<alpaa_engine::user_mcp::McpList>,
    pub mcp_asked: u64,
    /// The number of the history's latest look (`recall`): an earlier answer is dropped.
    pub recall_asked: u64,
    /// The number of the latest look of the messages to go to (`goto`); what was typed in the
    /// edit of a message left with Escape, by conversation (its message's first id, the words).
    pub goto_asked: u64,
    pub edits_typed: HashMap<String, (u64, String)>,
    /// Going round the conversation's recent models (Alt+M, `actions`).
    recent_cycle: alpaa_engine::recent::Cycle,
    pub quit: bool,
    pub areas: Areas,
    /// Today, for the list's date groups; now, for the waits (ms since the epoch).
    pub today: NaiveDate,
    pub now_ms: i64,
    /// The engine's host is another build of a1pa (its own): said in one line until it goes.
    pub other_build: Option<String>,
    /// The version installed did not start and this is the one before: said on the status line
    /// until the first key (`alpaa_engine::versions`).
    pub put_back: bool,
    /// Git Bash, under the agents' shell in its dialog (`alpaa_engine::own_git`).
    pub git_bash: alpaa_engine::own_git::GitBash,
    /// A newer version of a1pa is in place: the status line says to start it again.
    pub update_ready: bool,
    /// This terminal hosts the engine (else the window does): what starting again means.
    pub hosting: bool,
    next_retry: Instant,
    /// Drafts changed since they last went to the engine, and when they go.
    dirty: HashSet<String>,
    next_save: Option<Instant>,
    /// Each composer's text as the engine last had it from this terminal (saved, or taken in).
    saved: HashMap<String, String>,
    /// Drafts another front end saved, waiting for the user to pause.
    drafted: HashMap<String, String>,
    typed_at: Option<Instant>,
    /// The pairing is held open on the engine: the phone's dialog shows (`phone`).
    pairing_held: bool,
    /// The turns that ended in a conversation not shown here (`alpaa_engine::unseen`).
    pub seen: alpaa_engine::unseen::Seen,
    /// Last branch the user chose per family (family root to branch id), kept for this run so
    /// opening a family row returns to that branch instead of a sibling updated in the background.
    chosen_branches: HashMap<String, String>,
    /// Files being kept for a conversation's draft, and the conversation where one could not
    /// be, until the next join (`files`).
    joining: HashMap<String, usize>,
    pub join_failed: Option<String>,
    /// The conversation where the editor's selection was asked and nothing came, and why,
    /// until the next join or send (`files`).
    pub editor_miss: Option<(String, alpaa_engine::editor::Miss)>,
    /// A line that tells under the field (why the last `/wake` set nothing, a preset saved),
    /// until the next such line or the next send.
    pub said_line: Option<std::borrow::Cow<'static, str>>,
    /// What the user asked of their own editor (Alt+E), for the screen's loop, which holds the
    /// terminal (`own_editor`).
    pub outside: Option<crate::own_editor::Ask>,
    /// A draft's file left open in the user's editor (it came back at once): its conversation
    /// and the file, whose text the next Alt+E takes.
    outside_open: Option<(String, std::path::PathBuf)>,
    /// The terminal has the focus (as its focus events say; true until one says otherwise).
    pub term_focused: bool,
    /// The terminal shows notifications (`tab::shows_notifications`, told by the screen's
    /// loop): the moments that call the user back are kept only then.
    pub term_calls: bool,
    /// The approvals a notification already told (a relink tells them again): told once.
    asked_told: HashSet<String>,
    /// The conversations the user sent a message to from this terminal in this run: theirs to
    /// call back for, and the tab's (`tab`).
    sent_here: HashSet<String>,
    /// The moments that may call the user back, each with when it is due (`tab`).
    calls: Vec<(String, alpaa_engine::notify::Moment, Instant)>,
    /// What waits for a conversation's end to come back, asked under a window (`window`).
    after_end: Option<(String, window::AfterEnd)>,
    /// Where the launch options asked to open, until the list holds it or the user acts first
    /// (`start`).
    pub start: Option<crate::launch::Start>,
    /// The list is the engine's: hosting, or a client linked to its host (`start`).
    pub list_told: bool,
    /// The fresh conversation opened at start for want of any (a client not linked yet): never
    /// the conversation used last.
    pub fresh_start: Option<String>,
    /// The background work's output that shows in the dock (`jobs`).
    pub jobs: jobs::JobsState,
    /// What a conversation took since it began, as last read (the context dialog's head).
    pub used: Option<(String, alpaa_engine::tally::Used)>,
    /// The list of `/` commands above the field (`slash`).
    pub slash: slash::Slash,
    /// The list of conversations at `@` (`mention`).
    pub mention: mention::Mention,
    /// The conversation the editor is being read for, while it is (`files`).
    pub editor_reading: Option<String>,
    /// Where the terminal's dictation is (`dictation`).
    dictating: dictation::Dictating,
    /// The conversation another one's context is read for, while it is; the one where the
    /// conversation picked had no messages, until the next join (`adds`).
    pub context_reading: Option<String>,
    pub context_empty: Option<String>,
    /// What `/issue` says on the status line of a conversation (its id): an issue or a pull
    /// request being read, or why it could not be.
    pub forge_said: Option<(String, String)>,
    /// The folders a CLI last worked in on this machine, offered in the folders' dialog after
    /// a1pa's own recent ones (`alpaa_engine::import::worked`).
    pub worked_in: Vec<std::path::PathBuf>,
    /// What "Optimize the instructions" offers in the conversation shown, as last asked, and
    /// the line it said in a conversation (`optimize`).
    instructions: Option<(String, alpaa_engine::optimize::Instructions)>,
    /// The conversations whose palette was opened this run: the action's quiet line has told
    /// where it is, and goes (calm first, AGENTS.md §3).
    offer_seen: std::collections::HashSet<String>,
    optimize_line: Option<(String, String)>,
    /// What "Work in a copy" says in the status line of a conversation (its id), until a send.
    copy_line: Option<(String, String)>,
    /// What the last sync with no gesture of a conversation's repository came to (its id), in
    /// its status line until a send (`synced`).
    sync_line: Option<(String, alpaa_engine::git_sync::SyncSaid)>,
    /// The projects' scripts as they run, as the host told them (`alpaa_engine::scripts`); what
    /// the conversation shown declares, and the output that shows (`scripts`).
    pub(crate) script_runs: Vec<alpaa_engine::scripts::Run>,
    /// Each linked folder's TEMP markers as the host told them (`alpaa_engine::unfinished`), none
    /// kept for a folder that has none.
    pub(crate) unfinished:
        std::collections::HashMap<std::path::PathBuf, alpaa_engine::unfinished::Marks>,
    pub scripts: scripts::ScriptsState,
    /// The machine's memory in use, read every few seconds (`machine`).
    pub load: machine::LoadState,
    /// A send made while files were still being kept: its conversation, and whether it goes
    /// now; it goes once the last is kept (`files`).
    pub send_when_joined: Option<(String, bool)>,
    /// Text selected with the mouse in the thread; what was copied and waits for the screen's
    /// loop to reach the clipboards, and when the last copy was made (`select`).
    pub selection: Option<Selection>,
    pub copied: Option<String>,
    copied_at: Option<Instant>,
}

impl<P: Port> App<P> {
    pub fn new(port: P, list: Vec<Meta>, connectors: Vec<ConnectorView>) -> App<P> {
        let default_pick = port.default_pick();
        let default_mode = port.default_mode();
        let put_away_days = port.put_away_days();
        let grouping = port.list_grouping();
        let thread_view = port.thread_view();
        let inline = port.tui_inline();
        let order = port.model_order();
        let switch = port.switch();
        let redirects = port.redirects();
        let look = port.look();
        let signature = port.signature();
        let language = port.language();
        let (now_ms, today) = port.wall_clock();
        let now = Instant::now();
        let mut app = App {
            port,
            list,
            projects: Default::default(),
            schedules: Vec::new(),
            worklists: Vec::new(),
            worklist_line: None,
            exporting: false,
            export_file: None,
            connectors,
            default_pick,
            order,
            current: None,
            threads: HashMap::new(),
            drafts: HashMap::new(),
            focus: Focus::Composer,
            list_shown: true,
            list_sel: 0,
            side_open: HashMap::new(),
            side_more: Default::default(),
            put_away_days,
            grouping,
            thread_view,
            thread_view_asked: None,
            layout: layout::Layout::new(inline),
            fold_whole: None,
            steps_open: false,
            sides: HashMap::new(),
            briefs: HashMap::new(),
            fresh_typed: HashMap::new(),
            undo: None,
            reset_wait: None,
            analytics_kept: None,
            reset_line: None,
            found: None,
            programs: HashMap::new(),
            found_at: None,
            overlay: None,
            settings_back: None,
            subagent_limits: None,
            bench: bench::BenchState::default(),
            python_switches: Default::default(),
            subagent_limits_asked: 0,
            subagent_limits_at: None,
            approvals: HashMap::new(),
            choice: 0,
            default_mode,
            started: now,
            now,
            card_since: None,
            card_armed: None,
            card_decided: None,
            look,
            look_asked: None,
            theme_asked: None,
            language_asked: None,
            language,
            setup: crate::look::Setup::default(),
            asks: crate::look::Asks::default(),
            next_look: now + LOOK,
            signature,
            signature_asked: None,
            switch,
            switch_asked: None,
            redirects,
            redirects_asked: None,
            skills: Default::default(),
            skills_asked: 0,
            mcp: None,
            mcp_asked: 0,
            recall_asked: 0,
            goto_asked: 0,
            edits_typed: HashMap::new(),
            recent_cycle: Default::default(),
            quit: false,
            areas: Areas::default(),
            today,
            now_ms,
            other_build: None,
            put_back: false,
            git_bash: Default::default(),
            update_ready: false,
            hosting: false,
            next_retry: now + RETRY,
            dirty: HashSet::new(),
            next_save: None,
            saved: HashMap::new(),
            drafted: HashMap::new(),
            typed_at: None,
            pairing_held: false,
            seen: Default::default(),
            chosen_branches: HashMap::new(),
            joining: HashMap::new(),
            join_failed: None,
            editor_miss: None,
            said_line: None,
            outside: None,
            outside_open: None,
            term_focused: true,
            term_calls: false,
            asked_told: HashSet::new(),
            sent_here: HashSet::new(),
            calls: Vec::new(),
            after_end: None,
            jobs: Default::default(),
            used: None,
            slash: slash::Slash::default(),
            mention: mention::Mention::default(),
            editor_reading: None,
            dictating: dictation::Dictating::default(),
            context_reading: None,
            forge_said: None,
            worked_in: Vec::new(),
            context_empty: None,
            instructions: None,
            optimize_line: None,
            copy_line: None,
            sync_line: None,
            script_runs: Vec::new(),
            unfinished: Default::default(),
            scripts: Default::default(),
            load: Default::default(),
            offer_seen: std::collections::HashSet::new(),
            send_when_joined: None,
            selection: None,
            copied: None,
            copied_at: None,
            start: None,
            list_told: false,
            fresh_start: None,
        };
        // The last conversation used, as the window does; none: a fresh one.
        match app.families().first().map(|f| f.latest.id.clone()) {
            Some(id) => app.select(&id),
            None => {
                app.new_conversation();
                // Copied: the id, to tell it from the conversation used last once the list comes.
                app.fresh_start = app.current.clone();
            }
        }
        app.look_for_clis(now);
        app
    }

    pub fn families(&self) -> Vec<Family> {
        items::families(&self.list)
    }

    pub fn meta(&self, id: &str) -> Option<&Meta> {
        self.list.iter().find(|m| m.id == id)
    }

    /// Remembers `id` as the active branch of its family for this run.
    pub(super) fn remember_branch(&mut self, id: &str) {
        let Some(root) = items::root_of(&self.list, id) else {
            return;
        };
        if self.chosen_branches.get(root).map(String::as_str) == Some(id) {
            return;
        }
        // Owned: the map outlives the list snapshot (at most one pair per family visited).
        self.chosen_branches
            .insert(root.to_string(), id.to_string());
    }

    /// Which branch of `family` a list row, key, or palette entry represents and opens.
    pub fn family_member<'a>(&self, family: &'a Family) -> &'a String {
        items::pick_member(
            family,
            self.current.as_deref(),
            self.chosen_branches.get(&family.root).map(String::as_str),
            |m| self.threads.get(m).is_some_and(|t| t.at_work()),
            self.seen.worst(family.members.iter()).map(|(m, _)| m),
        )
    }

    /// Metadata of the branch `family_member` picks for `family`, falling back to `family.latest`.
    pub fn family_meta<'a>(&'a self, family: &'a Family) -> &'a Meta {
        self.meta(self.family_member(family))
            .unwrap_or(&family.latest)
    }

    /// One conversation per family, the branch its row shows and opens (`family_member`), in
    /// the list's order: what the palette offers, filters, and opens.
    pub fn family_rows(&self) -> Vec<Meta> {
        // Allocated: one row per family, built when the palette reads them. A family of one
        // gives its own meta; only one with branches looks its shown member up (cloned: the row
        // outlives the borrow of the list).
        self.families()
            .into_iter()
            .map(|f| match f.members.len() {
                1 => f.latest,
                _ => self.family_meta(&f).clone(),
            })
            .collect()
    }

    pub fn thread(&self) -> Option<&Thread> {
        self.current.as_ref().and_then(|id| self.threads.get(id))
    }

    fn thread_mut(&mut self) -> Option<&mut Thread> {
        let id = self.current.clone()?;
        self.threads.get_mut(&id)
    }

    pub fn composer(&self) -> Option<&Composer> {
        self.current.as_ref().and_then(|id| self.drafts.get(id))
    }

    /// What the conversation shown runs on.
    pub fn pick(&self) -> Option<Pick> {
        self.current
            .as_ref()
            .and_then(|id| self.meta(id))
            .and_then(|m| m.pick.clone())
            .or_else(|| self.default_pick.clone())
    }

    /// Whether something on screen shows a turn at work (it moves, one step per `FRAME`).
    pub fn animating(&self) -> bool {
        // The status line's, for the conversation shown; the list's, while the list shows. Still
        // under reduced motion: nothing to draw again.
        !self.setup.still
            && (self.thread().is_some_and(Thread::running)
                || (self.areas.list.width > 0 && self.threads.values().any(Thread::at_work)))
    }

    /// The step of what moves, now.
    pub fn frame(&self) -> usize {
        (self.now.saturating_duration_since(self.started).as_millis() / FRAME.as_millis()) as usize
    }

    /// The messages of the conversation shown that wait: behind its turn, or while another
    /// process holds it.
    pub fn queue(&self) -> Vec<String> {
        self.current
            .as_ref()
            .and_then(|id| self.meta(id))
            .map(|m| m.queue.iter().map(|q| q.text.clone()).collect())
            .unwrap_or_default()
    }
}

#[cfg(test)]
pub(crate) mod tests;
#[cfg(test)]
mod tests_branches;
#[cfg(test)]
pub(crate) mod tests_dictation;
#[cfg(test)]
mod tests_import;
#[cfg(test)]
mod tests_models;
#[cfg(test)]
mod tests_phone;
#[cfg(test)]
mod tests_recent;
#[cfg(test)]
mod tests_scripts;
#[cfg(test)]
mod tests_server;
#[cfg(test)]
mod tests_slash;
