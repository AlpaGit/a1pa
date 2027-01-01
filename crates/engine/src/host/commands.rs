//! What a front end asks the engine, as it travels to the host: one line per command, below.
//! A line names an `Engine` method and its arguments; it makes the serialized `Command`, runs it
//! on the host's engine, and gives `Front` (a client, or the host itself) the same method. A
//! command that answers waits for its answer (`Front::ask`), the others go at once
//! (`Front::tell`). A line marked `own` gets no generated method: `Front` has its own, that never
//! waits (`front`).
//!
//! A command that depends on who asks (a draft, an opening, a page: `drafts`) or that answers
//! later (a search) runs on `At`'s own method of the same name; the others are the engine's.

use std::future::Future;
use std::ops::Deref;
use std::path::PathBuf;
use std::sync::Arc;
use std::task::{Context, Poll, Wake, Waker};

use alpaa_core::{Decision, Mode, Pick};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::Front;
use super::calls::CallId;
use crate::config::{Config, ConnectorConfig, ConnectorKind};
use crate::conversations::{Attachment, Meta, Out};
use crate::drafts::{LOCAL, Writer};
use crate::files::Bytes;
use crate::moving::Leave;
use crate::projects::ProjectState;
use crate::search::Found;
use crate::{ConnectorView, Engine, Going};

macro_rules! commands {
    ($($(#[doc = $doc:literal])* fn $name:ident($($arg:ident: $ty:ty),*) $(-> $ret:ty)? $(, $own:ident)?;)*) => {
        /// What a front end asks the engine: one variant per command, named as its method.
        #[allow(non_camel_case_types)]
        #[derive(Clone, Debug, Serialize, Deserialize)]
        pub enum Command {
            $($name { $($arg: $ty),* },)*
        }

        impl Command {
            /// Runs it on the engine: what it answers, as JSON (null for nothing).
            pub(crate) fn run(self, on_engine: &At<'_>) -> Value {
                match self {
                    $(Command::$name { $($arg),* } => {
                        answer(on_engine.$name($(Pass::pass(&$arg)),*))
                    })*
                }
            }
        }

        impl Front {
            $(commands!(@method [$($own)?] $(#[doc = $doc])* fn $name($($arg: $ty),*) $(-> $ret)?);)*
        }
    };
    (@method [own] $($rest:tt)*) => {};
    (@method [] $(#[doc = $doc:literal])* fn $name:ident($($arg:ident: $ty:ty),*)) => {
        $(#[doc = $doc])*
        pub fn $name(&self, $($arg: $ty),*) {
            self.tell(Command::$name { $($arg),* })
        }
    };
    (@method [] $(#[doc = $doc:literal])* fn $name:ident($($arg:ident: $ty:ty),*) -> $ret:ty) => {
        $(#[doc = $doc])*
        pub fn $name(&self, $($arg: $ty),*) -> Option<$ret> {
            self.ask::<$ret>(Command::$name { $($arg),* })
        }
    };
}

commands! {
    /// Numeric live state, with no messages or provider calls (`debug_state`).
    fn debug_state() -> crate::debug_state::State;
    /// Another app takes the work (`moving`): what works; the same with nothing new beginning,
    /// for as long as it is asked again; given up; the mark put, then a1pa quits.
    fn working() -> crate::moving::Working;
    fn hold() -> crate::moving::Working;
    fn release();
    fn move_out(open: Vec<String>, back: Vec<String>, leave: Leave) -> Result<(), String>;
    /// Answers the draft as the front end has it from then on.
    fn open(id: String) -> String, own;
    fn load(id: String, from: u64, to: u64);
    /// A new conversation under the id its front end showed it with at once.
    fn create_as(id: String) -> Meta, own;
    /// The same, tied to folders (a new conversation in a project of the list).
    fn create_in(id: String, folders: Vec<PathBuf>) -> Meta, own;
    /// The front end had the draft as `base` with an engine before this one.
    fn seen(id: String, base: String), own;
    fn send(id: String, text: String, files: Vec<Attachment>);
    /// The user's words as the answer of the approvals' cards named, those the front end saw
    /// take a message (`Going::Answer`); a plain `send` answers none.
    fn send_answer(id: String, text: String, files: Vec<Attachment>, cards: Vec<String>);
    fn send_now(id: String, text: String, files: Vec<Attachment>);
    fn send_queued(id: String, q: u64);
    /// None: it had already left (sent, or taken back).
    fn unqueue(id: String, q: u64) -> Option<Out>, own;
    /// Keeps a file joined to a message; answers it as the draft lists it. `Front` waits for it
    /// as long as a file takes (`front::files`).
    fn put_file(name: String, data: Bytes) -> Option<Attachment>, own;
    /// Keeps a file on the host's disk by its path (a front end on the same machine: nothing
    /// crosses but the path, whatever the file's size).
    fn put_path(path: PathBuf) -> Option<Attachment>, own;
    /// The files joined to the draft from now on (a new order).
    fn attach(id: String, files: Vec<Attachment>);
    /// Files joined to the draft, after those it lists (two front ends adding at once keep
    /// both); one taken out of it.
    fn add_files(id: String, files: Vec<Attachment>);
    fn remove_file(id: String, file: String);
    /// A kept file's bytes.
    fn file(id: String) -> Option<Bytes>;
    /// A kept image made small, `side` pixels at most (a phone's thumbnail: the original would
    /// cross the relay whole).
    fn picture(id: String, side: u32) -> Option<Bytes>;

    fn stop(id: String);
    /// Stops one of the conversation's background jobs (`jobs`), or every one (None).
    fn stop_jobs(id: String, job: Option<String>);
    /// The end of a background job's output, as its CLI keeps it (`Engine::job_output`).
    fn job_output(id: String, job: String) -> Option<String>;
    /// What conversation `id`'s project declares, with each script's last run (`scripts`).
    fn scripts(id: String) -> Result<crate::scripts::Listed, crate::scripts::Unoffered>;
    /// Starts or stops one of its scripts; the end of its last output.
    fn start_script(id: String, name: String) -> Result<crate::scripts::Run, crate::scripts::Unoffered>;
    fn stop_script(id: String, name: String);
    fn script_output(id: String, name: String, seen: u64) -> Option<crate::scripts::Output>;
    /// The command line (`command_line`): a child of conversation `parent` started by a `run`
    /// its agent typed; its words to another conversation (`send`); a person's message, answered
    /// once it is queued or on its way with the count before it (None: no such conversation); a
    /// stop, an agent's as
    /// `stop_chat`, a person's as the user's; a conversation's count, whether it rests, and the
    /// reply of its last turn from `after` on; its last `n` messages.
    fn cli_child(parent: String, text: String, folders: Vec<PathBuf>, pick: Option<Pick>, preset: Option<String>) -> Result<crate::command_line::Started, String>;
    fn cli_mail(from: String, to: String, text: String) -> Result<String, String>;
    fn cli_send(id: String, text: String) -> Option<u64>;
    fn cli_stop(id: String, from: Option<String>) -> Result<String, String>;
    fn cli_reply(id: String, after: Option<u64>) -> Option<crate::command_line::Reply>;
    fn cli_tail(id: String, n: u64) -> Option<Vec<crate::command_line::Logged>>;
    /// What a conversation took since it began (`Engine::used`).
    fn used(id: String) -> Option<crate::tally::Used>;
    /// A conversation's CLI's own subagents (`cli_agents`): their rows for its track, and one's
    /// thread, read only.
    fn cli_agents(id: String) -> Vec<crate::cli_agents::CliAgent>;
    fn cli_agent(id: String, call: String) -> Option<crate::cli_agents::Thread>;
    /// A project's icon, for the phone's list (`project_icon`).
    fn project_icon(key: PathBuf) -> Option<crate::project_icon::Sent>;
    fn resume(id: String);
    fn rename(id: String, title: String);
    fn set_draft(id: String, draft: String);
    /// The next message with these words is a command of the conversation's CLI (`slash`).
    fn command_next(id: String, text: String);
    /// The user's prompt templates for a conversation in these folders (`slash::templates`).
    fn templates(folders: Vec<PathBuf>) -> Vec<crate::slash::Template>;
    fn set_pick(id: String, pick: Pick);
    /// How freely the conversation's coding agent acts; None: as the settings say.
    fn set_mode(id: String, mode: Option<Mode>);
    /// Continue with Python alone or the usual tools, returning the actual conversation.
    fn continue_with_python(id: String, python_only: bool) -> Option<Meta>;
    /// The agent's own profile for the conversation (`profile`); None: the agent's default.
    fn set_profile(id: String, profile: Option<String>);
    /// The user's presets (`presets`): the conversation's choice saved as one (its name), one
    /// applied to a conversation (none: to new ones), renamed and noted, removed, and put back
    /// (an undo).
    fn save_preset(id: Option<String>);
    fn apply_preset(id: Option<String>, name: String);
    fn edit_preset(name: String, new_name: String, when: String);
    fn remove_preset(name: String) -> Option<(usize, crate::presets::Preset)>;
    fn put_preset(at: usize, preset: crate::presets::Preset);
    /// What the user changed of a ready-made agent (`ready`), what it was given back for an
    /// undo.
    fn set_ready_agent(changed: crate::ready::Changed) -> Option<crate::ready::Changed>;
    /// What each ready-made agent runs on now for a new conversation, for a front end that
    /// cannot resolve it (the phone's page).
    fn ready_now() -> Vec<crate::ready::Now>;
    /// Conversation `id` as a ready-made agent starts one, for the user's run of the command
    /// line, on the model named on the line if any.
    fn apply_agent(id: String, name: String, pick: Option<Pick>);
    /// Conversation `id` as the user's run of the command line makes it: the preset and the
    /// model named on the line, on that conversation alone.
    fn cli_pick(id: String, preset: Option<String>, pick: Option<Pick>);
    /// A conversation's wake-ups (`wake`): one the user sets (`/wake`), one stopped from its
    /// line, one paused or resumed, and one put back (an undo).
    fn set_wake(id: String, words: String);
    fn remove_wake(id: String, name: String);
    fn pause_wake(id: String, name: String, paused: bool);
    fn put_wake(id: String, at: usize, wake: crate::wake::Wake);
    /// Scheduled tasks (`schedules`): a new one set up from a conversation, one written in words
    /// (`/schedule`), one changed, removed and put back (an undo), one run now (the conversation
    /// it opened).
    fn new_schedule(from: Option<String>) -> crate::schedules::Schedule;
    fn schedule_words(from: Option<String>, words: String) -> Result<crate::schedules::Schedule, String>;
    fn edit_schedule(id: String, edit: crate::schedules::Edit) -> Option<String>;
    fn remove_schedule(id: String) -> Option<(usize, crate::schedules::Schedule)>;
    fn put_schedule(at: usize, schedule: crate::schedules::Schedule);
    fn run_schedule(id: String) -> Option<Meta>;
    /// Work lists (`worklists`): a new one, an item added, a change, a list started or paused
    /// (from the conversation shown, which coordinates it when it has none), one as Markdown, and
    /// one read from Markdown.
    fn worklist_new(project: Option<PathBuf>, title: String) -> String;
    fn worklist_add(list: String, item: crate::worklists::NewItem) -> Option<u32>;
    fn worklist_edit(list: String, edit: crate::worklists::Edit) -> bool;
    fn worklist_run(list: String, on: bool, from: Option<String>);
    fn worklist_export(list: String) -> Option<String>;
    fn worklist_import(project: Option<PathBuf>, text: String) -> Result<String, String>;
    /// The user's answer to one of the coding agent's approvals: the first answer wins.
    fn answer(id: String, approval: String, decision: Decision);
    /// The user's answers to the agent's questions (`questions`): one question, every
    /// recommendation at once, one taken on its own opened again; and the conversation's Auto
    /// mode (None: as the settings say).
    fn answer_question(id: String, n: u32, k: usize, answer: alpaa_core::Answer);
    /// `sets`: the sets the user saw, by number: a replay never accepts questions asked since.
    fn accept_questions(id: String, sets: Vec<u32>);
    fn change_question(id: String, n: u32, k: usize);
    /// "Always": the answer to a question written as a rule in the instructions file of the
    /// conversation's first folder; its undo takes it back out (`questions::always`).
    fn always(id: String, n: u32, k: usize) -> Result<crate::questions::always::Rule, crate::questions::always::Refused>;
    fn always_undo(rule: crate::questions::always::Rule) -> bool;
    fn set_auto_answers(id: String, on: Option<bool>);
    fn set_subagents(id: String, limits: Option<crate::subchats::limits::Limits>);
    fn subagent_status(id: String) -> crate::subchats::limits::Status;
    fn browser_state(owner: String, page: Option<u32>, serial: u64) -> Vec<crate::browser::interface::WireTab>;
    fn browser_installing() -> Option<crate::browser::download::Progress>;
    fn browser_serving() -> crate::browser::Serving;
    fn browser_profiles() -> Vec<crate::browser::profiles::Profile>;
    fn browser_import_profile(owner: String, profile: String) -> Result<crate::browser::profiles::ImportReport, crate::browser::profiles::ImportError>;
    fn browser_action(owner: String, command: crate::browser::interface::Command) -> Result<(), String>;
    fn bench(owner: String, command: crate::bench::Command) -> Result<crate::bench::Snapshot, String>;
    /// Rooms (`rooms`): a conversation's room, to show it (made for its project when it has
    /// none); a room made with conversations in it; a change of its members; one merged into
    /// another, and put back as it was (an undo).
    fn room_open(id: String) -> Option<String>;
    fn room_new(name: String, with: Vec<String>) -> String;
    fn room_change(room: String, change: crate::rooms::Change);
    fn room_merge(from: String, into: String) -> Option<crate::rooms::Room>;
    fn room_put(room: String, held: crate::rooms::Room);
    fn trash(id: String);
    fn restore(id: String);
    /// Conversations that launch conversations (`subchats`): a child the user detached, the
    /// finished ones tidied out of a track (and back, an undo), a track stopped whole; a child
    /// detached back under the one that started it (an undo).
    fn detach(id: String);
    fn reattach(id: String, to: String);
    fn tidy(id: String) -> Vec<String>;
    fn untidy(id: String, ids: Vec<String>);
    fn stop_all(id: String);
    /// When a conversation was pinned (None: unpinned); an undo puts back its moment.
    fn set_pinned(id: String, at: Option<i64>);
    /// `/goal <words>` (`goal`): sets the conversation's goal, pauses, resumes or clears it.
    fn goal(id: String, words: String);
    /// A goal put back as it was (an undo); None clears it.
    fn goal_restore(id: String, goal: Option<crate::goal::Goal>);
    /// The user's limit on the goal; None: none.
    fn goal_limit(id: String, limit: Option<crate::goal::Limit>);
    /// A conversation snoozed until then (None: woken), settled or brought back (`pins`).
    fn set_snoozed(id: String, until: Option<i64>);
    fn set_settled(id: String, settled: bool);
    /// What the user says of a project of the list (`projects`).
    fn set_project(key: PathBuf, state: ProjectState);
    /// The project of a folder (or a project itself) in development, or in production
    /// (`cutover`), the rest of what was said of it kept as the engine has it.
    fn set_project_dev(key: PathBuf, dev: bool);
    /// External project requests (`requests`): refresh, state transitions, send and rephrase.
    fn refresh_requests(project: Option<PathBuf>);
    fn start_request(project: PathBuf, id: i64);
    fn drop_request(project: PathBuf, id: i64, reason: Option<String>);
    fn send_request(project: PathBuf, id: i64, target_conv: String, pick: Option<Pick>, text: String);
    fn rephrase_request(project: PathBuf, id: i64, draft: String, target_pick: Option<Pick>) -> u64;
    fn stop_rephrase_request(project: PathBuf);
    /// A side chat (`side`): told as kept, a question asked, stopped, brought back, cleared.
    fn side_chat(id: String);
    fn side_ask(id: String, question: String);
    fn side_stop(id: String);
    fn side_bring(id: String);
    fn side_clear(id: String);
    fn side_restore(id: String);
    /// A fresh start (`fresh`): its brief written, stopped, and the new conversation it opens.
    fn fresh_brief(id: String);
    fn fresh_stop(id: String);
    fn fresh_start(id: String, brief: String) -> Option<Meta>;
    /// Carries out the plan a turn in Plan answered (`plus::plan`), in the words of the
    /// interface that asks, in the mode it asks (None: the one the plan runs in); nothing when
    /// none waits.
    fn run_plan(id: String, words: String, mode: Option<Mode>);
    fn branch(id: String, at: u64, text: Option<String>) -> Option<Meta>;
    /// A fork of the conversation (`fork`): through a message (None: as it stands).
    fn fork(id: String, through: Option<u64>) -> Option<Meta>;
    fn search(query: String, limit: usize) -> Found;
    /// The messages the user sent and the texts cleared from a field, holding the words typed,
    /// the newest first (`history`).
    fn recall(query: String, limit: usize) -> crate::history::Recall;
    /// A text the user cleared from a field, kept for the history (`history`).
    fn keep_cleared(text: String);
    /// The messages the user sent in conversation `id` (its branch's past included), holding the
    /// words typed, the newest first (`goto`).
    fn sent_in(id: String, query: String, limit: usize) -> crate::goto::Sents;
    /// The text, as logged, of one of them (to copy it or edit it).
    fn sent_text(id: String, first: u64) -> Option<String>;
    /// The files of conversation `id`'s folders that the words typed after an `@` find, `most`
    /// at most, and whether a coding agent reads them itself (`plus::files`).
    fn files_in(id: String, query: String, most: usize) -> crate::plus::files::Offered;
    /// A file picked under the `@` (`plus::files`): noted, and when `join`, kept as it joins a
    /// draft (its `lines` when a range names them), answered as the draft lists it.
    fn file_picked(id: String, path: String, lines: Option<(u32, u32)>, join: bool) -> Option<Attachment>;
    /// What the machine runs for the conversations (`machine`), for the user only; a
    /// conversation's processes ended, as a Stop does.
    fn machine() -> crate::machine::Machine;
    fn end_processes(id: String);
    /// A conversation exported (`export`), as Markdown or JSON, its tool steps on request.
    fn export(id: String, format: crate::export::Format, steps: bool) -> Option<String>;
    /// A conversation's messages word for word, a page at a time, for an agent outside a1pa
    /// (`outside`): from message `from`, else its latest. None: no such conversation.
    fn read_conversation(id: String, from: Option<u64>) -> Option<crate::outside::Read>, own;
    /// A message an agent outside a1pa sends to a conversation (`outside`): the user's words,
    /// logged once, every draft left as it is (the agent typed in none).
    fn send_outside(id: String, text: String);
    /// The folders a conversation works in: one added, one untied, all at once (the folder
    /// chip's menu, an undo).
    fn add_folder(id: String, folder: PathBuf);
    fn remove_folder(id: String, folder: PathBuf);
    fn set_folders(id: String, folders: Vec<PathBuf>);
    /// Another conversation's memory, as a text file to join (`plus::context`); None: it says
    /// nothing yet.
    fn context(from: String, shape: crate::plus::context::Shape) -> Option<crate::plus::context::Taken>;
    fn login(connector: ConnectorConfig);
    fn add_connector(connector: ConnectorConfig);
    /// A connector's own settings (`instance`): a variable sent without its value keeps the
    /// host's.
    fn edit_instance(id: String, edit: crate::instance::InstanceEdit);
    /// The ACP registry's agents for this platform (one request, on the user's gesture).
    fn registry() -> Result<Vec<crate::agents::registry::Listed>, String>;
    /// An agent of the registry added: its program fetched first when it has one.
    fn add_from_registry(listed: crate::agents::registry::Listed);
    /// Reads a server's model list into its settings.
    fn refresh_models(connector: String);
    /// A gesture touched a connector's models (`Engine::models_touched`).
    fn models_touched(id: String);
    fn check_accounts();
    /// The Usage page came into view: the accounts' windows read if they are not fresh.
    fn read_usage();
    /// Spends one of a ChatGPT account's banked resets (its countdown ran out).
    fn use_reset(connector: String);
    /// The Analytics page: the year, and the period's details (`tally`), its conversations
    /// ranked by `rank` with their agents' time (`timing`).
    fn analytics(from: i32, to: i32, rank: crate::timing::Rank) -> crate::tally::Analytics;
    /// What "Optimize the instructions" offers in conversation `id`, read on the host
    /// (`optimize`); the work started in a conversation of its own; its files put back.
    fn instructions(id: String) -> crate::optimize::Instructions;
    fn optimize(id: String, pick: Option<Pick>) -> Result<String, crate::optimize::Refused>;
    fn optimize_undo(id: String) -> Result<crate::optimize::Undone, crate::optimize::Refused>;
    /// Rules a project keeps in one tool only added to their folders' shared files
    /// (`tool_rules`), and taken back (an undo).
    fn add_tool_rules(rules: Vec<crate::tool_rules::ToolRule>) -> Result<Vec<crate::tool_rules::add::Added>, String>;
    fn tool_rules_undo(added: Vec<crate::tool_rules::add::Added>) -> crate::optimize::Undone;
    /// Conversation `id` works in a git working copy of its repository (`copies`), made as
    /// `from` says.
    fn work_in_copy(id: String, from: crate::copies::CopyFrom) -> Result<crate::copies::Made, crate::copies::CopyFailed>;
    /// The setup conversation `id`'s copy held for the user's word runs now (`copies`).
    fn prepare_copy(id: String) -> Result<Vec<crate::copies::StepFailed>, crate::copies::CopyFailed>;
    /// Updates a connector's CLI, at a version a1pa cannot work with, by its manager.
    fn update_cli(connector: String);
    /// Signs an account in again in a folder of its own, though it is signed in
    /// (`connect::apart`).
    fn sign_in_apart(connector: String);
    /// Fetches an agent's program, which a1pa can (Antigravity's, one from the registry).
    fn install_agent(connector: String);
    /// The account CLIs on the machine, for each kind no connector has yet.
    fn found_clis() -> Vec<crate::detect::Cli>;
    /// The folders a CLI last worked in, read again (once a minute at most) and told to every
    /// front end (`EngineEvent::Worked`).
    fn look_for_worked();
    /// The folders of conversation `id` looked at again for their TEMP markers (`unfinished`),
    /// unless lately; what changed is told to every front end (`EngineEvent::Unfinished`).
    fn look_unfinished(id: String);
    /// A file opened at a line in the editor its project goes by, else with the system's app (a
    /// TEMP marker the user goes to); the editor's name and words when it did not start.
    fn open_at(target: PathBuf, line: u32, key: Option<PathBuf>) -> Option<(String, String)>;
    /// Issue or pull request `number` of `folder`'s forge, as a file joins a message: its name
    /// and its text (`forge`).
    fn forge_item(folder: PathBuf, number: u64) -> Result<(String, String), crate::forge::ForgeError>;
    /// What a1pa sees of a connector's program (`providers::seen`): None, it has none.
    fn program_seen(id: String) -> Option<crate::providers::seen::Seen>;
    /// Adds an account of a kind, named in its front end's language, and runs its login.
    fn add_account(kind: ConnectorKind, name: String);
    fn conversations() -> Vec<Meta>;
    fn connectors() -> Vec<ConnectorView>;
    fn config() -> Config;
    /// The signature color, chosen in a terminal.
    fn set_signature(signature: crate::palette::Signature);
    /// The terminal's colors or a1pa's own, chosen in a terminal.
    fn set_tui_theme(theme: crate::config::TuiTheme);
    /// A setting set at once, as a palette sets it (the agents' shell, chosen in a terminal).
    fn apply_setting(change: crate::setting_list::Change);
    /// The automatic switch changed (its strategy, lines, rotation, order).
    fn switch_change(change: crate::setting_list::SwitchChange);
    /// A permanent model redirect rule changed (add, update, toggle, remove, restore).
    fn redirect_change(change: crate::redirect::RedirectChange);
    /// The order the connectors that make images are asked in; empty: automatic.
    fn set_image_order(order: Vec<String>);
    /// The model that writes commit messages, chosen in a terminal; None: automatic.
    fn set_commit_model(pick: Option<alpaa_core::Pick>);
    /// Every skill and its state in conversation `id` (empty: none), and whether its agent gets
    /// them, read on the host.
    fn skills_in(id: String) -> crate::skills::Skills;
    /// How the user wants a skill.
    fn set_skill(name: String, mode: crate::skills::Mode);
    /// The user's MCP servers as conversation `id` finds them (none: without its folders), each
    /// with its state, read on the host without starting any; one turned off or on again in
    /// a1pa's settings.
    fn mcp_servers(id: Option<String>) -> crate::user_mcp::McpList;
    fn set_mcp_off(id: Option<String>, name: String, off: bool);
    /// A conversation's adversarial review; None: as the settings say.
    fn set_review(id: String, on: Option<bool>);
    /// A conversation's web search by its provider's own tool; None: as it began.
    fn set_web(id: String, on: Option<bool>);
    /// A conversation's feature not yet in production (`cutover`); false: as its project.
    fn set_unreleased(id: String, on: bool);
    /// The list of what the import knows of (`import::listing`): looked at again, then asked for
    /// as it is read; a file the user adds to it; the conversations picked in it, imported.
    fn import_list();
    fn import_listing() -> crate::import::Listing;
    fn import_list_file(path: PathBuf);
    fn import_chosen(chosen: Vec<crate::import::Chosen>);
    /// "Connect a phone" in a terminal's palette: the code comes as `EngineEvent::Pairing`, to
    /// the front end that asked, as long as it holds the pairing open.
    fn open_pairing();
    fn close_pairing();
    fn answer_phone(key: String, accept: bool);
}

impl Command {
    /// Whether running it twice would do it twice (a message logged twice, a login opened
    /// twice): such a call runs once, whoever asks it again (`Calls`). A read runs again.
    pub(crate) fn once(&self) -> bool {
        !matches!(
            self,
            Command::open { .. }
                | Command::load { .. }
                | Command::seen { .. }
                | Command::search { .. }
                | Command::recall { .. }
                | Command::sent_in { .. }
                | Command::sent_text { .. }
                | Command::files_in { .. }
                | Command::machine {}
                | Command::export { .. }
                | Command::read_conversation { .. }
                | Command::file { .. }
                | Command::found_clis {}
                | Command::ready_now {}
                | Command::subagent_status { .. }
                | Command::browser_state { .. }
                | Command::bench {
                    command: crate::bench::Command::List | crate::bench::Command::Capture { .. },
                    ..
                }
                | Command::browser_installing {}
                | Command::browser_serving {}
                | Command::browser_profiles {}
                | Command::forge_item { .. }
                | Command::check_accounts {}
                | Command::read_usage {}
                | Command::skills_in { .. }
                | Command::mcp_servers { .. }
                | Command::analytics { .. }
                | Command::instructions { .. }
                | Command::worklist_export { .. }
                | Command::registry {}
                | Command::refresh_models { .. }
                | Command::models_touched { .. }
                | Command::conversations {}
                | Command::connectors {}
                | Command::config {}
                | Command::import_list {}
                | Command::import_listing {}
                | Command::import_list_file { .. }
                | Command::program_seen { .. }
                | Command::project_icon { .. }
                | Command::scripts { .. }
                | Command::script_output { .. }
                | Command::job_output { .. }
                | Command::cli_reply { .. }
                | Command::cli_tail { .. }
                | Command::cli_agents { .. }
                | Command::cli_agent { .. }
                | Command::look_unfinished { .. }
        )
    }

    /// Whether it waits on something slow beside the engine's own work (a program's answer, the
    /// CLIs looked for on the machine, the ACP registry over the network, the year's tally read
    /// from the disk, another conversation's memory opened, the history or an export read from
    /// the journals, a folder's files listed or one read for the `@`, a project's folder searched
    /// for its icon, its scripts read or started, an output read again each second, the command
    /// line's reads): it runs beside the client's line, so what the client sends after it (a
    /// Stop) never waits behind it.
    pub(crate) fn aside(&self) -> bool {
        matches!(
            self,
            Command::program_seen { .. }
                | Command::recall { .. }
                | Command::sent_in { .. }
                | Command::sent_text { .. }
                | Command::files_in { .. }
                | Command::file_picked { .. }
                | Command::machine {}
                | Command::export { .. }
                | Command::mcp_servers { .. }
                | Command::set_mcp_off { .. }
                | Command::context { .. }
                | Command::found_clis {}
                | Command::forge_item { .. }
                | Command::analytics { .. }
                | Command::registry {}
                | Command::work_in_copy { .. }
                | Command::prepare_copy { .. }
                | Command::project_icon { .. }
                | Command::scripts { .. }
                | Command::start_script { .. }
                | Command::script_output { .. }
                | Command::job_output { .. }
                | Command::cli_child { .. }
                | Command::cli_reply { .. }
                | Command::cli_tail { .. }
                | Command::cli_agents { .. }
                | Command::cli_agent { .. }
                | Command::open_at { .. }
                | Command::browser_state { .. }
                | Command::browser_action { .. }
                | Command::bench { .. }
                | Command::browser_installing {}
                | Command::browser_serving {}
                | Command::browser_profiles {}
                | Command::browser_import_profile { .. }
        )
    }

    /// Whether it still means something to the next engine, after this front end quit: what
    /// the user wrote or chose. Kept on disk while no host takes it (`outbox`); a stop, a page,
    /// an answer to an approval belong to their moment.
    pub(crate) fn lasting(&self) -> bool {
        matches!(
            self,
            Command::create_as { .. }
                | Command::create_in { .. }
                | Command::seen { .. }
                | Command::send { .. }
                | Command::send_answer { .. }
                | Command::send_now { .. }
                | Command::send_outside { .. }
                | Command::rename { .. }
                | Command::set_draft { .. }
                | Command::keep_cleared { .. }
                | Command::attach { .. }
                | Command::set_pick { .. }
                | Command::set_mode { .. }
                | Command::continue_with_python { .. }
                | Command::fork { .. }
                | Command::set_profile { .. }
                | Command::save_preset { .. }
                | Command::apply_preset { .. }
                | Command::edit_preset { .. }
                | Command::remove_preset { .. }
                | Command::put_preset { .. }
                | Command::set_wake { .. }
                | Command::remove_wake { .. }
                | Command::pause_wake { .. }
                | Command::put_wake { .. }
                | Command::new_schedule { .. }
                | Command::schedule_words { .. }
                | Command::edit_schedule { .. }
                | Command::remove_schedule { .. }
                | Command::put_schedule { .. }
                | Command::worklist_new { .. }
                | Command::worklist_add { .. }
                | Command::worklist_edit { .. }
                | Command::worklist_run { .. }
                | Command::worklist_import { .. }
                | Command::set_review { .. }
                | Command::set_web { .. }
                | Command::set_unreleased { .. }
                | Command::answer_question { .. }
                | Command::accept_questions { .. }
                | Command::change_question { .. }
                | Command::set_auto_answers { .. }
                | Command::set_subagents { .. }
                | Command::set_snoozed { .. }
                | Command::set_settled { .. }
                | Command::set_project { .. }
                | Command::set_project_dev { .. }
                | Command::trash { .. }
                | Command::restore { .. }
                | Command::detach { .. }
                | Command::reattach { .. }
                | Command::tidy { .. }
                | Command::untidy { .. }
                | Command::set_pinned { .. }
                | Command::goal { .. }
                | Command::goal_restore { .. }
                | Command::goal_limit { .. }
                | Command::side_ask { .. }
                | Command::side_bring { .. }
                | Command::side_clear { .. }
                | Command::side_restore { .. }
                | Command::add_connector { .. }
                | Command::edit_instance { .. }
                | Command::add_from_registry { .. }
                | Command::add_account { .. }
                | Command::apply_setting { .. }
                | Command::switch_change { .. }
                | Command::redirect_change { .. }
                | Command::set_image_order { .. }
                | Command::set_commit_model { .. }
                | Command::set_skill { .. }
                | Command::set_mcp_off { .. }
                | Command::import_chosen { .. }
        )
    }

    /// The conversation whose draft it sets, and the draft its front end has after it (a
    /// message sent leaves what that front end had saved, `drafts`).
    pub(crate) fn draft_after(&self) -> Option<(&str, &str)> {
        match self {
            Command::set_draft { id, draft } => Some((id, draft)),
            Command::send { id, .. }
            | Command::send_answer { id, .. }
            | Command::send_now { id, .. } => Some((id, "")),
            _ => None,
        }
    }
}

/// The engine as a command runs on it, for front end `writer`; `again`: the call is sent again
/// to this engine, first sent then (`wire::Call`); `from`: the client's call it is (its front
/// end's number and its own), None for the host's own window.
pub(crate) struct At<'a> {
    pub engine: &'a Engine,
    pub writer: Writer,
    pub again: Option<i64>,
    pub from: Option<CallId>,
    /// The connection the command came by (0: this process's own front end).
    pub conn: u64,
}

impl Deref for At<'_> {
    type Target = Engine;

    fn deref(&self) -> &Engine {
        self.engine
    }
}

impl At<'_> {
    fn browser_import_profile(
        &self,
        owner: &str,
        profile: &str,
    ) -> Result<crate::browser::profiles::ImportReport, crate::browser::profiles::ImportError> {
        block_on(self.engine.browser_import_profile(owner, profile))
    }

    fn open(&self, id: &str) -> String {
        self.engine.open_as(self.writer, id)
    }

    fn load(&self, id: &str, from: u64, to: u64) {
        self.engine.load_as(self.writer, id, from, to);
    }

    fn create_as(&self, id: String) -> Meta {
        self.engine.create_as(id, Vec::new())
    }

    fn create_in(&self, id: String, folders: Vec<PathBuf>) -> Meta {
        self.engine.create_as(id, folders)
    }

    fn seen(&self, id: &str, base: String) {
        self.engine.inner.draft_known(self.writer, id, base);
    }

    fn open_pairing(&self) {
        self.engine.open_pairing_as(self.writer, self.conn);
    }

    fn close_pairing(&self) {
        self.engine.close_pairing_as(self.writer, None);
    }

    fn answer_phone(&self, key: &str, accept: bool) {
        self.engine.answer_phone_as(self.writer, key, accept);
    }

    /// A client's message is looked for by its call first, whether or not the call says it is
    /// sent again: an outbox taken in never says so, nor a call a phone kept across a reload of
    /// its page (`chat::again`).
    fn goal(&self, id: &str, words: String) {
        self.engine.goal_as(self.writer, id, &words, self.from);
    }

    fn send(&self, id: &str, text: String, files: Vec<Attachment>) {
        let out = Out { text, files };
        match self.from {
            Some(from) => self
                .engine
                .send_again_as(self.writer, id, out, from, Going::Send),
            None => self.engine.send_as(self.writer, id, out, None, Vec::new()),
        }
    }

    fn send_answer(&self, id: &str, text: String, files: Vec<Attachment>, cards: Vec<String>) {
        let out = Out { text, files };
        match self.from {
            Some(from) => {
                self.engine
                    .send_again_as(self.writer, id, out, from, Going::Answer(cards))
            }
            None => self.engine.send_as(self.writer, id, out, None, cards),
        }
    }

    /// A message that already reached the conversation (the call sent again, or taken in from an
    /// outbox) is not sent twice; one to a conversation gone or put in the trash since the agent
    /// listed it is dropped (it never brings it back).
    fn send_outside(&self, id: &str, text: String) {
        let here = self
            .engine
            .inner
            .convs
            .lock()
            .get(id)
            .is_some_and(|m| m.trashed.is_none());
        if !here {
            tracing::debug!("host: a message from outside a1pa to a conversation gone, dropped");
            return;
        }
        if let Some(from) = self.from
            && self.engine.inner.reached(id, from)
        {
            return;
        }
        self.engine
            .inner
            .send_or_queue(id, Out::text(text), self.from, Vec::new(), Vec::new());
    }

    /// As a message from outside a1pa, but answered once it is queued or on its way, with how
    /// many messages the conversation held then (where its reply starts): what the command line
    /// asks next (whether the conversation rests) sees it there. None: no such conversation.
    fn cli_send(&self, id: &str, text: String) -> Option<u64> {
        let count = block_on(self.engine.cli_count(id))?;
        self.send_outside(id, text);
        Some(count)
    }

    fn send_now(&self, id: &str, text: String, files: Vec<Attachment>) {
        let out = Out { text, files };
        match self.from {
            Some(from) => self
                .engine
                .send_again_as(self.writer, id, out, from, Going::Now),
            None => self.engine.send_now_as(self.writer, id, out, None),
        }
    }

    /// Sent again, its id is a queue's in the host that went (each process numbers its own):
    /// here it names nothing, or another message. Nothing is done then.
    fn send_queued(&self, id: &str, q: u64) {
        if self.again.is_none() {
            self.engine.send_queued(id, q);
        }
    }

    /// As `send_queued`: sent again, it takes nothing back.
    fn unqueue(&self, id: &str, q: u64) -> Option<Out> {
        match self.again {
            Some(_) => None,
            None => self.engine.unqueue(id, q),
        }
    }

    fn put_file(&self, name: String, data: Bytes) -> Option<Attachment> {
        self.engine.put_file(name, &data.0)
    }

    fn file(&self, id: &str) -> Option<Bytes> {
        self.engine.file(id).map(Bytes)
    }

    fn picture(&self, id: &str, side: u32) -> Option<Bytes> {
        self.engine.picture(id, side).map(|b| Bytes(b.into()))
    }

    fn set_draft(&self, id: &str, draft: String) {
        self.engine.inner.save_draft(self.writer, id, draft);
    }

    /// Sent again, a branch at the same place made since it was first sent is the one it made
    /// on the host that went: that one, not another (each call takes effect once).
    fn branch(&self, id: &str, at: u64, text: Option<String>) -> Option<Meta> {
        if let Some(since) = self.again {
            // The metas copied out of the list's lock, for a call sent again only (rare).
            let made = self.engine.inner.convs.lock().list().into_iter().find(|m| {
                m.created >= since && m.parent.as_ref().is_some_and(|p| p.id == id && p.at == at)
            });
            if made.is_some() {
                return made;
            }
        }
        let edit = text.map(crate::Edited::Words);
        self.engine.branch_as(self.writer, id, at, edit)
    }

    /// Sent again, a fork of `id` made since it was first sent is the one it made on the host
    /// that went: that one, not another (each call takes effect once).
    fn fork(&self, id: &str, through: Option<u64>) -> Option<Meta> {
        if let Some(since) = self.again {
            // The metas copied out of the list's lock, for a call sent again only (rare).
            let made = self.engine.inner.convs.lock().list().into_iter().find(|m| {
                m.created >= since
                    && m.launched_by.is_none()
                    && m.forked.as_ref().is_some_and(|p| p.id == id)
            });
            if made.is_some() {
                return made;
            }
        }
        block_on(self.engine.fork(id, through))
    }

    /// Sent again, a fresh start from `id` made since it was first sent is the one it made on the
    /// host that went: that one, not another (each call takes effect once).
    fn fresh_start(&self, id: &str, brief: String) -> Option<Meta> {
        if let Some(since) = self.again {
            // The metas copied out of the list's lock, for a call sent again only (rare).
            let made = self
                .engine
                .inner
                .convs
                .lock()
                .list()
                .into_iter()
                .find(|m| m.created >= since && m.carries_on.as_deref() == Some(id));
            if made.is_some() {
                return made;
            }
        }
        self.engine.fresh_start(id, brief)
    }

    /// Reconnecting after a host restart must return the continuation already made.
    fn continue_with_python(&self, id: &str, python_only: bool) -> Option<Meta> {
        if let Some(since) = self.again {
            // The metadata snapshot is owned only for the rare replay, after releasing its lock.
            let made = self
                .engine
                .inner
                .convs
                .lock()
                .list()
                .into_iter()
                .find(|meta| {
                    meta.created >= since
                        && meta.python_only == python_only
                        && meta.prompt == crate::conversations::PYTHON
                        && meta.parent.as_ref().is_some_and(|parent| parent.id == id)
                });
            if made.is_some() {
                return made;
            }
        }
        block_on(self.engine.cli_count(id))?;
        self.engine.continue_with_python(id, python_only)
    }

    /// Sent again, a question the side chat already answered since it was first sent is not
    /// asked twice; one the host that went did not answer is asked here.
    fn side_ask(&self, id: &str, question: String) {
        if let Some(since) = self.again {
            // The side chat is read on the engine's runtime; the host runs a client's calls on
            // that client's own thread, which waits for it. Shared with the read; the id and
            // the question copied for it (a few words).
            let (tx, rx) = std::sync::mpsc::channel();
            let (inner, conv, asked) = (
                Arc::clone(&self.engine.inner),
                id.to_string(),
                question.clone(),
            );
            self.engine.inner.rt.spawn(async move {
                let _ = tx.send(crate::side::asked_since(&inner, &conv, &asked, since).await);
            });
            if rx.recv().unwrap_or(false) {
                return;
            }
        }
        self.engine.side_ask(id, question);
    }

    /// Sent again, an agent of the registry already there under this entry is the one it added
    /// on the host that went (its fetch ran there, and runs again from its card): not a second.
    fn add_from_registry(&self, listed: crate::agents::registry::Listed) {
        // The settings copied out of the engine's lock, for a call sent again only (rare).
        if self.again.is_some()
            && self.engine.config().connectors.iter().any(|c| {
                c.agent
                    .as_ref()
                    .is_some_and(|a| a.registry.as_deref() == Some(listed.id.as_str()))
            })
        {
            return;
        }
        // The id it gives is the window's only (its row stays where it is).
        let _ = self.engine.add_from_registry(listed);
    }

    /// Sent again, an account of this kind and name already there is the one it added on the
    /// host that went (its login ran there): not a second one.
    fn add_account(&self, kind: ConnectorKind, name: &str) {
        // The settings copied out of the engine's lock, for a call sent again only (rare).
        if self.again.is_some()
            && self
                .engine
                .config()
                .connectors
                .iter()
                .any(|c| c.kind == kind && c.name == name)
        {
            return;
        }
        self.engine.add_account(kind, name);
    }

    /// Sent again, a list of this title in this project made since it was first sent is the one
    /// it made on the host that went: not a second one.
    fn worklist_new(&self, project: Option<PathBuf>, title: String) -> String {
        if let Some(since) = self.again
            && let Some(id) = self.made_since(since, project.as_deref(), &title)
        {
            return id;
        }
        self.engine.worklist_new(project, title)
    }

    /// Sent again, an item of this title the user added to the list since it was first sent is
    /// the one it added: not a second one.
    fn worklist_add(&self, list: &str, item: crate::worklists::NewItem) -> Option<u32> {
        if let Some(since) = self.again {
            let found = self
                .engine
                .inner
                .worklists
                .read(list, |l| {
                    l.items
                        .iter()
                        .find(|i| i.by.is_none() && i.title == item.title && i.changed >= since)
                        .map(|i| i.id)
                })
                .flatten();
            if found.is_some() {
                return found;
            }
        }
        self.engine.worklist_add(list, item)
    }

    /// Sent again, the list its text makes, made in this project since it was first sent, is the
    /// one it imported: not a second one.
    fn worklist_import(&self, project: Option<PathBuf>, text: String) -> Result<String, String> {
        if let Some(since) = self.again {
            let title = crate::worklists::markdown::import(&text).title;
            if let Some(id) = self.made_since(since, project.as_deref(), &title) {
                return Ok(id);
            }
        }
        self.engine.worklist_import(project, text)
    }

    /// A live list of this title in this project made since `since`.
    fn made_since(
        &self,
        since: i64,
        project: Option<&std::path::Path>,
        title: &str,
    ) -> Option<String> {
        self.engine
            .inner
            .worklists
            .each(|l| {
                let same = !l.trashed
                    && l.made >= since
                    && l.title == title.trim()
                    && l.project.as_deref() == project;
                // Owned: the id outlives the book's lock.
                same.then(|| l.id.clone())
            })
            .into_iter()
            .next()
    }

    /// Sent again (its host went before answering): the reset may have been spent there, under
    /// a key this host does not know, and asking again could spend a second one. Nothing is
    /// done: the account's count of resets says where it stands, and a click asks anew.
    fn use_reset(&self, connector: &str) {
        if self.again.is_some() {
            return;
        }
        self.engine.use_reset(connector);
    }

    /// Waits for it here: the host runs a client's commands on that client's own thread.
    fn search(&self, query: &str, limit: usize) -> Found {
        block_on(self.engine.search(query, limit))
    }

    /// Waits for it here, as a search.
    fn recall(&self, query: &str, limit: usize) -> crate::history::Recall {
        block_on(self.engine.recall(query, limit))
    }

    /// Waits for it here, as a search.
    fn sent_in(&self, id: &str, query: &str, limit: usize) -> crate::goto::Sents {
        block_on(self.engine.sent_in(id, query, limit))
    }

    /// Waits for it here, as a search.
    fn sent_text(&self, id: &str, first: u64) -> Option<String> {
        block_on(self.engine.sent_text(id, first))
    }

    /// Waits for it here, as a search.
    fn machine(&self) -> crate::machine::Machine {
        block_on(self.engine.machine())
    }

    /// Waits for it here, as a search.
    fn files_in(&self, id: &str, query: &str, most: usize) -> crate::plus::files::Offered {
        block_on(self.engine.files_in(id, query, most))
    }

    /// Read here, as a search, then kept as a pasted file is: by its text, or by its path for a
    /// file that is not text (the host reads it itself).
    fn file_picked(
        &self,
        id: &str,
        path: &str,
        lines: Option<(u32, u32)>,
        join: bool,
    ) -> Option<Attachment> {
        crate::plus::files::note_named(path);
        if !join {
            return None;
        }
        let clip = block_on(self.engine.file_clip(id, path, lines))?;
        let put = |name, bytes: &[u8]| self.engine.put_file(name, bytes);
        let put_path = |at| self.engine.put_path(at);
        // Allocated: a list of one, as a paste's clips are kept.
        let (kept, _) = crate::clip::keep(vec![clip], &put, &put_path, &|_| None);
        kept.into_iter().next()
    }

    /// Waits for it here, as a search.
    fn export(&self, id: &str, format: crate::export::Format, steps: bool) -> Option<String> {
        block_on(self.engine.export(id, format, steps))
    }

    /// Waits for it here, as a search.
    fn read_conversation(&self, id: &str, from: Option<u64>) -> Option<crate::outside::Read> {
        block_on(self.engine.read_conversation(id, from))
    }

    /// Waits for it here, as a search.
    fn context(
        &self,
        from: &str,
        shape: crate::plus::context::Shape,
    ) -> Option<crate::plus::context::Taken> {
        block_on(self.engine.context(from, shape))
    }

    /// Waits for it here, as a search.
    fn found_clis(&self) -> Vec<crate::detect::Cli> {
        block_on(self.engine.found_clis())
    }

    /// Waits for it here, as a search (the CLI answers within seconds).
    fn job_output(&self, id: &str, job: &str) -> Option<String> {
        block_on(self.engine.job_output(id, job))
    }

    /// Waits for them here: a small file read, its repository found.
    fn scripts(&self, id: &str) -> Result<crate::scripts::Listed, crate::scripts::Unoffered> {
        block_on(self.engine.scripts(id))
    }

    /// Waits for the start here (the process started, not its end). Sent again, a script at
    /// work is the answer: none starts twice.
    fn start_script(
        &self,
        id: &str,
        name: &str,
    ) -> Result<crate::scripts::Run, crate::scripts::Unoffered> {
        block_on(self.engine.start_script(id, name))
    }

    /// Waits for the child here (made at once, its first turn after). Sent again to a new host,
    /// the child made since it was first sent is the answer: none is made twice.
    fn cli_child(
        &self,
        parent: &str,
        text: &str,
        folders: Vec<PathBuf>,
        pick: Option<Pick>,
        preset: Option<String>,
    ) -> Result<crate::command_line::Started, String> {
        // Sent again (its first host left before it answered): the child made since then.
        if let Some(since) = self.again
            && let Some(made) = self.engine.cli_child_again(parent, text, since)
        {
            return Ok(made);
        }
        block_on(self.engine.cli_child(parent, text, folders, pick, preset))
    }
    fn cli_reply(&self, id: &str, after: Option<u64>) -> Option<crate::command_line::Reply> {
        block_on(self.engine.cli_reply(id, after))
    }
    fn cli_tail(&self, id: &str, n: u64) -> Option<Vec<crate::command_line::Logged>> {
        block_on(self.engine.cli_tail(id, n))
    }
    fn used(&self, id: &str) -> Option<crate::tally::Used> {
        block_on(self.engine.used(id))
    }
    /// Waits for them here: the heads of a few small files.
    fn cli_agents(&self, id: &str) -> Vec<crate::cli_agents::CliAgent> {
        block_on(self.engine.cli_agents(id))
    }
    /// Waits for it here: a small file read whole.
    fn cli_agent(&self, id: &str, call: &str) -> Option<crate::cli_agents::Thread> {
        block_on(self.engine.cli_agent(id, call))
    }

    fn project_icon(&self, key: PathBuf) -> Option<crate::project_icon::Sent> {
        block_on(self.engine.project_icon(&key)).map(|i| i.sent())
    }

    /// Waits for it here, as a search (the forge's CLI goes to the network).
    fn forge_item(
        &self,
        folder: PathBuf,
        number: u64,
    ) -> Result<(String, String), crate::forge::ForgeError> {
        block_on(self.engine.forge_item(folder, number))
    }

    /// Waits for it here, as a search.
    fn program_seen(&self, id: &str) -> Option<crate::providers::seen::Seen> {
        block_on(self.engine.program_seen(id))
    }

    /// Waits for it here, as a search (an editor's launcher is watched a moment).
    fn open_at(
        &self,
        target: PathBuf,
        line: u32,
        key: Option<PathBuf>,
    ) -> Option<(String, String)> {
        block_on(self.engine.open_at(target, line, key))
    }

    /// Waits for it here, as a search.
    fn analytics(&self, from: i32, to: i32, rank: crate::timing::Rank) -> crate::tally::Analytics {
        block_on(self.engine.analytics(from, to, rank))
    }

    /// Waits for it here, as a search. Sent again, the rule the first one wrote is found there,
    /// and its undo offered as if this one had written it.
    fn always(
        &self,
        id: &str,
        n: u32,
        k: usize,
    ) -> Result<crate::questions::always::Rule, crate::questions::always::Refused> {
        let written = block_on(self.engine.always(id, n, k));
        match written {
            Err(crate::questions::always::Refused::There { .. }) if self.again.is_some() => self
                .engine
                .always_found(id, n, k)
                .ok_or(crate::questions::always::Refused::Nothing),
            other => other,
        }
    }

    /// Waits for it here, as a search. Sent again, nothing is left to take out.
    fn always_undo(&self, rule: crate::questions::always::Rule) -> bool {
        block_on(self.engine.always_undo(rule))
    }

    /// Waits for it here, as a search.
    fn instructions(&self, id: &str) -> crate::optimize::Instructions {
        block_on(self.engine.instructions(id))
    }

    /// Waits for it here, as a search. Sent again, nothing goes in twice: a rule the file holds
    /// word for word is left out.
    fn add_tool_rules(
        &self,
        rules: &[crate::tool_rules::ToolRule],
    ) -> Result<Vec<crate::tool_rules::add::Added>, String> {
        // Copied: the write runs on the engine's blocking pool, past this borrow.
        block_on(self.engine.add_tool_rules(rules.to_vec()))
    }

    /// Waits for it here, as a search. Sent again, nothing changes: a second Undo would find the
    /// files as they were, and count them changed.
    fn tool_rules_undo(&self, added: &[crate::tool_rules::add::Added]) -> crate::optimize::Undone {
        if self.again.is_some() {
            return crate::optimize::Undone::default();
        }
        // Copied: as above.
        block_on(self.engine.tool_rules_undo(added.to_vec()))
    }

    /// Waits for it here (a fetch first, then git), beside the client's line. Sent again, it
    /// makes nothing more: the copy the conversation works in is the answer.
    fn work_in_copy(
        &self,
        id: &str,
        from: crate::copies::CopyFrom,
    ) -> Result<crate::copies::Made, crate::copies::CopyFailed> {
        block_on(self.engine.work_in_copy(id, from))
    }

    /// Waits for it here (the setup's commands), beside the client's line. Sent again, it runs
    /// nothing more: the copy holds nothing then.
    fn prepare_copy(
        &self,
        id: &str,
    ) -> Result<Vec<crate::copies::StepFailed>, crate::copies::CopyFailed> {
        block_on(self.engine.prepare_copy(id))
    }

    /// Waits for it here, as a search. Sent again, nothing starts: the host that went may have
    /// made the work's conversation already (it is in the list then), and a gesture asks anew.
    fn optimize(&self, id: &str, pick: Option<Pick>) -> Result<String, crate::optimize::Refused> {
        if self.again.is_some() {
            return Err(crate::optimize::Refused::Again);
        }
        block_on(self.engine.optimize(id, pick))
    }

    /// Waits for it here, as a search. Sent again, nothing changes: a second swap would undo the
    /// first.
    fn optimize_undo(&self, id: &str) -> Result<crate::optimize::Undone, crate::optimize::Refused> {
        if self.again.is_some() {
            return Err(crate::optimize::Refused::Again);
        }
        block_on(self.engine.optimize_undo(id))
    }

    /// Waits for it here, as a search.
    fn registry(&self) -> Result<Vec<crate::agents::registry::Listed>, String> {
        block_on(self.engine.registry())
    }

    /// A connector a client sends back without its key (it was never sent one) keeps it.
    fn add_connector(&self, connector: ConnectorConfig) {
        self.engine.add_connector(self.keyed(connector));
    }

    /// Sent again, it opens nothing: the host that went may have opened its console already,
    /// and a sign-in card that stays is one click from another (at most once).
    fn login(&self, connector: ConnectorConfig) {
        if self.again.is_some() {
            tracing::info!(
                "connector {}: a login asked again opens nothing",
                connector.id
            );
            return;
        }
        self.engine.login(self.keyed(connector));
    }

    fn connectors(&self) -> Vec<ConnectorView> {
        let views = self.engine.connectors();
        if self.writer == LOCAL {
            views
        } else {
            unkeyed_views(views)
        }
    }

    fn config(&self) -> Config {
        let config = self.engine.config();
        if self.writer == LOCAL {
            config
        } else {
            unkeyed(config)
        }
    }

    fn keyed(&self, mut c: ConnectorConfig) -> ConnectorConfig {
        if self.writer == LOCAL {
            return c;
        }
        let config = self.engine.config();
        let known = config.connector(&c.id);
        if c.key.is_none() {
            c.key = known.and_then(|k| k.key.clone());
        }
        // A server's headers may hold a secret too: a client was never sent them, and the
        // ones it sends are added to them, name by name.
        if let (Some(s), Some(k)) = (c.server.as_mut(), known.and_then(|k| k.server.as_ref())) {
            // Copied: the host's headers stay in its settings; the client's win where named.
            let mut headers = k.headers.clone();
            headers.append(&mut s.headers);
            s.headers = headers;
        }
        // An agent's variables likewise (a key may be one): a client is sent their names
        // without values, and one it sends back without a value keeps the host's.
        if let (Some(a), Some(k)) = (c.agent.as_mut(), known.and_then(|k| k.agent.as_ref())) {
            // Copied: the host's variables stay in its settings; the client's win where named.
            let mut env = k.env.clone();
            a.env.retain(|_, v| !v.is_empty());
            env.append(&mut a.env);
            a.env = env;
        }
        // An account's CLI's variables likewise.
        if let (Some(l), Some(k)) = (c.cli.as_mut(), known.and_then(|k| k.cli.as_ref())) {
            // Copied: the host's variables stay in its settings; the client's win where named.
            let mut env = k.env.clone();
            l.env.retain(|_, v| !v.is_empty());
            env.append(&mut l.env);
            l.env = env;
        }
        c
    }
}

/// The settings as a client gets them: no API key (no front end but the window's settings,
/// which run with the engine, shows or edits one).
pub(crate) fn unkeyed(mut c: Config) -> Config {
    c.connectors.iter_mut().for_each(unkey);
    c
}

/// The connectors as a client gets them: no API key.
pub(crate) fn unkeyed_views(mut views: Vec<ConnectorView>) -> Vec<ConnectorView> {
    views.iter_mut().for_each(|v| unkey(&mut v.config));
    views
}

/// A connector without what may be a secret: its key, a server's headers, an agent's or an
/// account's CLI's variables.
fn unkey(c: &mut ConnectorConfig) {
    c.key = None;
    if let Some(s) = c.server.as_mut() {
        s.headers.clear();
    }
    // The variables' names travel (an editor lists them), never their values.
    if let Some(a) = c.agent.as_mut() {
        a.env.values_mut().for_each(String::clear);
    }
    if let Some(l) = c.cli.as_mut() {
        l.env.values_mut().for_each(String::clear);
    }
}

/// A command's argument as the method takes it: a `&str` from a `String`, else a copy.
trait Pass<T> {
    fn pass(self) -> T;
}

impl<'a> Pass<&'a str> for &'a String {
    fn pass(self) -> &'a str {
        self
    }
}

impl<'a> Pass<Option<&'a str>> for &'a Option<String> {
    fn pass(self) -> Option<&'a str> {
        self.as_deref()
    }
}

impl<'a, T> Pass<&'a [T]> for &'a Vec<T> {
    fn pass(self) -> &'a [T] {
        self
    }
}

impl<'a> Pass<&'a std::path::Path> for &'a PathBuf {
    fn pass(self) -> &'a std::path::Path {
        self
    }
}

impl<T: Clone> Pass<T> for &T {
    fn pass(self) -> T {
        self.clone()
    }
}

fn answer<T: Serialize>(t: T) -> Value {
    serde_json::to_value(t).unwrap_or(Value::Null)
}

/// Wakes the thread waiting in `block_on`.
struct Unpark(std::thread::Thread);

impl Wake for Unpark {
    fn wake(self: Arc<Self>) {
        self.0.unpark();
    }
}

/// Waits on this thread for a future the engine's runtime drives.
pub(crate) fn block_on<F: Future>(future: F) -> F::Output {
    let mut future = std::pin::pin!(future);
    let waker = Waker::from(Arc::new(Unpark(std::thread::current())));
    let mut cx = Context::from_waker(&waker);
    loop {
        if let Poll::Ready(out) = future.as_mut().poll(&mut cx) {
            return out;
        }
        std::thread::park();
    }
}

#[cfg(test)]
mod secrets_tests {
    use super::*;
    use crate::config::{CliSettings, ConnectorKind};

    /// A client never gets an account's or an agent's variables' values, nor a key; their names
    /// go (an editor lists them).
    #[test]
    fn a_client_gets_no_variable() {
        let mut c = crate::connect::tests::of(ConnectorKind::AnthropicAccount);
        c.key = Some("k".into());
        c.cli = Some(CliSettings {
            env: [("TOKEN".to_string(), "secret".to_string())].into(),
            sensitive: vec!["TOKEN".into()],
            ..CliSettings::default()
        });
        let config = Config {
            connectors: vec![c],
            ..Config::default()
        };
        let sent = unkeyed(config);
        let c = &sent.connectors[0];
        assert_eq!(c.key, None);
        let cli = c.cli.as_ref().expect("its settings");
        assert_eq!(cli.env["TOKEN"], "", "its name, never its value");
        assert_eq!(cli.sensitive, ["TOKEN"]);
    }
}
