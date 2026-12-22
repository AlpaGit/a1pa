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
    BrowserProfiles {
        owner: String,
        profiles: Option<Vec<alpaa_engine::browser::profiles::Profile>>,
    },
    BrowserImported {
        owner: String,
        report: Option<
            Result<
                alpaa_engine::browser::profiles::ImportReport,
                alpaa_engine::browser::profiles::ImportError,
            >,
        >,
    },
    BenchState {
        owner: String,
        answer: Result<alpaa_engine::bench::Snapshot, String>,
    },
    PythonContinued {
        from: String,
        made: Option<Box<Meta>>,
    },
    /// A fork the host made of `from` (`alpaa_engine::fork`), None: it could not.
    Forked {
        from: String,
        made: Option<Box<Meta>>,
    },
    BrowserState {
        owner: String,
        tabs: Option<Vec<alpaa_engine::browser::interface::WireTab>>,
        installing: Option<alpaa_engine::browser::download::Progress>,
        serving: alpaa_engine::browser::Serving,
    },
    SubagentLimits {
        n: u64,
        id: String,
        status: Option<alpaa_engine::subchats::limits::Status>,
    },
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
    /// The conversation a fresh start from `from` made, by its id (None: none was made).
    Fresh {
        from: String,
        made: Option<String>,
    },
    /// What a conversation took since it began (None: it can't be read).
    Used {
        id: String,
        used: Option<alpaa_engine::tally::Used>,
    },
    /// The rows of a conversation's CLI's own subagents kept beside it (`Port::cli_agents`);
    /// None: the host did not answer.
    CliAgents {
        id: String,
        rows: Option<Vec<alpaa_engine::cli_agents::CliAgent>>,
    },
    /// One subagent's thread (`Port::cli_agent`); None: it cannot be read.
    CliAgent {
        id: String,
        call: String,
        thread: Option<alpaa_engine::cli_agents::Thread>,
    },
    /// The end of a background job's output, as its CLI keeps it (None: it can't be read).
    JobOutput {
        id: String,
        job: String,
        out: Option<String>,
    },
    /// What conversation `id`'s project declares, answering the read of number `n`
    /// (`Port::read_scripts`); None: no answer from the host.
    Scripts {
        n: u64,
        id: String,
        listed: Option<Result<alpaa_engine::scripts::Listed, alpaa_engine::scripts::Unoffered>>,
    },
    /// The end of a script's last output, its text when it changed (None: it never ran there,
    /// or no answer).
    ScriptOutput {
        id: String,
        name: String,
        out: Option<alpaa_engine::scripts::Output>,
    },
    /// Why a script did not start, in a line.
    ScriptRefused(String),
    /// What did not open (an editor that did not start), in a line for the status line.
    Said(String),
    /// The terminal's input closed: nothing more can be typed.
    InputGone,
    /// A list's export written to a file (`Port::write_export`): where, or the system's words
    /// for why not.
    Exported {
        file: std::path::PathBuf,
        error: Option<String>,
    },
    /// The terminal told its background and text colors (asked again, or late).
    Colors((crate::theme::Rgb, crate::theme::Rgb)),
    /// The system's appearance, read off the drawing thread: dark or not, if it says.
    SystemDark(Option<bool>),
    /// The account CLIs found on the machine (`Port::found_clis`).
    Clis(Vec<Cli>),
    /// The skills and their states in the conversation shown, answering the read of that number
    /// (`Port::read_skills`).
    Skills(u64, alpaa_engine::skills::Skills),
    /// The user's MCP servers for the conversation shown, answering the read of that number
    /// (`Port::read_mcp`).
    Mcp(u64, alpaa_engine::user_mcp::McpList),
    /// The history's answer to the look of that number (`Port::recall`).
    Recall(u64, alpaa_engine::history::Recall),
    /// The messages sent in a conversation, the answer to the look of that number for those
    /// words (`Port::sent_in`); a message's text, the answer to that number (`Port::sent_text`);
    /// the branch an edit of message `first` of `from` asked for (None: no answer from the host;
    /// Some(None): none made).
    SentIn(u64, String, alpaa_engine::goto::Sents),
    SentText(u64, Option<String>),
    /// The files of conversation `id`'s folders that the words after an `@` find, for those
    /// words (`Port::files_in`).
    FilesIn {
        id: String,
        query: String,
        offered: alpaa_engine::plus::files::Offered,
    },
    /// What the machine runs for the conversations (`Port::machine`); None: no answer.
    Machine(Option<alpaa_engine::machine::Machine>),
    /// The machine's memory in use (`Port::read_load`).
    Load(Option<u8>),
    Branched {
        from: String,
        first: u64,
        made: Option<Option<Box<Meta>>>,
    },
    /// A conversation exported (`Port::export`): to copy, or to save. None: no answer from the
    /// a1pa that is open; Some(None): the conversation did not open.
    ConversationExport {
        id: String,
        format: alpaa_engine::export::Format,
        save: bool,
        text: Option<Option<String>>,
    },
    /// A conversation's export written (`Port::save_conversation`): where, or why not.
    ConversationSaved {
        file: std::path::PathBuf,
        error: Option<String>,
    },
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
    /// What came of "Work in a copy" in conversation `id` (`Port::work_in_copy`), or of its
    /// held setup (`Port::prepare_copy`), in the status line's words.
    CopyMade {
        id: String,
        line: String,
    },
    OptimizeUndone {
        id: String,
        done: Result<alpaa_engine::optimize::Undone, alpaa_engine::optimize::Refused>,
    },
    /// What came of rules added to their shared files (`Port::add_tool_rules`), and of their
    /// undo (`Port::tool_rules_undo`).
    RulesAdded(Result<Vec<alpaa_engine::tool_rules::add::Added>, String>),
    RulesUndone(alpaa_engine::optimize::Undone),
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
    /// Browser metadata read asynchronously; the terminal never requests image bytes.
    fn read_browser(&self, _owner: &str) {}
    fn browser_profiles(&self, _owner: &str) {}
    fn browser_import_profile(&self, _owner: &str, _profile: &str) {}
    fn bench(&self, _owner: &str, _command: alpaa_engine::bench::Command) {}
    /// The host's effective family limits, read off the screen's thread.
    fn read_subagent_limits(&self, _n: u64, _id: &str) {}
    fn continue_with_python(&self, _id: &str, _python_only: bool) {}
    /// A fork of the conversation (`alpaa_engine::fork`), answered by `Msg::Forked`.
    fn fork(&self, _id: &str, _through: Option<u64>) {}
    fn set_subagent_limits(
        &self,
        _id: &str,
        _limits: Option<alpaa_engine::subchats::limits::Limits>,
    ) {
    }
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
    /// The user's words, after the turn at work; they answer no card.
    fn send(&self, id: &str, text: String, files: Vec<Attachment>);
    /// The user's words as the answer of the cards named, those shown here that take a message
    /// (`alpaa_engine::Going::Answer`).
    fn send_answer(&self, id: &str, text: String, files: Vec<Attachment>, cards: Vec<String>);
    fn send_now(&self, id: &str, text: String, files: Vec<Attachment>);
    /// Carries out the plan a turn in Plan answered (`alpaa_engine::plus::plan`), in `words`.
    fn run_plan(&self, id: &str, words: &str, mode: Option<alpaa_core::Mode>);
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
    /// The folders of conversation `id` looked at again for their TEMP markers (the host leaves
    /// alone one it looked at lately); what changed comes as `EngineEvent::Unfinished`.
    fn look_unfinished(&self, id: &str);
    /// A file opened at a line in the editor its project `key` goes by, off the screen's thread;
    /// what did not open comes back as `Msg::Said`.
    fn open_at(&self, target: std::path::PathBuf, line: u32, key: Option<std::path::PathBuf>);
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
    /// A preset renamed and its note set, removed, put back at its place (an undo).
    fn edit_preset(&self, name: &str, new_name: String, when: String);
    /// What it removed and where (None: nothing, or no answer).
    fn remove_preset(&self, name: &str) -> Option<(usize, alpaa_engine::presets::Preset)>;
    fn put_preset(&self, at: usize, preset: alpaa_engine::presets::Preset);
    /// What the user changed of a ready-made agent (`alpaa_engine::ready`; changing nothing, its
    /// line goes): what it was, as the host had it, for an undo.
    fn set_ready_agent(
        &self,
        changed: alpaa_engine::ready::Changed,
    ) -> Option<alpaa_engine::ready::Changed>;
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
    /// Working copies tidied once merged (`Config::tidy_copies`), read and set.
    fn tidy_copies(&self) -> bool;
    fn set_tidy_copies(&self, on: bool);
    /// The API keys' cache kept an hour (`Config::long_cache`), read and set.
    fn long_cache(&self) -> bool;
    /// The data folder this terminal is a front end of: where a file a message names is.
    fn data(&self) -> &std::path::Path;
    fn set_long_cache(&self, on: bool);
    /// The mode a conversation that names none works in (the settings').
    fn default_mode(&self) -> Mode;
    /// The adversarial review in the settings, for the conversations that follow them.
    fn review(&self) -> bool;
    fn set_review_everywhere(&self, on: bool);
    /// The adversarial review for the conversation; None: as the settings say.
    fn set_review(&self, id: &str, on: Option<bool>);
    /// The provider's own web search for the conversation; None: as it began.
    fn set_web(&self, id: &str, on: Option<bool>);
    /// A conversation's feature not yet in production (`alpaa_engine::cutover`).
    fn set_unreleased(&self, id: &str, on: bool);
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
    /// The settings' notifications (`Config::notifications`, off unless the user turns them on):
    /// whether a moment while the terminal is not in focus calls the user back (`tab`).
    fn notifications(&self) -> bool {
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
    fn pause_wake(&self, id: &str, name: &str, paused: bool);
    /// The background work of a conversation (`alpaa_engine::jobs`): one job stopped, or every
    /// one (None); a job's output read, told back as `Msg::JobOutput`.
    fn stop_jobs(&self, id: &str, job: Option<&str>);
    fn job_output(&self, id: &str, job: &str);
    /// What a conversation took since it began, told back as `Msg::Used`.
    fn used(&self, id: &str);
    /// A conversation's CLI's own subagents (`alpaa_engine::cli_agents`): their rows, told back
    /// as `Msg::CliAgents`, and one's thread, as `Msg::CliAgent`.
    fn cli_agents(&self, id: &str);
    fn cli_agent(&self, id: &str, call: &str);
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
    /// Writes a list's Markdown to `path` on this machine, off the screen's thread; the outcome
    /// comes back as `Msg::Exported`.
    fn write_export(&self, path: std::path::PathBuf, text: String);
    /// Writes a conversation's export to `path` on this machine (never over a file there), off
    /// the screen's thread; the outcome comes back as `Msg::ConversationSaved`.
    fn save_conversation(&self, path: std::path::PathBuf, text: String);
    /// The user's limit on conversation `id`'s goal (None: no limit).
    fn goal_limit(&self, id: &str, limit: Option<alpaa_engine::goal::Limit>);
    /// A conversation snoozed until then (None: woken), settled or brought back.
    fn set_snoozed(&self, id: &str, until: Option<i64>);
    fn set_settled(&self, id: &str, settled: bool);
    /// What the user says of a project of the list (its name, closed, pinned).
    fn set_project(&self, key: &std::path::Path, state: alpaa_engine::projects::ProjectState);
    /// A project in development, or in production, the rest of what was said of it as the engine
    /// has it.
    fn set_project_dev(&self, key: &std::path::Path, dev: bool);
    /// After how many days without activity a conversation is put away (0: never).
    fn put_away_days(&self) -> u32;
    /// After how many days among the settled ones a conversation goes to the trash (0: never).
    fn trash_settled_days(&self) -> u32;
    /// The time on the wall clock (ms since the epoch) and the local day it falls in: what the
    /// list, the cards and a snooze's end are measured from. A test's port gives its fixtures'
    /// clock, so nothing it draws depends on the day it runs.
    fn wall_clock(&self) -> (i64, chrono::NaiveDate) {
        let now = chrono::Local::now();
        (now.timestamp_millis(), now.date_naive())
    }
    /// How the list is laid out: by project, or flat.
    fn list_grouping(&self) -> alpaa_engine::sections::Grouping;
    /// How a thread shows its turns: whole, or finished turns folded (`alpaa_engine::fold`).
    fn thread_view(&self) -> alpaa_engine::fold::ThreadView;
    fn set_thread_view(&self, view: alpaa_engine::fold::ThreadView);
    /// The settings as the picker orders the models (`alpaa_engine::picks::ordered`): the
    /// starred and the hidden; and what the ready-made agents take (`alpaa_engine::ready`). None
    /// by default.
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
    fn apps_on_desktop(&self) -> bool {
        true
    }
    fn set_agent_shell(&self, shell: AgentShell);
    /// Looks for the account CLIs on the machine; the answer comes back as `Msg::Clis`.
    fn found_clis(&self);
    /// Asks the engine to read the folders a CLI last worked in on this machine (once for every
    /// front end); they come back as `EngineEvent::Worked`.
    fn worked_in(&self);
    /// Adds an account of `kind`, picked if nothing is, and runs its login.
    fn add_account(&self, kind: ConnectorKind);
    /// Updates connector `connector`'s CLI, at a version a1pa cannot work with.
    fn update_cli(&self, connector: &str);
    /// Signs account `connector` in again in a folder of its own, though it is signed in.
    fn sign_in_apart(&self, connector: &str);
    /// Fetches an agent's program, which a1pa can.
    fn install_agent(&self, connector: &str);
    /// The side chat of `id` (`alpaa_engine::side`): told as kept, asked, stopped, brought back
    /// to the conversation, cleared, put back.
    fn side(&self, id: &str, act: Side);
    /// A fresh start from conversation `id` (`alpaa_engine::fresh`); a start's new conversation
    /// comes back as `Msg::Fresh`.
    fn fresh(&self, id: &str, act: Fresh);
    /// The Usage dialog opened: the accounts' windows read if they are not fresh.
    fn read_usage(&self);
    /// The model's panel or list opened on connector `connector` (`Engine::models_touched`).
    fn models_touched(&self, connector: &str);
    /// The automatic switch's settings (docs/CONNECTORS.md §4); off by default.
    fn switch(&self) -> alpaa_engine::config::SwitchConfig {
        alpaa_engine::config::SwitchConfig::default()
    }
    /// Permanent model redirection rules (`alpaa_engine::redirect`); empty by default.
    fn redirects(&self) -> Vec<alpaa_engine::redirect::ModelRedirect> {
        Vec::new()
    }
    /// A setting set at once, as the settings page sets it (the terminal's settings).
    fn apply_setting(&self, change: alpaa_engine::setting_list::Change);
    /// The automatic switch on or off, as the settings page turns it.
    fn set_switch(&self, on: bool);
    /// The automatic switch changed (its strategy, lines, rotation, order).
    fn switch_change(&self, change: alpaa_engine::setting_list::SwitchChange);
    /// A permanent model redirect rule changed.
    fn redirect_change(&self, change: alpaa_engine::redirect::RedirectChange);
    /// The order the connectors that make images are asked in; empty: automatic.
    fn set_image_order(&self, order: Vec<String>);
    /// The model that writes commit messages; None: automatic.
    fn set_commit_model(&self, pick: Option<Pick>);
    /// The interfaces' language as the settings say it.
    fn language(&self) -> alpaa_engine::lang::LanguageChoice;
    /// The skills and their states in conversation `id` (empty: none), read on the host; the
    /// answer comes back as `Msg::Skills`, with number `n`.
    fn read_skills(&self, id: &str, n: u64);
    /// Shows the folder of the user's own skills in the system's file manager.
    fn open_skills_folder(&self);
    /// How the user wants a skill.
    fn set_skill(&self, name: &str, mode: alpaa_engine::skills::Mode);
    /// The user's MCP servers for conversation `id`, read on the host; the answer comes back
    /// as `Msg::Mcp`, with number `n`.
    fn read_mcp(&self, id: Option<&str>, n: u64);
    /// What conversation `id`'s project declares (`alpaa_engine::scripts`), read on the host;
    /// the answer comes back as `Msg::Scripts`, with number `n`.
    fn read_scripts(&self, id: &str, n: u64);
    /// Script `name` of conversation `id`'s project started (why not comes back as
    /// `Msg::ScriptRefused`), or stopped; the end of its output read, its text only when it
    /// changed since change `seen`, back as `Msg::ScriptOutput`.
    fn start_script(&self, id: &str, name: &str);
    fn stop_script(&self, id: &str, name: &str);
    fn script_output(&self, id: &str, name: &str, seen: u64);
    /// The messages sent and the texts cleared holding the words `query` (`history`), read on
    /// the host; the answer comes back as `Msg::Recall`, with number `n`.
    fn recall(&self, query: &str, n: u64);
    /// A text the user emptied the field of, kept for the history.
    fn keep_cleared(&self, text: String);
    /// The messages the user sent in conversation `id` holding the words `query` (`goto`), read
    /// on the host; the answer comes back as `Msg::SentIn`, with number `n`.
    fn sent_in(&self, id: &str, query: &str, n: u64);
    /// The text, as logged, of the message whose first page is `first` in conversation `id`,
    /// read on the host; it comes back as `Msg::SentText`, with number `n`.
    fn sent_text(&self, id: &str, first: u64, n: u64);
    /// The files of conversation `id`'s folders that `query` (the words after an `@`) finds,
    /// read on the host; they come back as `Msg::FilesIn`.
    fn files_in(&self, id: &str, query: &str);
    /// What the machine runs for the conversations (`alpaa_engine::machine`), read on the host;
    /// it comes back as `Msg::Machine`.
    fn machine(&self);
    /// Every process conversation `id`'s agents started ended on the host, its turn first.
    fn end_processes(&self, id: &str);
    /// The machine's memory in use, read off the screen's thread (the host is on this
    /// machine); it comes back as `Msg::Load`.
    fn read_load(&self);
    /// A file picked under the `@` (`alpaa_engine::plus::files`), told to the host, which notes
    /// it and, when `join`, keeps it (its `lines` when a range names them) for conversation `id`'s
    /// draft: it comes back as `Msg::Joined`.
    fn file_picked(&self, id: &str, path: &str, lines: Option<(u32, u32)>, join: bool);
    /// A branch of `id` cut before message `at`, `text` sent on it (an edited message), asked of
    /// the host off the screen's thread; it comes back as `Msg::Branched`.
    fn branch(&self, id: &str, at: u64, text: String);
    /// Conversation `id` exported on the host (`alpaa_engine::export`); the text comes back as
    /// `Msg::ConversationExport`, to copy or to save (`save`).
    fn export(&self, id: &str, format: alpaa_engine::export::Format, steps: bool, save: bool);
    /// Turns the user's MCP server `name` off, or on again (`id`: the conversation shown, whose
    /// folders it was found with).
    fn set_mcp_off(&self, id: Option<&str>, name: &str, off: bool);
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
    /// Conversation `id` works in a git working copy of its repository; what came of it comes
    /// back as `Msg::CopyMade`.
    fn work_in_copy(&self, id: &str, from: alpaa_engine::copies::CopyFrom);
    /// The setup conversation `id`'s copy held runs now; what came of it as `Msg::CopyMade`.
    fn prepare_copy(&self, id: &str);
    fn optimize_undo(&self, id: &str);
    /// Rules a project keeps in one tool only, added to their shared files, off the screen's
    /// thread (`alpaa_engine::tool_rules`); what came of it comes back as `Msg::RulesAdded`. Their
    /// undo, as `Msg::RulesUndone`.
    fn add_tool_rules(&self, rules: Vec<alpaa_engine::tool_rules::ToolRule>);
    fn tool_rules_undo(&self, added: Vec<alpaa_engine::tool_rules::add::Added>);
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

/// What the terminal asks of a fresh start.
#[derive(Debug, PartialEq)]
pub enum Fresh {
    /// Its brief written (again).
    Brief,
    Stop,
    /// The new conversation, opened with this brief.
    Start(String),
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
