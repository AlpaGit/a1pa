//! The app's state: what the engine tells, kept for the views (AGENTS.md §6: the UI only talks to
//! the engine through commands and events).

use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use alpaa_engine::conversations::Meta;
use alpaa_engine::{ConnectorView, Engine, EngineEvent};
use gpui::{App, AppContext, Context, Entity, EventEmitter, Task};
use tokio::sync::mpsc::UnboundedReceiver;

mod always;
mod asks;
mod cli_agents;
mod context;
mod copies;
mod cutover;
mod edit_files;
mod editors;
mod events;
pub mod feedback;
mod files;
mod folders;
mod forge_item;
mod fork;
pub mod found;
mod git;
mod goal;
mod index;
mod items;
mod modes;
mod optimize;
mod overrides;
mod panes;
mod pump;
mod python;
pub mod rooms;
mod scripts;
mod send;
mod templates;
mod thread;
mod unfinished;
mod unseen;
mod window;
mod worked;

pub use alpaa_engine::unseen::Unseen;

pub use asks::Ask;
pub use files::{Pic, TextPreview};
pub use folders::Pick as FolderPick;
pub use git::{Repo, resolving, writing};
#[cfg(test)]
pub use items::items;
pub use items::{Item, last_question, own_words};
pub use thread::Thread;

/// How often a conversation another process holds is tried again (one engine runs per data
/// folder: that happens only after a crash, or beside a run that could not claim the folder).
const TICK: Duration = Duration::from_secs(3);

/// Messages loaded at a time when a conversation opens or scrolls up.
pub const PAGE: u64 = 200;

/// A message sent this long ago is one the user just sent: its turn comes into view.
const JUST_SENT: Duration = Duration::from_secs(3);

/// Conversations that keep their pages once left; those shown before give them back, and load
/// their end again when shown (AGENTS.md §8: memory is bounded by what is read).
const THREADS_KEPT: usize = 8;

/// Branch choices kept while their conversation is not in the list yet: a fork opened before its
/// snapshot, at most a few at a time.
const UNPLACED_CHOICES: usize = 4;

/// What changed, for the views.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Change {
    List,
    /// Settings changed without changing any conversation record (for example default effort or
    /// speed on the empty screen): redraws config-dependent views without relisting.
    Config,
    /// A thread's messages or state.
    Thread(String),
    /// Older messages were loaded at the top of a thread (the view keeps its scroll position).
    Older(String),
    /// The reply being written grew: only it is drawn again.
    Stream(String),
    /// Text came back to a conversation's draft (a message that could not go).
    Draft(String),
    /// The panes changed: one opened, closed or made active (`Model::panes`).
    Panes,
    /// A room to open beside the conversation shown (the palette's gesture).
    Beside(String),
    /// A split between the panes moved: only the window lays them out again.
    Split,
    /// The machine's memory in use (`Model::load`): the line under the composer follows.
    Load,
    Connectors,
    /// A folder's repository.
    Git(PathBuf),
    /// A message to bring into view in the current conversation (a search hit): its index.
    Reveal(u64),
    /// The imports: sources found, progress, outcome.
    Import,
    /// The phones: paired, connected, the pairing screen's code, their routes.
    Phones,
    /// The scheduled tasks (`Model::schedules`).
    Schedules,
    /// The work lists (`Model::worklists`).
    Worklists,
    /// An item of a work list was verified: said in one calm line.
    WorklistDone(String),
    /// External project requests boards changed (`Model::requests`).
    Requests,
    /// New pending requests arrived on a project (`alpaa_engine::requests`).
    RequestsArrived(alpaa_engine::requests::NewRequestNotice),
    /// Progress of a technical rephrase side call for a request.
    RequestRephrase {
        project: PathBuf,
        seq: u64,
        update: alpaa_engine::requests::RephraseUpdate,
    },
    /// The files joined to a conversation's draft.
    Files(String),
    /// A file's picture was decoded.
    Pics,
    /// A conversation's side chat (`alpaa_engine::side`).
    Side(String),
    /// The brief of a fresh start from a conversation (`alpaa_engine::fresh`).
    Brief(String),
    /// The user's prompt templates read for a conversation (`Model::templates_of`).
    Templates(String),
    /// The review comments of a conversation's draft, or their send (`feedback`).
    Feedback(String),
    /// A review comment taken out of conversation `id`'s draft, at `at`: offered back. Boxed:
    /// a comment carries its passage.
    CommentGone {
        id: String,
        at: usize,
        comment: Box<alpaa_engine::feedback::Comment>,
    },
    /// Git Bash, under the agents' shell in the settings (`alpaa_engine::own_git`).
    GitBash,
    /// Where a1pa's own update stands (`alpaa_engine::update`).
    Update,
    /// One of a ChatGPT account's banked resets was spent, or could not be.
    ResetSpent {
        connector: String,
        said: alpaa_engine::resets::ResetSaid,
    },
    /// Something worth calling the user back for happened in conversation `id`
    /// (`alpaa_engine::notify`): the workspace asks the system, if the window is not in front.
    CallBack {
        id: String,
        moment: alpaa_engine::notify::Moment,
    },
    /// The children of conversation `parent` at rest are to be tidied out of its track
    /// (`alpaa_engine::subchats::track`), from its menu: the workspace does it, with its Undo.
    Tidy {
        parent: String,
    },
    /// Conversation `id` is to open, from a link in a view (above the composer): the workspace
    /// does it, its history with it.
    Open {
        id: String,
    },
    /// Fork `id` of conversation `from` was made (`Model::fork`): the workspace opens it, with
    /// its Undo.
    Forked {
        id: String,
        from: String,
    },
    /// Child `id` is to be detached from its track, from its own line: the workspace does it,
    /// with its Undo.
    Detach {
        id: String,
    },
    /// The output of job `job` of conversation `id` is to show above its line (the palette):
    /// the composer opens it.
    ShowJobOutput {
        id: String,
        job: String,
    },
    /// Wake-up `name` of conversation `id` is to stop, from its line: the workspace does it,
    /// with its Undo (`alpaa_engine::wake`).
    StopWake {
        id: String,
        name: String,
    },
    /// A folder left conversation `id`'s list (untied, or replaced `by` another): the list it
    /// had `before`, offered back for a moment.
    Unlinked {
        id: String,
        before: Vec<PathBuf>,
        gone: PathBuf,
        by: Option<PathBuf>,
    },
    /// A gesture that did not go through, in a line that only tells (an editor that did not
    /// start, a script that could not): the workspace's notice says it, on every page.
    Told(String),
    /// A gesture on the rooms: said, and offered back when it changed one.
    Room {
        said: String,
        undo: Option<Box<rooms::RoomUndo>>,
    },
    /// What came of "Always" on an answer: said, and offered back when a rule was written.
    Always {
        said: String,
        rule: Option<Box<alpaa_engine::questions::always::Rule>>,
    },
    /// The files work `id` changed were put back: offered back.
    Optimized {
        id: String,
        undone: alpaa_engine::optimize::Undone,
    },
    /// Rules a project kept in one tool only went into their shared files: offered back.
    RulesAdded {
        added: Vec<alpaa_engine::tool_rules::add::Added>,
    },
    /// Subagent `call` of conversation `id` is to show its thread, read only, from the track's
    /// menu: the workspace opens it.
    OpenCliAgent {
        id: String,
        call: String,
    },
    /// Entry `n` of a running subagent's thread (`alpaa_engine::cli_agents`): the thread that
    /// shows it takes it. Boxed: an entry carries its text.
    CliAgentEntry {
        id: String,
        call: String,
        n: usize,
        entry: Box<alpaa_engine::cli_agents::ThreadEntry>,
    },
    /// Conversation `id`'s goal was cleared, or `replaced` by another: offered back.
    GoalGone {
        id: String,
        goal: Box<alpaa_engine::goal::Goal>,
        replaced: bool,
    },
}

pub struct Model {
    pub engine: Arc<Engine>,
    pub list: Vec<Meta>,
    /// Derived O(1) lookup indices into `list`, rebuilt whenever `list` changes.
    list_index: index::ListIndex,
    /// Counts the changes of `list`: what is derived from it is derived again only then.
    pub list_rev: u64,
    /// Counts structural changes of `list` (add, remove, branch parent, trash, created): `Forks`
    /// only rebuilds when this advances, skipping non-structural metadata deltas.
    pub forks_rev: u64,
    /// The share of the machine's memory in use, read while the window is active
    /// (`alpaa_engine::machine::load`); said under the composer from `PRESSED` up.
    pub load: Option<u8>,
    /// A profile chosen on the empty screen, with its connector: the conversation its first
    /// message opens takes it (`new_conversation_in`).
    pub pending_profile: Option<(String, String)>,
    /// The list's projects: each folder's, and what the user said of them.
    pub projects: alpaa_engine::projects::Projects,
    /// The scheduled tasks, as the engine last told them (`alpaa_engine::schedules`).
    pub schedules: Vec<alpaa_engine::schedules::Schedule>,
    /// The work lists, as the engine last told them (`alpaa_engine::worklists`).
    pub worklists: Vec<alpaa_engine::worklists::List>,
    /// External requests boards by project root (`alpaa_engine::requests`).
    pub requests: std::collections::BTreeMap<PathBuf, alpaa_engine::requests::ProjectRequests>,
    /// Request prepared in a conversation's composer, to mark as started once sent.
    pub prepared_requests: HashMap<String, (PathBuf, i64)>,
    /// The conversation of the active pane: the one shown, for everything but a pane's own
    /// thread and composer. A copy of `panes.current()`, written only by the panes' methods
    /// (`panes_changed`).
    pub current: Option<String>,
    /// The panes side by side (up to four), each its conversation (`alpaa_engine::panes`).
    pub panes: alpaa_engine::panes::Panes,
    /// The edits under way in conversations no composer shows, by conversation: their message's
    /// first id and the words typed, back in whichever pane shows the conversation again.
    pub edits_aside: HashMap<String, (u64, String)>,
    /// The edits the engine kept from the last run were taken in (`composer::edit::kept`).
    pub edits_kept: bool,
    /// The panes show as tabs, too small side by side: only the active one is drawn.
    tabs: bool,
    /// A split moved since the layout was last kept: the drag's end keeps it.
    split_moved: bool,
    pub threads: HashMap<String, Thread>,
    pub connectors: Vec<ConnectorView>,
    pub repos: HashMap<PathBuf, Repo>,
    /// The unusual commits whose line the user dismissed or took back (their ids), in any
    /// repository shown while the window runs: said no more, by the git panel nor the palette
    /// (kept in memory only).
    pub unusual_dismissed: std::collections::HashSet<String>,
    /// The folder the git panel shows, by conversation (the first one until another is picked).
    pub git_focus: HashMap<String, PathBuf>,
    /// What the user typed and has not sent, by conversation: the UI's own copy, current to the
    /// keystroke (the engine keeps it on disk a moment later).
    pub drafts: HashMap<String, String>,
    /// A message waiting to be brought into view, once its conversation is loaded enough.
    pub reveal: Option<(String, u64)>,
    /// When the user last pressed a key.
    pub typed_at: Option<Instant>,
    /// When the user last sent a message, by conversation: until it is logged.
    sent: HashMap<String, Instant>,
    /// The conversations this window sent a message to in this run (to its turn or its queue):
    /// the system's notifications call back for their turns only, a turn driven from another
    /// interface being that interface's (`workspace::call_back`).
    pub sent_here: std::collections::HashSet<String>,
    /// The cards a send held back (files being added, words being written) answers, decided
    /// when the user pressed Enter, by conversation (`decide_answer`); a keystroke since
    /// forgets them, and the send decides anew.
    decided: HashMap<String, Vec<String>>,
    /// The conversations shown, the least recent first: those past `THREADS_KEPT` give their
    /// pages back.
    recent: VecDeque<String>,
    /// Conversations from other apps: what this computer holds, the import running, the last one.
    pub import: alpaa_engine::import::ImportView,
    /// The phones as the settings and the pairing screen show them.
    pub phones: alpaa_engine::phone::PhonesView,
    /// The side chats as the engine told them, by conversation (`alpaa_engine::side`).
    pub sides: HashMap<String, alpaa_engine::side::SideChat>,
    /// The briefs of a fresh start as the engine told them, by conversation (`fresh`).
    pub briefs: HashMap<String, alpaa_engine::fresh::Brief>,
    /// The review comments of each conversation's draft read so far (`feedback`), the
    /// conversations whose comments were asked for, and what each one's last send came to.
    feedback: HashMap<String, Vec<alpaa_engine::feedback::Comment>>,
    feedback_read: std::collections::HashSet<String>,
    /// The conversations whose comments were read: only then are they written.
    feedback_loaded: std::collections::HashSet<String>,
    /// The last number given to a comment in this run: never given twice.
    feedback_next: u32,
    feedback_sent: HashMap<String, feedback::Sent>,
    /// What the machine says beside the connectors, for the provider rows (`found`).
    pub found: found::Found,
    /// Files being joined, by conversation: read, kept, fetched (`files`).
    joining: HashMap<String, usize>,
    /// The chips of each conversation's message being edited, shown or aside: in place of its
    /// draft's files while the edit lasts (`edit_files`).
    edit_files: HashMap<String, edit_files::EditChips>,
    /// The conversation where a file could not be joined, until the next join.
    pub join_failed: Option<String>,
    /// The conversation where the editor's selection was asked and nothing came, and why,
    /// until the next join or send.
    pub editor_miss: Option<(String, alpaa_engine::editor::Miss)>,
    /// The conversation the editor is being read for ("" for none shown), while it is.
    pub editor_reading: Option<String>,
    /// The conversation another one's context is being read for ("" for none shown), while it
    /// is; and the one where the conversation picked had no messages, until the next
    /// join or send (`context`).
    pub context_reading: Option<String>,
    pub context_empty: Option<String>,
    /// What "Optimize the instructions" offers in the conversation shown, as last looked at
    /// (`optimize`), and the line it said under a conversation's composer, until a send.
    instructions: Option<(String, alpaa_engine::optimize::Instructions)>,
    pub optimize_said: Option<(String, String)>,
    /// One continuation request per originating conversation, until the actual result arrives.
    python_switches: std::collections::HashSet<String>,
    /// What `/issue` says under the composer of a conversation (its id): an issue or a pull
    /// request being read, or why it could not be (`forge_item`).
    pub forge_said: Option<(String, String)>,
    /// What "Work in a copy" says under the composer of each conversation (by its id): the copy
    /// being made, made, or why it could not be (`copies`), until a send. One per conversation:
    /// the panes each show their own.
    pub copy_said: std::collections::HashMap<String, String>,
    /// What the last sync with no gesture of a conversation's repository came to (`git_sync`),
    /// under its composer, until a send. One per conversation.
    pub sync_said: std::collections::HashMap<String, (String, bool)>,
    /// The folders the user last worked in with a CLI, offered on an empty conversation
    /// without a folder (`worked`): empty until read, or when there are none.
    pub worked_in: Vec<std::path::PathBuf>,
    /// The user's prompt templates of each conversation shown (`templates`).
    templates: templates::Templates,
    /// The editors installed (`editors`): empty until looked for; the look under way.
    editors_look: Option<gpui::Task<()>>,
    editors: Vec<(
        &'static alpaa_engine::editors::Editor,
        alpaa_engine::editors::Start,
    )>,
    /// The editor chosen last in this run, offered first in a project with no choice of its own.
    last_editor: Option<&'static str>,
    /// What the conversation shown declares of scripts (`scripts`), by the conversation it was
    /// looked for, and when; the look under way; the runs as the engine told them.
    scripts: Option<(
        String,
        Result<alpaa_engine::scripts::Listed, alpaa_engine::scripts::Unoffered>,
    )>,
    scripts_looked: Option<(String, std::time::Instant, Vec<std::path::PathBuf>)>,
    scripts_look: Option<gpui::Task<()>>,
    pub script_runs: Vec<alpaa_engine::scripts::Run>,
    /// Each linked folder's TEMP markers as the engine told them (`unfinished`), none kept for a
    /// folder that has none.
    pub unfinished: std::collections::HashMap<std::path::PathBuf, alpaa_engine::unfinished::Marks>,
    /// The turns that ended while the user looked elsewhere (`unseen`), and whether the user
    /// looks at the conversation shown (the window active, on it).
    pub seen: alpaa_engine::unseen::Seen,
    looking: bool,
    /// Last branch the user chose per family (family root to branch id), kept for this run so
    /// opening a family row returns to that branch instead of a sibling updated in the background.
    chosen_branches: HashMap<String, String>,
    /// Branches the user opened before the list held them (`remember_branch`), oldest first.
    unplaced_choices: Vec<String>,
    /// The files' pictures, decoded once.
    pics: files::Pics,
    /// Dictation, the window's one (`crate::dictation`).
    pub dictating: Entity<crate::dictation::Dictating>,
    _pump: Task<()>,
    _imports: Task<()>,
    /// Now and then: a conversation open elsewhere tried again.
    _ticks: Task<()>,
}

impl EventEmitter<Change> for Model {}

impl Model {
    pub fn new(
        engine: Arc<Engine>,
        mut events: UnboundedReceiver<EngineEvent>,
        cx: &mut App,
    ) -> Entity<Model> {
        cx.new(|cx: &mut Context<Model>| {
            let (initial_list, initial_events) = pump::take_initial(&mut events);
            let pump = pump::spawn(initial_events, events, cx);
            let list = initial_list.unwrap_or_else(|| engine.conversations());
            let list_index = index::ListIndex::from_list(&list);
            let connectors = engine.connectors();
            let import = engine.import_view();
            let phones = engine.phones();
            let mut watch = engine.import_watch();
            let imports = cx.spawn(async move |this, cx| {
                while watch.changed().await.is_ok() {
                    let view = watch.borrow_and_update().clone();
                    let told = this.update(cx, |m, cx| {
                        m.import = view;
                        cx.emit(Change::Import);
                        cx.notify();
                    });
                    if told.is_err() {
                        break;
                    }
                }
            });
            // A capture of an import from a file (`A1PA_IMPORT_FILE`): the file picker is the
            // system's, which a script can't drive.
            if let Some(file) = std::env::var_os("A1PA_IMPORT_FILE").filter(|f| !f.is_empty()) {
                engine.import(alpaa_engine::import::What::File(file.into()));
            }
            let ticks = cx.spawn(async move |this, cx| {
                loop {
                    cx.background_executor().timer(TICK).await;
                    if this.update(cx, |m, _| m.tick()).is_err() {
                        break;
                    }
                }
            });
            let projects = engine.projects();
            let schedules = engine.schedules();
            let worklists = engine.worklists();
            let requests = engine
                .requests()
                .into_iter()
                .map(|b| (b.project.clone(), b))
                .collect();
            let dictating = crate::dictation::Dictating::new(&engine, cx);
            // Closing the window stops the microphone (`background`). The entity's handle.
            cx.set_global(crate::background::Microphone(dictating.clone()));
            // The panes as the window left them, their conversations still there.
            let panes = match engine.panes_kept() {
                Some(layout) => alpaa_engine::panes::Panes::from_layout(layout, |id| {
                    list_index
                        .get(&list, id)
                        .is_some_and(|m| m.trashed.is_none())
                }),
                None => Default::default(),
            };
            Model {
                engine,
                list,
                list_index,
                list_rev: 0,
                forks_rev: 0,
                load: None,
                pending_profile: None,
                projects,
                schedules,
                worklists,
                requests,
                prepared_requests: HashMap::new(),
                current: panes.current().cloned(),
                panes,
                edits_aside: HashMap::new(),
                edits_kept: false,
                tabs: false,
                split_moved: false,
                threads: HashMap::new(),
                connectors,
                repos: HashMap::new(),
                unusual_dismissed: std::collections::HashSet::new(),
                git_focus: HashMap::new(),
                drafts: HashMap::new(),
                reveal: None,
                typed_at: None,
                sent: HashMap::new(),
                sent_here: Default::default(),
                decided: HashMap::new(),
                recent: VecDeque::new(),
                import,
                phones,
                sides: HashMap::new(),
                briefs: HashMap::new(),
                feedback: HashMap::new(),
                feedback_read: std::collections::HashSet::new(),
                feedback_loaded: std::collections::HashSet::new(),
                feedback_next: 0,
                feedback_sent: HashMap::new(),
                found: Default::default(),
                joining: HashMap::new(),
                edit_files: HashMap::new(),
                join_failed: None,
                editor_miss: None,
                editor_reading: None,
                context_reading: None,
                context_empty: None,
                instructions: None,
                optimize_said: None,
                python_switches: Default::default(),
                forge_said: None,
                copy_said: Default::default(),
                sync_said: Default::default(),
                worked_in: Vec::new(),
                templates: Default::default(),
                editors: Vec::new(),
                editors_look: None,
                last_editor: None,
                scripts: None,
                scripts_looked: None,
                scripts_look: None,
                script_runs: Vec::new(),
                unfinished: Default::default(),
                seen: Default::default(),
                looking: false,
                chosen_branches: HashMap::new(),
                unplaced_choices: Vec::new(),
                pics: Default::default(),
                _pump: pump,
                _imports: imports,
                _ticks: ticks,
                dictating,
            }
        })
    }

    /// The conversations the panes show, while another process holds them, tried again.
    fn tick(&mut self) {
        for id in self.panes.convs() {
            if self.threads.get(id).is_some_and(|t| t.elsewhere) {
                self.engine.open(id);
            }
        }
    }

    /// The conversations not in the trash.
    pub fn visible(&self) -> impl Iterator<Item = &Meta> {
        self.list.iter().filter(|m| m.trashed.is_none())
    }

    /// The conversations as the list shows them: one row per family of branches.
    pub fn families(&self) -> Vec<crate::family::Family> {
        crate::family::families(&self.list)
    }

    /// Remembers `id` as the active branch of its family for this run.
    pub(super) fn remember_branch(&mut self, id: &str) {
        let Some(root) = self.list_index.root_of(&self.list, id) else {
            // Not in the list yet (opened before its snapshot): chosen again once it is there.
            // Owned: the id waits past this call (one or two at most, the oldest let go).
            self.unplaced_choices.retain(|c| c != id);
            if self.unplaced_choices.len() == UNPLACED_CHOICES {
                self.unplaced_choices.remove(0);
            }
            self.unplaced_choices.push(id.to_string());
            return;
        };
        // A later choice placed: what waited before it is older, and no longer the user's.
        self.unplaced_choices.clear();
        if self.chosen_branches.get(root).map(String::as_str) == Some(id) {
            return;
        }
        // Owned: the map outlives the list snapshot (at most one pair per family visited).
        self.chosen_branches
            .insert(root.to_string(), id.to_string());
    }

    /// The choices made before the list held their conversation, made now that a snapshot came.
    pub(super) fn place_choices(&mut self) {
        for id in std::mem::take(&mut self.unplaced_choices) {
            self.remember_branch(&id);
        }
    }

    /// Remembers a newly forked `branch_id` under `parent_id`'s family right away, before the
    /// next `Conversations` snapshot brings the branch into `self.list`.
    fn remember_branch_under(&mut self, parent_id: &str, branch_id: &str) {
        let root = self
            .list_index
            .root_of(&self.list, parent_id)
            .unwrap_or(parent_id);
        // Owned: the map keeps the root and branch id past this call.
        self.chosen_branches
            .insert(root.to_string(), branch_id.to_string());
    }

    /// Which branch of `family` a list row, shortcut, menu, or palette entry represents and opens.
    pub fn family_member<'a>(&self, family: &'a crate::family::Family) -> &'a String {
        crate::family::pick_member(
            family,
            self.current.as_deref(),
            |m| self.panes.holds(m),
            self.chosen_branches.get(&family.root).map(String::as_str),
            |m| self.threads.get(m).is_some_and(|t| t.at_work()),
            self.seen.worst(family.members.iter()).map(|(m, _)| m),
        )
    }

    /// Metadata of the branch `family_member` picks for `family`, falling back to `family.latest`.
    pub fn family_meta<'a>(&'a self, family: &'a crate::family::Family) -> &'a Meta {
        self.meta(self.family_member(family))
            .unwrap_or(&family.latest)
    }

    /// The thread of the conversation shown (the active pane's).
    pub fn thread(&self) -> Option<&Thread> {
        self.thread_of(self.current.as_deref())
    }

    /// The thread of conversation `id` (a pane's).
    pub fn thread_of(&self, id: Option<&str>) -> Option<&Thread> {
        id.and_then(|id| self.threads.get(id))
    }

    /// Shows a conversation where the user is: in the pane that shows it already, else in the
    /// active pane; opened on first use (or once it gave its pages back).
    pub fn select(&mut self, id: &str, cx: &mut Context<Model>) {
        self.show_in_pane(id, true, cx);
    }

    /// Conversation `id` in the active pane; `by_user`: the user opened it, rather than a1pa
    /// in the place of one gone.
    pub(super) fn show_in_pane(&mut self, id: &str, by_user: bool, cx: &mut Context<Model>) {
        // Owned: the pane keeps it.
        self.panes.show(Some(id.to_string()));
        self.opened(id, by_user, cx);
        self.panes_changed(cx);
    }

    /// Conversation `id` shows in a pane now: opened, its unseen end seen, its pages kept;
    /// `by_user`: the user opened it (a mark they put by hand goes too), rather than a1pa (the
    /// panes of the last run, a pane brought back by Undo, one in the place of one gone).
    fn opened(&mut self, id: &str, by_user: bool, cx: &mut Context<Model>) {
        self.remember_branch(id);
        // Opened: what ended there unseen is seen.
        if by_user {
            self.seen.clear(id);
        } else {
            self.seen.looked(id);
        }
        let t = self.threads.entry(id.to_string()).or_default();
        // Shown from here: a card that waited unseen counts its 1.5 s from now.
        t.asks.shown();
        if !t.opened || t.elsewhere {
            self.engine.open(id);
        }
        self.visit(id);
        cx.emit(Change::Thread(id.to_string()));
        cx.emit(Change::List);
        cx.notify();
    }

    /// A conversation shown now: those shown long before give their pages back, never one a
    /// pane shows.
    fn visit(&mut self, id: &str) {
        self.recent.retain(|r| r != id);
        self.recent.push_back(id.to_string());
        while self.recent.len() > THREADS_KEPT {
            let Some(k) = self.recent.iter().position(|r| !self.panes.holds(r)) else {
                break;
            };
            let Some(old) = self.recent.remove(k) else {
                break;
            };
            if let Some(t) = self.threads.get_mut(&old) {
                t.unload_all();
            }
        }
    }

    /// Opens a conversation on one of its messages (by its index in the conversation's log):
    /// the thread loads what it needs around it and scrolls there.
    pub fn reveal(&mut self, id: &str, index: u64, cx: &mut Context<Model>) {
        if self.current.as_deref() != Some(id) {
            self.select(id, cx);
        }
        self.reveal = Some((id.to_string(), index));
        cx.emit(Change::Reveal(index));
        cx.notify();
    }

    /// A new conversation, shown at once.
    pub fn new_conversation(&mut self, cx: &mut Context<Model>) -> String {
        // It works in the folders of the conversation the user was in, the same one shown.
        let folders = self.folders();
        self.new_conversation_in(folders, cx)
    }

    /// A new conversation working in `folders` (a project's, from the list), opened.
    pub fn new_conversation_in(
        &mut self,
        folders: Vec<std::path::PathBuf>,
        cx: &mut Context<Model>,
    ) -> String {
        let meta = self.engine.create_in(folders);
        // A profile chosen on the empty screen goes with the conversation, on its connector.
        if let Some((connector, profile)) = self.pending_profile.take()
            && meta.pick.as_ref().is_none_or(|p| p.connector == connector)
        {
            self.engine.set_profile(&meta.id, Some(profile));
        }
        if let Some(f) = self.folder() {
            self.git_focus.insert(meta.id.clone(), f);
        }
        let id = meta.id.clone();
        self.upsert_front(meta);
        self.threads.insert(
            id.clone(),
            Thread {
                count: Some(0),
                ..Thread::default()
            },
        );
        self.engine.open(&id);
        // In the active pane. Owned: the pane keeps it.
        self.panes.show(Some(id.clone()));
        self.remember_branch(&id);
        self.visit(&id);
        cx.emit(Change::List);
        cx.emit(Change::Thread(id.clone()));
        self.panes_changed(cx);
        id
    }

    /// A branch of conversation `id` cut before message `at`, with the user's message on it (an
    /// edit, a new answer): its message comes into view as one just sent. Its id.
    pub fn branch(&mut self, id: &str, at: u64, text: String) -> Option<String> {
        let meta = self.engine.branch(id, at, Some(text))?;
        self.remember_branch_under(id, &meta.id);
        self.sent.insert(meta.id.clone(), Instant::now());
        // Copied: a branch asked here is this window's turn (`sent_here`).
        self.sent_here.insert(meta.id.clone());
        Some(meta.id)
    }

    /// `branch` for an edit: its words and its chips go on the branch as they are (a chip taken
    /// out of the edit is not on it).
    pub fn branch_edit(
        &mut self,
        id: &str,
        at: u64,
        out: alpaa_engine::conversations::Out,
    ) -> Option<String> {
        let meta = self.engine.branch_edit(id, at, out)?;
        self.remember_branch_under(id, &meta.id);
        // Copied: the branch's id keys the time it was sent and is answered.
        self.sent.insert(meta.id.clone(), Instant::now());
        // Copied: an edit sent here is this window's turn (`sent_here`).
        self.sent_here.insert(meta.id.clone());
        Some(meta.id)
    }

    /// `branch_edit` answered by another model (`pick`): the edit sent to several models.
    pub fn branch_edit_to(
        &mut self,
        id: &str,
        at: u64,
        out: alpaa_engine::conversations::Out,
        pick: alpaa_core::Pick,
    ) -> Option<String> {
        let meta = self.engine.branch_edit_to(id, at, out, pick)?;
        // Copied: the branch's id keys the time it was sent; asked here, it is this window's.
        self.sent.insert(meta.id.clone(), Instant::now());
        self.sent_here.insert(meta.id.clone());
        Some(meta.id)
    }

    /// Whether the user is typing (a key in the last 1.5 s): what appears on its own then
    /// takes neither the focus nor the Enter key (AGENTS.md §3, "Focus").
    pub fn typing(&self) -> bool {
        crate::guard::typing_for(self.typed_at, Instant::now()).is_some()
    }

    /// A keystroke at `at`: the cards waiting that showed 1.5 s without one take the user's
    /// message from then on (`Asks::typed`).
    pub fn typed(&mut self, at: Instant) {
        let before = self.typed_at;
        if before.is_some_and(|b| b >= at) {
            return;
        }
        for t in self.threads.values_mut() {
            t.asks.typed(before, at);
        }
        self.typed_at = Some(at);
        self.decided.clear();
    }

    /// A send to conversation `id` is held back (files being added, words being written): the
    /// cards it answers are those that take a message now, as the user pressed Enter, not when
    /// it goes.
    pub fn decide_answer(&mut self, id: &str) {
        let cards = self
            .threads
            .get(id)
            .map(|t| t.asks.armed_cards(self.typed_at))
            .unwrap_or_default();
        // Owned: kept until the held send goes.
        self.decided.insert(id.to_string(), cards);
    }

    /// The cards a message sent now to conversation `id` answers: those decided when a held
    /// send was asked, else those that take a message now.
    fn cards_for(&mut self, id: &str) -> Vec<String> {
        match self.decided.remove(id) {
            Some(cards) => cards,
            None => self
                .threads
                .get(id)
                .map(|t| t.asks.armed_cards(self.typed_at))
                .unwrap_or_default(),
        }
    }

    /// Whether the user sent a message to conversation `id` a moment ago (not a queued one
    /// leaving on its own, not one sent to another conversation).
    pub fn just_sent(&self, id: &str) -> bool {
        self.sent.get(id).is_some_and(|t| t.elapsed() < JUST_SENT)
    }
}
