//! What the terminal asks of the engine (AGENTS.md §6: commands to the engine, events back). A
//! trait, so the screen's state can be driven in tests without an engine; `FrontPort` is the
//! real one: the data folder's one engine, run here or by the front end that hosts it (the
//! window, another terminal), through `alpaa_engine::host::Front`. Nothing here waits on the
//! engine: a search's answer, a queued message taken back, come back through `Msg`.

mod front;
mod reads;

use alpaa_core::{Decision, Mode, Pick};
use alpaa_engine::EngineEvent;
use alpaa_engine::clip::{Clip, Pasted};
use alpaa_engine::config::{AgentShell, ConnectorConfig, ConnectorKind, TuiTheme};
use alpaa_engine::conversations::{Attachment, Meta};
use alpaa_engine::detect::Cli;
use alpaa_engine::host::LinkState;
use alpaa_engine::palette::Signature;
use alpaa_engine::search::Found;

pub use front::FrontPort;

/// What reaches the screen's loop: the terminal's input, the engine's events, where the link to
/// the engine stands, a search's answer.
pub enum Msg {
    Term(crossterm::event::Event),
    Engine(Box<EngineEvent>),
    Link(LinkState),
    Found {
        query: String,
        found: Found,
    },
    /// The children of conversation `parent` the host tidied out of its track (`Port::tidy`):
    /// offered back for a moment.
    Tidied {
        parent: String,
        ids: Vec<String>,
    },
    /// What a conversation took since it began (None: it can't be read).
    Used {
        id: String,
        used: Option<alpaa_engine::tally::Used>,
    },
    /// The end of a background job's output, as its CLI keeps it (None: it can't be read).
    JobOutput {
        id: String,
        job: String,
        out: Option<String>,
    },
    /// The terminal's input closed: nothing more can be typed.
    InputGone,
    /// The terminal told its background and text colors (asked again, or late).
    Colors((crate::theme::Rgb, crate::theme::Rgb)),
    /// The system's appearance, read off the drawing thread: dark or not, if it says.
    SystemDark(Option<bool>),
    /// The account CLIs found on the machine (`Port::found_clis`).
    Clis(Vec<Cli>),
    /// The folders a CLI last worked in on this machine (`Port::worked_in`).
    Worked(Vec<std::path::PathBuf>),
    /// The skills and their states in the conversation shown, answering the read of that number
    /// (`Port::read_skills`).
    Skills(u64, alpaa_engine::skills::Skills),
    /// What the clipboard brought to a paste into conversation `id` (`Port::read_clipboard`).
    Clipboard {
        id: String,
        pasted: Pasted,
    },
    /// What the editor open beside a1pa has selected, read for conversation `id`
    /// (`Port::read_editor`): what to join, or why nothing.
    Editor {
        id: String,
        picked: Result<Vec<Clip>, alpaa_engine::editor::Miss>,
    },
    /// The user's prompt templates, read (`Port::read_templates`).
    Templates(Vec<alpaa_engine::slash::Template>),
    /// What a1pa sees of connector `id`'s program (`Port::program_seen`); None: it has none.
    Seen {
        id: String,
        seen: Option<alpaa_engine::providers::seen::Seen>,
    },
    /// Another conversation's memory, read to join conversation `id`'s draft
    /// (`Port::context`); None: it says nothing yet.
    Context {
        id: String,
        taken: Option<alpaa_engine::plus::context::Taken>,
    },
    /// An issue or a pull request read to join conversation `id`'s draft (`Port::forge_item`):
    /// its file's name and text, or why not; None: the host did not answer.
    ForgeItem {
        id: String,
        read: Option<Result<(String, String), alpaa_engine::forge::ForgeError>>,
    },
    /// Files joined to a conversation's draft, kept (`Port::join`), and how many could not be.
    Joined {
        id: String,
        files: Vec<Attachment>,
        failed: usize,
    },
    /// What "Optimize the instructions" offers in conversation `id` (`Port::instructions`), the
    /// work started from it (`Port::optimize`), its files put back (`Port::optimize_undo`).
    Instructions {
        id: String,
        found: alpaa_engine::optimize::Instructions,
    },
    Optimized {
        id: String,
        started: Result<String, alpaa_engine::optimize::Refused>,
    },
    OptimizeUndone {
        id: String,
        done: Result<alpaa_engine::optimize::Undone, alpaa_engine::optimize::Refused>,
    },
    /// The room to show (`Port::room_open`, `Port::room_new`); None: the conversation is in none.
    RoomOpened(Option<String>),
    /// What came of "Always" (`Port::always`).
    Always(Result<alpaa_engine::questions::always::Rule, alpaa_engine::questions::always::Refused>),
    /// The Analytics asked (`Port::analytics`).
    Analytics(Box<alpaa_engine::tally::Analytics>),
    /// The ACP registry read, or why not (`Port::registry`).
    Registry(Result<Vec<alpaa_engine::agents::registry::Listed>, String>),
    /// The list of what the import knows of, as it is read (`Port::import_list`).
    Listing(Box<alpaa_engine::import::Listing>),
    /// What the terminal's dictation says (`Port::dictation`).
    Heard(alpaa_engine::dictation::Heard),
}

pub trait Port {
    /// The terminal's dictation, with the microphone of this machine, made at its first use
    /// (the terminal asks for it before the first key); what it says comes back as
    /// `Msg::Heard`. None: it could not be made.
    fn dictation(&self) -> Option<&alpaa_engine::dictation::Dictation> {
        None
    }
    fn open(&self, id: &str);
    fn load(&self, id: &str, from: u64, to: u64);
    /// A new conversation tied to `folders` (none: none), shown at once (the engine makes it as
    /// soon as one is reached).
    fn create_in(&self, folders: Vec<std::path::PathBuf>) -> Option<Meta>;
    fn send(&self, id: &str, text: String, files: Vec<Attachment>);
    fn send_now(&self, id: &str, text: String, files: Vec<Attachment>);
    /// Carries out the plan a turn in Plan answered (`alpaa_engine::plus::plan`).
    fn run_plan(&self, id: &str);
    /// Keeps what a paste or a drop joins, off the screen's thread; the attachments come back
    /// as `Msg::Joined`.
    fn join(&self, id: &str, clips: Vec<Clip>);
    /// Reads the system's clipboard off the screen's thread (a program may hold it, or draw its
    /// picture only when asked); what it brings comes back as `Msg::Clipboard`.
    fn read_clipboard(&self, id: &str);
    /// Reads what the editor open beside a1pa has selected, for a conversation working in
    /// `folders`, off the screen's thread; it comes back as `Msg::Editor`.
    fn read_editor(&self, id: &str, folders: Vec<std::path::PathBuf>);
    /// Reads the user's prompt templates, for a conversation in `folders`; they come back as
    /// `Msg::Templates`.
    fn read_templates(&self, folders: Vec<std::path::PathBuf>);
    /// Conversation `from`'s memory in `shape`, read off the screen's thread for conversation
    /// `id`; it comes back as `Msg::Context`.
    fn context(&self, id: &str, from: &str, shape: alpaa_engine::plus::context::Shape);
    /// What a1pa sees of connector `id`'s program, read off the screen's thread; it comes back
    /// as `Msg::Seen`.
    fn program_seen(&self, id: &str);
    /// Issue or pull request `number` of `folder`'s forge, read to join conversation `id`'s
    /// draft, off the screen's thread; it comes back as `Msg::ForgeItem`.
    fn forge_item(&self, id: &str, folder: std::path::PathBuf, number: u64);
    /// The folders a conversation works in: one added, one untied, all at once.
    fn add_folder(&self, id: &str, folder: std::path::PathBuf);
    fn remove_folder(&self, id: &str, folder: std::path::PathBuf);
    fn set_folders(&self, id: &str, folders: Vec<std::path::PathBuf>);
    fn rename(&self, id: &str, title: String);
    /// The next message with these words is a command of the conversation's CLI.
    fn command_next(&self, id: &str, text: &str);
    /// The files joined to a conversation's draft from now on (a new order, one brought back).
    fn attach(&self, id: &str, files: Vec<Attachment>);
    /// Files joined to a conversation's draft, after those it lists; one taken out of it.
    fn add_files(&self, id: &str, files: Vec<Attachment>);
    fn remove_file(&self, id: &str, file: &str);
    /// Queued message `q` (its id) sent now; nothing if it already left.
    fn send_queued(&self, id: &str, q: u64);
    /// Queued message `q` taken back to be edited: its text now, or None, and then it comes back
    /// on its own as `EngineEvent::Draft` once the engine answers (nothing if it already left);
    /// its files come back as `Msg::Joined`.
    fn unqueue(&self, id: &str, q: u64) -> Option<String>;
    fn stop(&self, id: &str);
    fn set_draft(&self, id: &str, text: String);
    fn set_pick(&self, id: &str, pick: Pick);
    /// Looks for `query` in the messages; the answer comes back as `Msg::Found`.
    fn search(&self, query: &str);
    fn login(&self, connector: ConnectorConfig);
    /// Adds a connector (a server of the user's own: its models are read at once).
    fn add_connector(&self, connector: ConnectorConfig);
    fn default_pick(&self) -> Option<Pick>;
    /// How freely the conversation's coding agent acts; None: as the settings say.
    fn set_mode(&self, id: &str, mode: Option<Mode>);
    /// The agent's own profile for the conversation; None: the agent's default.
    fn set_profile(&self, id: &str, profile: Option<String>);
    /// A preset applied to conversation `id` (None: to new ones), and its choice saved as one
    /// (`alpaa_engine::presets`).
    fn apply_preset(&self, id: Option<&str>, name: &str);
    fn save_preset(&self, id: Option<&str>);
    /// A connector's own settings (`alpaa_engine::instance`).
    fn edit_instance(&self, id: &str, edit: alpaa_engine::instance::InstanceEdit);
    /// The user's answer to one of the coding agent's approvals (the first answer counts).
    fn answer(&self, id: &str, approval: &str, decision: Decision);
    /// The user's answers to the agent's questions (`alpaa_engine::questions`): one question,
    /// every recommendation at once, one told to the agent opened again; and the conversation's
    /// Auto mode (None: as the settings say), and the settings' own.
    fn answer_question(&self, id: &str, n: u32, k: usize, answer: alpaa_core::Answer);
    fn accept_questions(&self, id: &str, sets: &[u32]);
    fn change_question(&self, id: &str, n: u32, k: usize);
    /// "Always": the answer written as a rule in the folder's instructions file; what came of it
    /// comes back as `Msg::Always`. Its undo takes the rule back out.
    fn always(&self, id: &str, n: u32, k: usize);
    /// Rooms (`alpaa_engine::rooms`): a conversation's room, or a new one with it, comes back as
    /// `Msg::RoomOpened`; a change of a room's members; one merged into another; one put back as
    /// it was, and one back from the trash (the undo of a merge).
    fn room_open(&self, id: &str);
    fn room_new(&self, name: &str, with: Vec<String>);
    fn room_change(&self, room: &str, change: alpaa_engine::rooms::Change);
    fn room_merge(&self, from: &str, into: &str);
    fn room_put(&self, room: &str, held: alpaa_engine::rooms::Room);
    fn restore(&self, id: &str);
    fn always_undo(&self, rule: alpaa_engine::questions::always::Rule);
    fn set_auto_answers(&self, id: &str, on: Option<bool>);
    fn auto_answers(&self) -> bool;
    /// The mode a conversation that names none works in (the settings').
    fn default_mode(&self) -> Mode;
    /// Smart-Compact for the conversation; None: as the settings say.
    fn set_compact(&self, id: &str, on: Option<bool>);
    /// Smart-Compact in the settings, for the conversations that follow them.
    fn smart_compact(&self) -> bool;
    fn set_smart_compact(&self, on: bool);
    /// The adversarial review in the settings, for the conversations that follow them.
    fn review(&self) -> bool;
    fn set_review_everywhere(&self, on: bool);
    /// The adversarial review for the conversation; None: as the settings say.
    fn set_review(&self, id: &str, on: Option<bool>);
    /// Dark or light (the window's setting), and the terminal's own colors setting.
    fn look(&self) -> crate::look::Look;
    fn set_tui_theme(&self, theme: TuiTheme);
    /// Opens a link of the thread as the system opens it (the browser).
    fn open_link(&self, url: &str);
    /// Puts `text` on the system's clipboard (a copy), off the screen's thread.
    fn copy(&self, text: &str);
    /// The settings' `[tui] links`: whether the terminal opens links on a click, said by the
    /// user; None: as the terminal announces itself (`look::links`).
    fn tui_links(&self) -> Option<bool> {
        None
    }
    /// The settings' `[tui] inline`: the terminal drawn in its own scrollback rather than on a
    /// screen of its own (`inline`).
    fn tui_inline(&self) -> bool {
        false
    }
    /// Keeps the terminal's layout in the settings (every terminal of the folder follows it,
    /// unless launched with its own).
    fn set_tui_inline(&self, _on: bool) {}
    /// The signature color, as the settings say (the window's and the terminal's).
    fn signature(&self) -> Signature;
    fn set_signature(&self, signature: Signature);
    /// When conversation `id` was pinned (None: unpinned).
    fn set_pinned(&self, id: &str, at: Option<i64>);
    /// `/goal <words>` (`alpaa_engine::goal`).
    fn goal(&self, id: &str, words: String);
    /// A goal put back as it was (an undo).
    fn goal_restore(&self, id: &str, goal: Option<alpaa_engine::goal::Goal>);
    /// A conversation's wake-ups (`alpaa_engine::wake`): one set (`/wake`), one stopped, one
    /// put back (an undo).
    fn set_wake(&self, id: &str, words: &str);
    fn remove_wake(&self, id: &str, name: &str);
    /// The background work of a conversation (`alpaa_engine::jobs`): one job stopped, or every
    /// one (None); a job's output read, told back as `Msg::JobOutput`.
    fn stop_jobs(&self, id: &str, job: Option<&str>);
    fn job_output(&self, id: &str, job: &str);
    /// What a conversation took since it began, told back as `Msg::Used`.
    fn used(&self, id: &str);
    fn put_wake(&self, id: &str, at: usize, wake: alpaa_engine::wake::Wake);
    /// The scheduled tasks (`alpaa_engine::schedules`): one set in words (`/schedule`) from the
    /// conversation shown, one changed, run now, removed, and put back (an undo).
    fn schedule_words(&self, from: Option<&str>, words: &str);
    fn edit_schedule(&self, id: &str, edit: alpaa_engine::schedules::Edit);
    fn run_schedule(&self, id: &str);
    fn remove_schedule(&self, id: &str);
    fn put_schedule(&self, at: usize, schedule: alpaa_engine::schedules::Schedule);
    /// The work lists (`alpaa_engine::worklists`): a new one (its id), an item added (its
    /// number), a change, a list started or paused from the conversation shown.
    fn worklist_new(&self, project: Option<std::path::PathBuf>, title: String) -> Option<String>;
    fn worklist_add(&self, list: &str, item: alpaa_engine::worklists::NewItem) -> Option<u32>;
    fn worklist_edit(&self, list: &str, edit: alpaa_engine::worklists::Edit);
    fn worklist_run(&self, list: &str, on: bool, from: Option<&str>);
    /// The user's limit on conversation `id`'s goal (None: no limit).
    fn goal_limit(&self, id: &str, limit: Option<alpaa_engine::goal::Limit>);
    /// A conversation snoozed until then (None: woken), settled or brought back.
    fn set_snoozed(&self, id: &str, until: Option<i64>);
    fn set_settled(&self, id: &str, settled: bool);
    /// What the user says of a project of the list (its name, closed, pinned).
    fn set_project(&self, key: &std::path::Path, state: alpaa_engine::projects::ProjectState);
    /// After how many days without activity a conversation is put away (0: never).
    fn put_away_days(&self) -> u32;
    /// How the list is laid out: by project, or flat.
    fn list_grouping(&self) -> alpaa_engine::sections::Grouping;
    /// How a thread shows its turns: whole, or finished turns folded (`alpaa_engine::fold`).
    fn thread_view(&self) -> alpaa_engine::fold::ThreadView;
    fn set_thread_view(&self, view: alpaa_engine::fold::ThreadView);
    /// The settings as the picker orders the models (`alpaa_engine::picks::ordered`): the
    /// starred and the hidden; none by default.
    fn model_order(&self) -> alpaa_engine::config::Config {
        alpaa_engine::config::Config::default()
    }
    /// The pairing, held open while the phone's dialog shows: its code comes back as
    /// `EngineEvent::Pairing` (or `Phones`, where this terminal hosts the engine).
    fn open_pairing(&self);
    fn close_pairing(&self);
    /// The user's answer to the phone that spent the code.
    fn answer_phone(&self, key: &str, accept: bool);
    /// The shell coding agents run their commands in, on Windows, as the settings say; and the
    /// user's choice.
    fn agent_shell(&self) -> AgentShell;
    fn set_agent_shell(&self, shell: AgentShell);
    /// Looks for the account CLIs on the machine; the answer comes back as `Msg::Clis`.
    fn found_clis(&self);
    /// Reads the folders a CLI last worked in on this machine, off the screen's thread; the
    /// answer comes back as `Msg::Worked`.
    fn worked_in(&self);
    /// Adds an account of `kind`, picked if nothing is, and runs its login.
    fn add_account(&self, kind: ConnectorKind);
    /// Updates connector `connector`'s CLI, at a version a1pa cannot work with.
    fn update_cli(&self, connector: &str);
    /// Fetches an agent's program, which a1pa can.
    fn install_agent(&self, connector: &str);
    /// The side chat of `id` (`alpaa_engine::side`): told as kept, asked, stopped, brought back
    /// to the conversation, cleared, put back.
    fn side(&self, id: &str, act: Side);
    /// The Usage dialog opened: the accounts' windows read if they are not fresh.
    fn read_usage(&self);
    /// The model's panel or list opened on connector `connector` (`Engine::models_touched`).
    fn models_touched(&self, connector: &str);
    /// The automatic switch's settings (docs/CONNECTORS.md §4); off by default.
    fn switch(&self) -> alpaa_engine::config::SwitchConfig {
        alpaa_engine::config::SwitchConfig::default()
    }
    /// The automatic switch on or off, as the settings page turns it.
    fn set_switch(&self, on: bool);
    /// The automatic switch changed (its strategy, lines, rotation, order).
    fn switch_change(&self, change: alpaa_engine::setting_list::SwitchChange);
    /// The skills and their states in conversation `id` (empty: none), read on the host; the
    /// answer comes back as `Msg::Skills`, with number `n`.
    fn read_skills(&self, id: &str, n: u64);
    /// Shows the folder of the user's own skills in the system's file manager.
    fn open_skills_folder(&self);
    /// How the user wants a skill.
    fn set_skill(&self, name: &str, mode: alpaa_engine::skills::Mode);
    /// Spends one of a ChatGPT account's banked resets (its countdown ran out).
    fn use_reset(&self, connector: &str);
    /// The Analytics of `[from, to]` (`alpaa_engine::tally`); the answer comes back as
    /// `Msg::Analytics`.
    fn analytics(&self, from: i32, to: i32, rank: alpaa_engine::timing::Rank);
    /// "Optimize the instructions" (`alpaa_engine::optimize`), asked of the host off the
    /// screen's thread: what it offers in conversation `id`, the work started on `pick` (None:
    /// the agent offered first), the files of work `id` put back; each comes back as a `Msg`.
    fn instructions(&self, id: &str);
    fn optimize(&self, id: &str, pick: Option<Pick>);
    fn optimize_undo(&self, id: &str);
    /// The ACP registry, read on the user's gesture: it comes back as `Msg::Registry`.
    fn registry(&self);
    /// An agent of the registry added (its program fetched first when it has one).
    fn add_from_registry(&self, listed: alpaa_engine::agents::registry::Listed);
    /// The list of what the import knows of, looked at again: it comes back as `Msg::Listing`
    /// as it is read, and while an import asked from it runs, until `import_list_stop`.
    fn import_list(&self);
    fn import_list_stop(&self);
    /// An export (or one session's log) on this machine, listed with the rest.
    fn import_list_file(&self, path: std::path::PathBuf);
    /// The conversations picked in the list, imported; the list follows until it tells an
    /// import past number `after` ended (`Imported::n`).
    fn import_chosen(&self, chosen: Vec<alpaa_engine::import::Chosen>, after: u64);
    /// A conversation put in the trash (an import undone).
    fn trash(&self, id: &str);
    /// Conversations that launch conversations (`subchats`): a child detached (and back under
    /// the one that started it, an undo), the finished ones of a track tidied (and back, an
    /// undo), a track stopped whole.
    fn detach(&self, id: &str);
    fn reattach(&self, id: &str, to: &str);
    fn tidy(&self, id: &str);
    fn untidy(&self, id: &str, ids: Vec<String>);
    fn stop_all(&self, id: &str);
}

/// What the terminal asks of a side chat.
#[derive(Debug, PartialEq)]
pub enum Side {
    Show,
    Ask(String),
    Stop,
    Bring,
    Clear,
    Restore,
}
