//! a1pa's engine: conversations, turns, connectors, usage (AGENTS.md §6).
//!
//! It runs on its own tokio runtime. The UI calls `Engine`'s methods and reads `EngineEvent`s
//! from one channel. The methods never block the caller: state changes in RAM at once, work and
//! files go to the runtime.

pub mod activity;
pub mod adding;
pub mod agents;
pub mod approval;
mod approvals;
mod attach;
mod auxiliary;
pub mod background;
pub mod bang;
pub mod bench;
mod branch;
pub mod browser;
pub mod changes;
mod chat;
pub mod cleanup;
pub mod clip;
pub mod clis;
mod coding;
pub mod command_line;
mod commit_msg;
pub mod config;
pub mod connect;
pub mod context;
pub mod conversations;
pub mod copies;
pub mod cutover;
pub mod debug_state;
pub mod demo;
pub mod detect;
mod diagnostic;
pub mod dictation;
pub mod discord;
mod drafts;
pub mod editor;
pub mod editors;
pub mod effort;
mod events;
pub mod export;
mod fan;
pub mod feedback;
pub mod files;
pub mod fold;
pub mod forge;
pub mod fork;
pub mod fresh;
pub mod git;
pub mod git_sync;
pub mod goal;
pub mod google;
pub mod goto;
pub mod heavy;
pub mod history;
pub mod hook;
/// The watchdog of the CLIs (Windows): when a1pa ends, a program an agent's command opened with a
/// window outlives it, the rest ends (docs/CONNECTORS.md §1.2).
pub mod guard {
    pub use alpaa_connectors::{GUARD_ARG as ARG, guard_watchdog as watchdog};

    /// The CLIs this run starts get the watchdog: this binary, where it is now (`versions`).
    pub fn serve() {
        alpaa_connectors::serve_guard(crate::versions::own_exe);
    }
}
pub mod cli_agents;
pub mod host;
pub mod image_gen;
pub mod import;
pub mod instance;
pub mod jobs;
mod joined;
pub mod key_models;
pub mod keys;
pub mod lang;
mod leave;
mod limits;
pub mod login_env;
pub mod logs;
pub mod long_path;
pub mod longrun;
pub mod machine;
pub mod marks;
pub mod mcp;
pub mod motion;
pub mod moving;
pub mod notify;
pub mod optimize;
pub mod outside;
pub mod own_git;
pub mod own_models;
pub mod palette;
pub mod panes;
pub mod phone;
pub mod picks;
pub mod pins;
mod plans;
pub mod plus;
mod power;
pub mod presets;
pub mod prices;
pub mod profile;
pub mod progress;
pub mod project_icon;
pub mod projects;
pub mod providers;
pub mod purge;
pub mod python;
pub mod questions;
pub mod reading;
mod reads;
pub mod ready;
pub mod recent;
pub mod redirect;
pub mod requests;
pub mod resets;
pub mod resolve;
mod rest;
pub mod resume;
mod review;
pub mod rooms;
pub mod rotation;
mod saver;
pub mod schedules;
mod scratch;
pub mod scripts;
pub mod search;
pub mod sections;
pub mod sent_files;
pub mod servers;
pub mod setting_list;
mod settings;
mod shared;
pub mod shell;
pub mod show_image;
pub mod side;
pub mod skills;
pub mod slash;
mod snooze;
pub mod speed;
pub mod stash;
pub mod stream;
pub mod subchats;
pub mod suggest;
mod sync;
pub mod tally;
pub mod timeline;
pub mod timing;
pub mod titles;
pub mod todos;
pub mod tool_rules;
pub mod tools;
pub mod unfinished;
pub mod unseen;
pub mod update;
pub mod usage;
pub mod user_mcp;
pub mod versions;
pub mod waiting;
mod waits;
pub mod wake;
pub mod web_search;
pub mod words;
pub mod worklists;

use std::collections::{HashMap, VecDeque};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use alpaa_core::{Pick, Provider, Usage};
use parking_lot::{Mutex, RwLock};
use tokio::runtime::{Handle, Runtime};
use tokio::sync::mpsc::{UnboundedReceiver, unbounded_channel};

/// A program the user named, found as a shell finds it (the terminal's external editor).
pub use alpaa_connectors::find_program;
pub use alpaa_memory::Root;
pub use approvals::tests_without_card_guard;
use chat::Chat;
pub use chat::{Began, LINE, Strategy, TurnState, switch_list};
use config::{Config, ConnectorConfig, Paths};
use conversations::{Conversations, Meta};
use drafts::{LOCAL, Writer};
pub use events::{ConnectorView, EngineEvent, Failure, FailureKind, Link};
use saver::Saver;
pub use saver::tests_without_disk_flush;
use usage::UsageBook;

/// Builds a connector's provider from its config and what it is built with (the app passes
/// `connect::factory(..)`; tests and demos pass fakes).
pub type Factory =
    Arc<dyn Fn(&ConnectorConfig, &Build<'_>) -> Option<Arc<dyn Provider>> + Send + Sync>;

/// What the engine builds its connectors with: where a1pa keeps its files (`Build` reads as
/// them), and what the settings say of their calls.
pub struct Build<'a> {
    pub paths: &'a Paths,
    /// The API keys keep their cache an hour where the provider offers it
    /// (`Config::long_cache`).
    pub long_cache: bool,
}

impl std::ops::Deref for Build<'_> {
    type Target = Paths;

    fn deref(&self) -> &Paths {
        self.paths
    }
}
/// A request's cost in micro-USD.
pub type Pricer = Arc<dyn Fn(&Pick, &Usage) -> u64 + Send + Sync>;

pub struct Options {
    pub paths: Paths,
    pub factory: Factory,
    pub pricer: Pricer,
}

pub(crate) struct Inner {
    pub paths: Paths,
    pub config: RwLock<Config>,
    pub providers: RwLock<HashMap<String, Arc<dyn Provider>>>,
    pub factory: Factory,
    pub pricer: Pricer,
    pub convs: Mutex<Conversations>,
    pub chats: Mutex<HashMap<String, Arc<Chat>>>,
    /// The kept journals of parents deleted for good that branches still read (`chat::past`),
    /// opened on first use, closed when the last branch that reads one goes (`purge`).
    pub(crate) pasts: Mutex<HashMap<String, alpaa_memory::Memory>>,
    /// One opening at a time per conversation: the others wait and find it open, and an arriving
    /// interactive caller upgrades an in-progress background open via priority inheritance.
    pub opening: Mutex<HashMap<String, Arc<chat::OpenGate>>>,
    /// In-flight remote opens per `Writer` (`chat::open::WRITER_URGENT_CAP`), distinguishing
    /// interactive remote front ends (`a1pa-tui`, phone) from bulk bridge floods.
    pub(crate) writer_opens: Mutex<HashMap<drafts::Writer, usize>>,
    /// Caps concurrent background/remote blocking disk opens and meta rereads (`chat::open`,
    /// `shared`) so a burst of opens cannot explode Tokio's blocking thread pool. Wrapped in `Arc`
    /// so `acquire_owned()` can move each permit into its `spawn_blocking` closure.
    pub(crate) open_permits: Arc<tokio::sync::Semaphore>,
    /// Dedicated permits for interactive UI opens (`OpenPriority::Urgent`) so opening or clicking
    /// a conversation never waits behind hundreds of background or bridge opens.
    pub(crate) urgent_open_permits: Arc<tokio::sync::Semaphore>,
    /// Per conversation, the user's messages not logged yet, in the order sent, each with the
    /// other models it goes to (`fan`).
    pub lanes: Mutex<HashMap<String, VecDeque<fan::Laned>>>,
    /// Per conversation, the branches its last message went to on other models (`fan`): a stop
    /// stops them too.
    pub fanned: Mutex<HashMap<String, Vec<String>>>,
    /// Per conversation, the words of the command of its CLI the user sent last, until a turn
    /// sends it to the CLI as typed (`Engine::command_next`).
    pub cli_commands: Mutex<HashMap<String, slash::CliCommand>>,
    /// The clients' calls whose messages were logged, by this run or by an earlier one whose
    /// receipts it read at the start (`chat::again`): sent again here, they run no more.
    pub logged_calls: Mutex<chat::again::LoggedCalls>,
    /// The files joined to messages, for every conversation (`files`).
    pub files: files::Store,
    pub usage: Mutex<UsageBook>,
    /// What every call consumed, day by day (`tally`).
    pub tally: Arc<tally::Tally>,
    /// The clock of each turn at work, which counts the agents' time into the tally (`timing`).
    pub clocks: timing::Clocks,
    pub links: Mutex<HashMap<String, Link>>,
    /// Connectors at a usage limit (of their account, or of some of their models), by id.
    pub limits: Mutex<HashMap<String, limits::Held>>,
    pub saver: Arc<Saver>,
    pub events: events::Outlet,
    pub rt: Handle,
    /// The local MCP server.
    pub mcp: mcp::Server,
    /// The local Discord reverse-bridge for Sunbird (Discord Phoenix).
    pub discord: discord::Bridge,
    pub git: git::GitLocks,
    /// The browser built in, and the pages the agents opened in it (`browser`): nothing runs
    /// while no page is open.
    pub browser: browser::Browser,
    pub browser_tabs: browser::answer::Tabs,
    /// Maintenance at rest: how long a conversation stays idle first, and the bytes from which
    /// its active segments are closed to be sealed.
    pub maintenance: Mutex<(std::time::Duration, u64)>,
    /// The index of what was said, for the palette's search.
    pub search: Arc<search::Search>,
    /// What reads an account's plan windows at rest, once the app asks for them
    /// (`Engine::read_plans`): none in tests, which never start a real CLI.
    pub plans: std::sync::OnceLock<connect::PlanReader>,
    /// What reads an API key's model list at rest, once the app asks for it
    /// (`Engine::read_models`): none in tests, which never ask a real provider.
    pub models: std::sync::OnceLock<key_models::ModelReader>,
    /// The lists the keys' providers last gave, kept across restarts (`key_models`).
    pub(crate) key_lists: key_models::Lists<alpaa_connectors::ListedModel>,
    /// The models the accounts' CLIs last told, kept across restarts (`plans`).
    pub(crate) account_lists: key_models::Lists<alpaa_connectors::OfferedModel>,
    /// How often each account's windows are read at rest (`plans::cadence`), in memory.
    pub cadence: plans::cadence::Cadence,
    /// The accounts signing in apart (`Engine::sign_in_apart`), one login each, in memory.
    pub(crate) aparts: connect::Aparts,
    /// Whether the Claude accounts' own sessions joined the store they share, at the start
    /// (`Inner::join_claude_sessions`): a call that keeps a session waits for it.
    pub(crate) sessions_joined: tokio::sync::watch::Sender<bool>,
    /// What each linked folder holds, for the skills' conditions (`skills`), in memory.
    pub skill_facts: skills::engine::FolderFacts,
    /// The work left unfinished in each linked folder, its TEMP markers (`unfinished`), in
    /// memory.
    pub(crate) unfinished: unfinished::Index,
    /// What turns left heavy in each repository the git panel looks at, and who named it
    /// (`heavy`), in memory.
    pub(crate) weights: heavy::Weights,
    /// What reads the commands an account's CLI announces in a conversation's folders, once the
    /// app gives it (`Engine::read_commands`), and what they read (`slash::folders`).
    pub commands: std::sync::OnceLock<connect::CommandReader>,
    /// What has a ChatGPT account's Codex make an image, once the app gives it
    /// (`Engine::make_images`): none in tests, which never start a real CLI.
    pub imager: std::sync::OnceLock<connect::ImageMaker>,
    /// The connectors resting at their image limit (`image_gen`), in memory.
    pub(crate) image_resting: image_gen::Resting,
    pub folder_commands: Mutex<slash::folders::Folders>,
    /// What spends a ChatGPT account's banked resets, once the app gives it, and the attempts
    /// not answered yet (`resets`).
    pub resets: resets::Resets,
    /// Conversations deleted for good: the sessions' eraser once the app gives it, and the
    /// upkeep's pass at work (`purge`).
    pub purge: purge::Purge,
    /// The machine a scenario pretends to run on (`demo::seed`): set, no account CLI of the
    /// user's starts and no server of the machine is probed (`demo::machine`).
    pub pretend: std::sync::OnceLock<demo::machine::Machine>,
    /// What this process knows of the files another process may write too (`shared`).
    pub shared: shared::Shared,
    /// Conversations from other apps (`Engine::import`).
    pub import: import::Importer,
    /// Where the user was reading each conversation (`Engine::reading`).
    pub reading: reading::Reading,
    /// The window's panes as they were left (`Engine::panes_kept`).
    pub(crate) panes: panes::PaneBook,
    /// The list's projects: each folder's, and what the user said of them (`Engine::projects`).
    pub projects: projects::ProjectBook,
    /// Itself, for work started on a borrow that outlives the call (the search of a folder's
    /// project, `projects`); set once, right after it is made.
    pub me: std::sync::OnceLock<std::sync::Weak<Inner>>,
    /// What the disk's maintenance did since the start (`Engine::cleanup_report`).
    pub cleanup: Mutex<cleanup::CleanupReport>,
    /// The draft as each front end last had it (`drafts`).
    pub drafts: drafts::Bases,
    /// The drafts put aside (`Engine::stash`).
    pub stash: stash::Stash,
    /// The texts cleared from a field, for the composer's history (`Engine::keep_cleared`).
    pub(crate) cleared: history::Cleared,
    /// What conversations' coding agents wait on the user for (`approvals`).
    pub approvals: Arc<approvals::Approvals>,
    /// The work conversations' coding agents run in the background (`jobs`).
    pub(crate) jobs: jobs::Jobs,
    /// External interpreters, deliberately kept only for this engine's lifetime.
    pub(crate) python: python::Kernels,
    /// The CLIs' own subagents running, with their threads (`cli_agents`).
    pub(crate) cli_agents: cli_agents::Running,
    /// When a command of the command line last read each conversation it waits on
    /// (`command_line::AWAITED`).
    pub(crate) cli_awaited: parking_lot::Mutex<HashMap<String, std::time::Instant>>,
    /// The commands the user runs with `!` in a composer (`bang`).
    pub(crate) shells: bang::Shells,
    /// What each conversation was in the middle of when an earlier engine stopped (`waits`).
    pub waits: waits::Waits,
    /// The account CLIs whose version a1pa cannot work with (`clis`).
    pub clis: clis::Clis,
    /// The side questions being answered, by conversation, to stop them (`side`).
    pub sides: side::Sides,
    /// The briefs of fresh starts being written (`fresh`).
    pub briefs: fresh::Briefs,
    /// The conversations put in Plan while a turn worked: that turn's reply is no plan
    /// (`plus::plan`).
    pub plan_late: Mutex<std::collections::HashSet<String>>,
    /// The engine lets its data folder go (`leave`).
    pub leaving: AtomicBool,
    /// Nothing new begins until then, asked again while another app takes the work (`moving`).
    pub held_until: Mutex<Option<std::time::Instant>>,
    /// The quit of a move waits for no window (`moving::Leave::AtOnce`).
    pub leaves_at_once: AtomicBool,
    /// Settings changed quietly (`set_config_quiet`) since the last broadcast: ensures `host::hub`
    /// still sends `Out::Config` even if no conversation metadata changed alongside it.
    pub(crate) config_dirty: AtomicBool,
    /// What clients asked, by call, so a call asked twice runs once (`host`).
    pub calls: host::Calls,
    /// The phones: who gets in, and their routes while this process hosts (`phone`).
    pub phones: phone::Phones,
    /// a1pa's own updates (`update`).
    pub(crate) update: update::Keeper,
    /// Servers' model lists being read, or that failed (`servers`).
    pub servers: servers::Listings,
    /// a1pa's own Git Bash, where the machine has none (`own_git`).
    pub git_bash: own_git::Keeper,
    /// The wake-up of the soonest snooze to end (`snooze`).
    pub snooze: snooze::Alarm,
    /// The wake-up of the soonest of the conversations' own wake-ups (`wake`).
    pub wakes: wake::Alarm,
    /// The CLIs' calls that wait on their questions to the user (`questions`).
    pub questions: questions::Waiters,
    /// The scheduled tasks, and the alarm of the soonest run (`schedules`).
    pub schedules: schedules::Book,
    /// Held from taking the list of conversations to telling it (`emit_conversations`): lists
    /// told from two threads go in the order they were taken, the last never older.
    pub listing: Mutex<()>,
    /// When the turn at work in each conversation began (`chat::Began`). Locked last: taken
    /// while a conversation's state is held, never the other way.
    pub began: Mutex<HashMap<String, chat::Began>>,
    /// Conversations that launch conversations: their mail and reports (`subchats`).
    pub subchats: subchats::Book,
    /// Per conversation whose turn's queue sent another one at once, where the turn to review
    /// began (`review`): one review for both, once it rests. In memory only.
    pub reviews: Mutex<HashMap<String, u64>>,
    /// Per conversation whose goal runs its rounds, where the first turn the review skipped for
    /// it began (`review`): its work is read from there once the goal is met. In memory only.
    pub(crate) goal_work: Mutex<HashMap<String, u64>>,
    /// Per conversation, where the last review report whose findings were counted addressed lies
    /// in its journal (`review::addressed`): a turn asked again counts none twice. In memory only.
    pub(crate) addressed: Mutex<HashMap<String, u64>>,
    /// The folders a CLI last worked in, read once for every front end (`import::worked`).
    pub(crate) worked: Mutex<import::worked::Seen>,
    /// The working copies left behind with work in them and the setups running (`copies`). In
    /// memory only.
    pub(crate) copies: copies::Kept,
    /// Read by a fetch of an agent's program from before its stage until its connector runs it,
    /// written by the sweep of what no connector runs (`agents::fetched::tidy`): the sweep never
    /// takes away what a fetch is making.
    pub(crate) programs: tokio::sync::RwLock<()>,
    /// The projects' scripts at work or ended, and their services' ports (`scripts`). In memory
    /// only.
    pub(crate) scripts: scripts::Scripts,
    /// The icons found in the projects' folders (`project_icon`). In memory only.
    pub(crate) project_icons: project_icon::Found,
    /// The files optimizing works may change, kept so they can be put back (`optimize`).
    pub(crate) optimized: optimize::Kept,
    /// What the instruction files weighed as first measured, to see one grow fast (`optimize`).
    pub(crate) instruction_sizes: optimize::Sizes,
    /// What each optimized instruction file weighed once its work ended (`optimize`).
    pub(crate) optimized_since: optimize::Since,
    /// Which rules a folder keeps in one tool only its shared file does not say yet
    /// (`tool_rules::judge`).
    pub(crate) tool_rules: tool_rules::judge::Judge,
    /// The bytes a token of each model, learned on its counts this run (`context`).
    pub(crate) rates: context::Rates,
    /// The work lists, and the work a1pa leads on them (`worklists`).
    pub(crate) worklists: worklists::Book,
    /// Per-project external requests boards, notifications, and orchestrator auto-relay (`requests`).
    pub(crate) requests: requests::Book,
}

/// The engine. Its methods never block the caller.
pub struct Engine {
    pub(crate) inner: Arc<Inner>,
    /// The runtime of its own (`start`), ended with it; none on another's (`start_on`).
    _rt: Option<Runtime>,
}

#[derive(Clone, Copy)] // The same scope applies to each reviewer stopped with its conversation.
enum StopScope {
    Explicit,
    Trash,
}

/// An engine on a runtime not its own (`start_on`, a test's) stops what works, writes what waits
/// and lets its files go when it is dropped (`Inner::let_go`): that runtime, which keeps the
/// engine's tasks, ends after the test's temporary folder is removed. a1pa's engines run on their
/// own (`start`): their tasks end with them, after they quit or hand their folder over
/// (`shutdown`, `hand_over`).
impl Drop for Engine {
    fn drop(&mut self) {
        if self._rt.is_none() {
            self.inner.let_go();
        }
    }
}

impl Engine {
    /// Starts the engine on a runtime of its own. One runs per data folder: the front end that
    /// starts it hosts the others (`host`).
    pub fn start(options: Options) -> std::io::Result<(Engine, UnboundedReceiver<EngineEvent>)> {
        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(4)
            .thread_name("alpaa-engine")
            .enable_all()
            .build()?;
        // Cloned: the engine's parts keep a handle; the runtime itself stays in `_rt`.
        let (mut engine, rx) = Engine::start_on(rt.handle().clone(), options);
        engine._rt = Some(rt);
        Ok((engine, rx))
    }

    /// Starts the engine on an existing runtime (tests). Reads its files at once: the settings,
    /// the list of conversations, the usage (small files, before any window shows).
    pub fn start_on(rt: Handle, options: Options) -> (Engine, UnboundedReceiver<EngineEvent>) {
        // The engine's own tests never flush the memories' journals to the disk itself, nor wait
        // between two of their batches, whatever test ran first in the process (the saver's
        // files skip it under `cfg(test)` already): a disk under load made a message's receipt
        // wait seconds, then tens of seconds, in the tests that happened to run first.
        #[cfg(test)]
        tests_without_disk_flush();
        let (tx, rx) = unbounded_channel();
        let saver = Saver::new(rt.clone());
        // The settings and the usage as read now are what the saver knows of them: what another
        // process writes from here on is merged in, never written over.
        let config = Config::load_known(&options.paths.config, &saver);
        let convs = Conversations::load(&options.paths.conversations(), saver.clone());
        let usage = UsageBook::load_known(&options.paths.usage(), &saver);
        let tally = tally::Tally::load(&options.paths.data, rt.clone());
        let search = search::Search::new(&options.paths.data);
        let phones = phone::Phones::new(&options.paths.data);
        let importer = import::Importer::new(&options.paths);
        let reading = reading::Reading::load(&options.paths.data, saver.clone());
        // Shared: the lists' files are written by the one saver.
        let key_lists =
            key_models::Lists::load(&options.paths.data, "models.json", Arc::clone(&saver));
        let account_lists = key_models::Lists::load(
            &options.paths.data,
            "account-models.json",
            Arc::clone(&saver),
        );
        // Shared: the layout's file is written by the one saver.
        let panes = panes::PaneBook::load(&options.paths.data, Arc::clone(&saver));
        let projects = projects::ProjectBook::load(&options.paths.data, saver.clone());
        // Shared: the tasks' file is written by the one saver.
        let schedules = schedules::Book::load(&options.paths.data, Arc::clone(&saver));
        let stash = stash::Stash::load(&options.paths.data, saver.clone());
        // Shared: its file is written by the one saver.
        let cleared = history::Cleared::load(&options.paths.data, Arc::clone(&saver));
        let waiting = waits::Waits::load(&options.paths.data);
        let store = files::Store::new(&options.paths.data);
        let optimized = optimize::Kept::new(&options.paths.data);
        let optimized_since = optimize::Since::new(&options.paths.data);
        let tool_rules = tool_rules::judge::Judge::new(&options.paths.data);
        let worklists = worklists::Book::load(&options.paths.data);
        // Shared: relayed request IDs are written by the one saver.
        let requests = requests::Book::load(&options.paths.data, Arc::clone(&saver));
        // The user's own browsers only for a run on their own home, never a throwaway one.
        let browser = browser::Browser::new(
            &options.paths.data,
            if options.paths.real_home() {
                browser::user::roots()
            } else {
                Vec::new()
            },
        );
        let (pricer, priced) = prices::with_user_prices(options.pricer);
        let inner = Arc::new(Inner {
            paths: options.paths,
            config: RwLock::new(config),
            providers: RwLock::new(HashMap::new()),
            factory: options.factory,
            pricer,
            convs: Mutex::new(convs),
            chats: Mutex::new(HashMap::new()),
            pasts: Mutex::new(HashMap::new()),
            opening: Mutex::new(HashMap::new()),
            writer_opens: Mutex::new(HashMap::new()),
            // Shared Arc semaphores: `acquire_owned()` moves each permit into `spawn_blocking`.
            open_permits: Arc::new(tokio::sync::Semaphore::new(chat::OPEN_CONCURRENCY)),
            urgent_open_permits: Arc::new(tokio::sync::Semaphore::new(
                chat::URGENT_OPEN_CONCURRENCY,
            )),
            lanes: Mutex::new(HashMap::new()),
            fanned: Mutex::new(HashMap::new()),
            cli_commands: Mutex::new(HashMap::new()),
            logged_calls: Mutex::new(chat::again::LoggedCalls::default()),
            files: store,
            usage: Mutex::new(usage),
            tally,
            clocks: timing::Clocks::default(),
            links: Mutex::new(HashMap::new()),
            limits: Mutex::new(HashMap::new()),
            // Lazily allocated only for accounts whose summary calls report an outage.
            saver,
            events: events::Outlet::new(tx),
            rt,
            mcp: mcp::Server::default(),
            discord: discord::Bridge::default(),
            git: git::GitLocks::default(),
            browser,
            browser_tabs: browser::answer::Tabs::default(),
            maintenance: Mutex::new((rest::REST, rest::ROLL)),
            search,
            plans: std::sync::OnceLock::new(),
            models: std::sync::OnceLock::new(),
            key_lists,
            account_lists,
            cadence: plans::cadence::Cadence::default(),
            aparts: connect::Aparts::default(),
            sessions_joined: tokio::sync::watch::channel(false).0,
            skill_facts: Default::default(),
            unfinished: Default::default(),
            weights: Default::default(),
            commands: std::sync::OnceLock::new(),
            imager: std::sync::OnceLock::new(),
            image_resting: Default::default(),
            folder_commands: Mutex::new(slash::folders::Folders::default()),
            resets: resets::Resets::default(),
            purge: purge::Purge::default(),
            // A scenario's engine pretends its machine whichever front end starts it (a terminal
            // taking over from a scenario's window too): no CLI of the user's ever starts for it.
            pretend: match std::env::var_os("A1PA_SCENARIO").filter(|s| !s.is_empty()) {
                Some(_) => std::sync::OnceLock::from(demo::machine::Machine::from_env()),
                None => std::sync::OnceLock::new(),
            },
            shared: shared::Shared::new(),
            import: importer,
            reading,
            panes,
            projects,
            me: std::sync::OnceLock::new(),
            cleanup: Mutex::new(cleanup::CleanupReport::default()),
            drafts: drafts::Bases::default(),
            stash,
            cleared,
            approvals: Arc::default(),
            jobs: jobs::Jobs::default(),
            python: python::Kernels::default(),
            cli_agents: Default::default(),
            cli_awaited: Default::default(),
            shells: bang::Shells::default(),
            waits: waiting,
            clis: clis::Clis::load(),
            sides: side::Sides::default(),
            briefs: fresh::Briefs::default(),
            plan_late: Mutex::default(),
            leaving: AtomicBool::new(false),
            held_until: Mutex::new(None),
            leaves_at_once: AtomicBool::new(false),
            config_dirty: AtomicBool::new(false),
            calls: host::Calls::default(),
            update: Default::default(),
            phones,
            servers: Default::default(),
            git_bash: Default::default(),
            snooze: Default::default(),
            wakes: Default::default(),
            questions: Default::default(),
            schedules,
            listing: Mutex::new(()),
            began: Mutex::new(HashMap::new()),
            subchats: Default::default(),
            reviews: Default::default(),
            goal_work: Default::default(),
            addressed: Default::default(),
            worked: Default::default(),
            copies: Default::default(),
            programs: Default::default(),
            scripts: Default::default(),
            project_icons: Default::default(),
            optimized,
            instruction_sizes: optimize::Sizes::default(),
            optimized_since,
            tool_rules,
            rates: context::Rates::default(),
            worklists,
            requests,
        });
        let _ = priced.set(Arc::downgrade(&inner));
        let _ = inner.me.set(Arc::downgrade(&inner));
        // a1pa's own Git Bash settled, then Git Bash looked for once before the connectors are
        // built (one PATH scan shared between settle and look, before any window shows).
        let (users_bash, git_on_path) = own_git::settle_at_start(&inner);
        agents::fetched::tidy(&inner);
        // Git takes long paths in the working copies, deep in the data folder, for a1pa's runs
        // and the programs it starts there (Windows).
        let copies = own_git::place(&inner.paths.data).join("copies");
        // Copied: each crate keeps the folder.
        alpaa_git::add_deep_root(copies.clone());
        alpaa_connectors::add_deep_root(copies);
        // Working copies left behind, made again or removed (off the start's path).
        inner.copies_at_start();
        inner.look_for_bash_with(users_bash, git_on_path);
        inner.share_files();
        inner.rebuild_providers();
        // What the keys' providers last listed, before any turn resumes on one of their models.
        inner.restore_key_models();
        // And what the accounts' CLIs last told: their pickers show it from the first frame.
        inner.restore_account_models();
        // The folders of logins apart no account took (a1pa closed meanwhile), away.
        inner.drop_untaken_logins();
        // The Claude accounts' own sessions into the store they share, before any call keeps one.
        inner.join_claude_sessions();
        search::Search::start(&inner);
        if inner.paths.real_home() {
            discord::Bridge::start(&inner);
        }
        // The sets of skills older than an hour, pruned off the start's path while gating
        // `skills::materialize` until the prune finishes. Cloned: data folder path owned by task.
        skills::prune_in_background(inner.paths.data.clone(), &inner.rt);
        // What went on in another app before a1pa came back is not done again.
        inner.take_back();
        inner.resume_queues();
        // The commands left running go on being followed; what ended meanwhile is said.
        inner.runs_at_start();
        // An import cut short goes on (one engine, so one importer, per data folder).
        import::resume(&inner);
        // What a crash left half written beside the files, away (off the start's path). Copied:
        // the store is a folder's path, which the blocking task owns.
        let files = inner.files.clone();
        inner.rt.spawn_blocking(move || files.sweep());
        // The copies of optimizing works: the old ones away, the others known (off the start's
        // path). Shared with the blocking task.
        let optimizing = Arc::clone(&inner);
        inner.rt.spawn_blocking(move || optimizing.optimized.load());
        // The month's days gone by, for a key's spending this month: read off the start's path,
        // then told. Shared with the blocking task.
        let reader = Arc::clone(&inner);
        inner.rt.spawn_blocking(move || {
            reader.tally.read_month();
            reader.emit_connectors();
        });
        let engine = Engine { inner, _rt: None };
        engine.inner.emit_conversations_full();
        engine.inner.emit_connectors();
        // The tasks told, and the soonest run armed (one missed while a1pa was closed runs now).
        engine.inner.emit_schedules();
        // The work lists told, and those that ran led on.
        engine.inner.emit_worklists();
        worklists::foreman::pump_all(&engine.inner);
        engine.inner.emit_requests();
        engine.inner.start_requests_poller();
        (engine, rx)
    }

    pub fn paths(&self) -> &Paths {
        &self.inner.paths
    }

    pub fn conversations(&self) -> Vec<Meta> {
        self.inner.convs.lock().list()
    }

    /// A new conversation, on the default pick (or the last one used).
    pub fn create(&self) -> Meta {
        self.create_in(Vec::new())
    }

    /// A new conversation tied to folders (those of the conversation the user was in); a folder
    /// within a conversation's working copy is the same place in its repository (`copies`).
    pub fn create_in(&self, folders: Vec<std::path::PathBuf>) -> Meta {
        let folders = self.inner.outside_copies(folders);
        let pick = self.inner.pick_in(&folders);
        let meta = self
            .inner
            .convs
            .lock()
            .create(pick, None, String::new(), folders);
        self.inner.emit_conversations();
        meta
    }

    /// A new conversation under the id a client gave it, as it showed it at once (`Front`),
    /// tied to `folders`; nothing new if it exists already.
    pub(crate) fn create_as(&self, id: String, folders: Vec<std::path::PathBuf>) -> Meta {
        let folders = self.inner.outside_copies(folders);
        let pick = self.inner.pick_in(&folders);
        let meta = self.inner.convs.lock().create_as(id, pick, folders);
        self.inner.emit_conversations();
        meta
    }

    /// The user's message, logged in the order sent, then answered. While a turn runs, it waits
    /// in the queue, shown and editable, and goes when the turn ends; else it goes now, after
    /// what was queued (while the conversation waits to ask again, it goes with what waited, and
    /// is tried once at once, even at a usage limit). The draft it was typed in is empty from
    /// now on (the composer just cleared it), but for what another front end typed (`drafts`).
    pub fn send(&self, id: &str, text: String) {
        self.send_out(id, conversations::Out::text(text));
    }

    /// `send`, with files joined (`files`): they leave the draft's files.
    pub fn send_out(&self, id: &str, out: conversations::Out) {
        self.send_as(LOCAL, id, out, None, Vec::new());
    }

    /// `from`: the client's call that sends it (None: the host's own window). `cards`: the
    /// approvals' cards it answers (`Going::Answer`; empty: none).
    pub(crate) fn send_as(
        &self,
        w: Writer,
        id: &str,
        out: conversations::Out,
        from: Option<(u64, u64)>,
        cards: Vec<String>,
    ) {
        // A line that starts with `!` runs in the conversation's folder (`bang`).
        let Some(out) = self.inner.bang(w, id, out, from) else {
            return;
        };
        self.inner.subchats.unhold(id);
        self.inner.run_taken(id);
        self.inner.sent_draft(w, id);
        // A CLI's question its call waits on takes the message as the user's words (`questions`).
        if self.inner.answer_by_message(id, &out) {
            return;
        }
        self.inner.sent_files(id, &out.files);
        self.inner.send_or_queue(id, out, from, Vec::new(), cards);
    }

    /// `send_as` or `send_now_as`, as `going` says, for a client's call `from`, which may be sent
    /// again: nothing more if its message already reached the conversation (`chat::again`).
    pub(crate) fn send_again_as(
        &self,
        w: Writer,
        id: &str,
        out: conversations::Out,
        from: (u64, u64),
        going: Going,
    ) {
        if self.inner.reached(id, from) {
            tracing::info!("conversation {id}: a message sent again had already reached it");
            self.inner.sent_draft(w, id);
            return;
        }
        match going {
            Going::Now => self.send_now_as(w, id, out, Some(from)),
            Going::Send => self.send_as(w, id, out, Some(from), Vec::new()),
            Going::Answer(cards) => self.send_as(w, id, out, Some(from), cards),
        }
    }

    /// The user's message, now, even while a turn runs: that call takes it between two tool
    /// calls, else the next one does.
    pub fn send_now(&self, id: &str, text: String) {
        self.send_now_out(id, conversations::Out::text(text));
    }

    pub fn send_now_out(&self, id: &str, out: conversations::Out) {
        self.send_now_as(LOCAL, id, out, None);
    }

    pub(crate) fn send_now_as(
        &self,
        w: Writer,
        id: &str,
        out: conversations::Out,
        from: Option<(u64, u64)>,
    ) {
        let Some(out) = self.inner.bang(w, id, out, from) else {
            return;
        };
        self.inner.subchats.unhold(id);
        self.inner.run_taken(id);
        self.inner.sent_draft(w, id);
        self.inner.sent_files(id, &out.files);
        self.inner.send_pending(id, out, from, Vec::new());
    }

    /// The queued message of id `q` (`Queued::id`), sent now (as `send_now`); nothing if it
    /// already left, so a second click sends nothing more.
    pub fn send_queued(&self, id: &str, q: u64) {
        self.inner.send_queued(id, q);
    }

    /// The queued message of id `q`, taken back out of the queue (to edit it); None if it
    /// already left.
    pub fn unqueue(&self, id: &str, q: u64) -> Option<conversations::Out> {
        self.inner.unqueue(id, q)
    }

    /// Stops everything the conversation does, at once: its turn, its wake-up to ask again.
    /// What no model got goes back to its draft.
    pub fn stop(&self, id: &str) {
        self.inner.stop_scoped(id, StopScope::Explicit);
    }

    /// Answers the messages waiting, if any (after a reconnection, a switch, a retry).
    pub fn resume(&self, id: &str) {
        // Shared with the task: the engine outlives this call. Owned: the id, for the task.
        let inner = Arc::clone(&self.inner);
        let id = id.to_string();
        self.inner.rt.spawn(async move {
            if let Some(chat) = inner.chat_urgent(&id).await {
                inner.resume_one(&chat);
            }
        });
    }

    pub fn rename(&self, id: &str, title: String) {
        // A field opened, then left as it was, names nothing.
        let same = |m: &Meta| m.title == title;
        if self.inner.convs.lock().get(id).is_none_or(same) {
            return;
        }
        // Renamed to nothing, it has no title of the user's.
        let by = (!title.trim().is_empty()).then_some(conversations::Titled::User);
        self.inner.retitle(&[id], &title, by);
        self.inner.emit_conversations();
    }

    /// Keeps what the user typed, never lost (AGENTS.md §3), nor what another front end typed
    /// in the same conversation meanwhile (`drafts`).
    pub fn set_draft(&self, id: &str, draft: String) {
        self.inner.save_draft(LOCAL, id, draft);
    }

    /// Keeps the message being edited in the window, as typed so far (its first id, words and
    /// files), so a crash or a quit never loses it; None: no edit any more (sent as a branch, or
    /// left). Only the meta changes: no front end shows another's edit, so nothing is told.
    pub fn set_edit(&self, id: &str, edit: Option<conversations::Edit>) {
        let mut convs = self.inner.convs.lock();
        if convs.get(id).is_some_and(|m| m.edit != edit) {
            convs.update(id, |m| m.edit = edit);
        }
    }

    /// What the conversation runs on; new conversations take it too. A message a model refused
    /// is asked again on it, and what waited on the old one goes.
    pub fn set_pick(&self, id: &str, pick: Pick) {
        self.pick_marked(id, &pick);
        // Written before the list is told: the host's front ends take the settings with it
        // (`set_config_quiet`). Cloned: the settings keep one, the conversation the other.
        self.inner
            .set_config_quiet(|c| c.default_pick = Some(pick.clone()));
        self.pick_kept(id, pick);
    }

    /// What the conversation runs on, as `set_pick` sets it, the model of new conversations left
    /// as it is: a run of the command line chooses for the conversation it makes (`cli_pick`).
    pub(crate) fn pick_alone(&self, id: &str, pick: Pick) {
        self.pick_marked(id, &pick);
        self.pick_kept(id, pick);
    }

    /// Where conversation `id`'s pick came from, marked before anything changes (`pick_alone`).
    fn pick_marked(&self, id: &str, pick: &Pick) {
        // One of a key's models chosen: a key refused its list is read again (`models_touched`).
        self.inner.key_touched(&pick.connector);
        // Read before the conversation's changes: where it came from (the default for one that
        // had none of its own).
        if let Some(from) = self.inner.pick_of(id) {
            self.inner
                .mark_pick(id, &from, pick, self.inner.user_pick_why(id));
        }
    }

    /// `pick` kept by conversation `id`, the list told, and the conversation following it.
    fn pick_kept(&self, id: &str, pick: Pick) {
        // Chosen by hand: it wins over a project tied before it (`to_project`).
        self.inner.convs.lock().update(id, |m| {
            m.pick = Some(pick);
            m.to_project = false;
            m.by_hand = true;
        });
        self.inner.emit_conversations();
        // Shared with the task: the engine outlives this call. Owned: the id, for the task.
        let (inner, id) = (Arc::clone(&self.inner), id.to_string());
        self.inner.rt.spawn(async move { inner.picked(&id) });
    }

    /// To the trash (restorable: AGENTS.md §3, nothing is irreversible). Everything it was doing
    /// stops, its wake-ups too.
    /// The children it started go with it, at the same instant (`subchats`), but those shown in
    /// a pane, which stay. True if the conversation moved.
    pub fn trash(&self, id: &str) -> bool {
        self.inner.trash_set(id, None)
    }

    /// Redo of `trash`: `id` and exactly the children that went with it then (`trashed_with`),
    /// those still out of the trash; a child started since, or kept then by a pane closed since,
    /// stays. True if the conversation moved.
    pub fn trash_again(&self, id: &str, with: &[String]) -> bool {
        self.inner.trash_set(id, Some(with))
    }

    /// The children that went to the trash with it come back with it (Undo gives back all).
    pub fn restore(&self, id: &str) {
        let with = self.trashed_with(id);
        // Borrowed: the ids restored, for the mail they kept in the trash.
        let mut back = vec![id];
        {
            let mut convs = self.inner.convs.lock();
            convs.update(id, |m| m.trashed = None);
            for c in &with {
                convs.update(c, |m| m.trashed = None);
                back.push(c.as_str());
            }
        }
        self.inner.emit_conversations();
        // Stopped by the trash, not by the user: their mail starts turns again.
        for c in &back {
            self.inner.subchats.unhold(c);
        }
        self.inner.restored(&back);
        // Their copies, made again where they went (`copies`).
        self.inner.copies_restored(&back);
        // A work list it coordinates goes on.
        worklists::foreman::pump_coordinated(&self.inner, id);
    }

    /// The children of `id`, in the trash, that went there with it (at the same instant): what
    /// `restore` brings back with it, and what `trash_again` takes again. Empty out of the trash.
    pub fn trashed_with(&self, id: &str) -> Vec<String> {
        let Some(at) = self.inner.convs.lock().get(id).and_then(|m| m.trashed) else {
            return Vec::new();
        };
        let mut with = self.inner.descendants(id);
        let convs = self.inner.convs.lock();
        with.retain(|c| convs.get(c).is_some_and(|m| m.trashed == Some(at)));
        with
    }

    /// A branch of `id` cut before message `at`; with `text`, the user's edited message goes on
    /// it, else the last user message before `at` is answered anew (regenerate). The branch is
    /// known before this returns: whoever opens it first (the app showing it, the edited message)
    /// forks it from its parent, the others wait for that.
    pub fn branch(&self, id: &str, at: u64, text: Option<String>) -> Option<Meta> {
        self.branch_as(LOCAL, id, at, text.map(Edited::Words))
    }

    /// A branch of `id` cut before message `at`, with the user's edited message on it: its words
    /// and its files as the edit held them (a file taken out of the edit is not on the branch).
    pub fn branch_edit(&self, id: &str, at: u64, out: conversations::Out) -> Option<Meta> {
        self.branch_as(LOCAL, id, at, Some(Edited::Out(out)))
    }

    /// `branch`, for front end `w`: the branch's opening is told to it alone.
    pub(crate) fn branch_as(
        &self,
        w: Writer,
        id: &str,
        at: u64,
        edit: Option<Edited>,
    ) -> Option<Meta> {
        self.inner.branch_on(Some(w), id, at, edit, None)
    }
}

/// What an edit puts on a branch.
pub(crate) enum Edited {
    /// Its words: the message's images stay with it (a front end that edits the words alone).
    Words(String),
    /// Its words and its files, as the window's edit held them.
    Out(conversations::Out),
}

/// What a new conversation runs on, with settings `c`: the last pick, else the first connector
/// on its default model (a client shows a new conversation with it at once, `host::Front`).
pub(crate) fn new_pick(c: &Config) -> Option<Pick> {
    c.default_pick.clone().or_else(|| {
        c.connectors.first().map(|k| Pick {
            connector: k.id.clone(),
            model: connect::default_model(k),
            effort: None,
            speed: None,
        })
    })
}

impl Inner {
    /// Stops everything conversation `id` does (`Engine::stop`, the trash).
    pub(crate) fn stop_scoped(self: &Arc<Self>, id: &str, scope: StopScope) {
        self.python.stop(id, &self.rt);
        // Reports reaching it from now on wait for the user's next message (`subchats`).
        self.subchats.hold(id);
        // The commands the user runs in it (`bang`).
        self.stop_commands(id);
        // Shared: stopping takes the chat's locks after releasing the registry lock.
        let chat = self.chats.lock().get(id).map(Arc::clone);
        if let Some(chat) = chat {
            chat::stop(self, &chat);
        }
        // One explicit Stop stops what it sent (`fan`). Trash lets live branches finish.
        if let StopScope::Explicit = scope {
            for branch in self.take_fanned(id) {
                // Shared: stopping takes the chat's locks after releasing the registry lock.
                let chat = self.chats.lock().get(&branch).map(Arc::clone);
                if let Some(chat) = chat {
                    chat::stop(self, &chat);
                }
            }
        }
        // a1pa's reviewers of its turns (`review`): the review stops with it.
        for reviewer in self.reviewers_of(id) {
            self.stop_scoped(&reviewer, scope);
        }
        // A reviewer of a work list's item stopped, even before its turn began (its task given
        // back, no turn to end): the item stays done, unreviewed, never left under review.
        if self.is_reviewer(id) {
            worklists::foreman::review_stopped(self, id);
        }
    }

    /// `id` and its children to the trash at the same instant. Redo supplies the previous set.
    pub(crate) fn trash_set(self: &Arc<Self>, id: &str, previous: Option<&[String]>) -> bool {
        let children;
        let gone = {
            // No child can launch during the move. Kick sees the trash mark or publishes
            // the token that this stop will cancel.
            let _launch = self.subchats.launching.lock();
            let with = if let Some(previous) = previous {
                previous
            } else {
                children = self.trash_with(id);
                &children
            };
            let mut convs = self.convs.lock();
            if convs.get(id).is_none_or(|m| m.trashed.is_some()) {
                return false;
            }
            let at = conversations::now_ms();
            // Borrow the affected ids for stopping and cleanup after releasing both locks.
            let mut gone = Vec::with_capacity(1 + with.len());
            convs.update(id, |m| m.trashed = Some(at));
            gone.push(id);
            for c in with {
                if convs.get(c).is_some_and(|m| m.trashed.is_none()) {
                    convs.update(c, |m| m.trashed = Some(at));
                    gone.push(c.as_str());
                }
            }
            gone
        };
        for c in &gone {
            self.stop_scoped(c, StopScope::Trash);
        }
        self.emit_conversations();
        // The items they held go back to the work lists: another chat takes them on.
        worklists::foreman::trashed(self, gone.iter().copied());
        // What they left running stops a while later (`longrun`).
        self.runs_trashed(&gone);
        // The copies no conversation alive works in any more go (`copies`).
        self.copies_trashed(&gone);
        true
    }
}

impl Inner {
    /// Whether conversation `id` began with the tools of wake-ups and scheduled tasks
    /// (`Meta::prompt`): one that began before keeps its tools.
    pub(crate) fn timed_tools(&self, id: &str) -> bool {
        self.convs
            .lock()
            .get(id)
            .is_some_and(|m| m.prompt >= conversations::TIMED_TOOLS)
    }

    /// Whether conversation `id`'s turns in a1pa's own loop (an API's) take the `ask` tool: one
    /// that began with it (`Meta::prompt`); one that began before keeps its tools. A CLI gets it
    /// from the local MCP server in every conversation.
    pub(crate) fn ask_tool_offered(&self, id: &str) -> bool {
        self.convs
            .lock()
            .get(id)
            .is_some_and(|m| m.prompt >= conversations::ASK_TOOL)
    }

    /// Whether conversation `id`'s turns in a1pa's own loop (an API's) take the room's tools: one
    /// that began with them (`Meta::prompt`); one that began before keeps its tools. A CLI gets
    /// them from the local MCP server in every conversation.
    pub(crate) fn room_tools_offered(&self, id: &str) -> bool {
        self.convs
            .lock()
            .get(id)
            .is_some_and(|m| m.prompt >= conversations::ROOM_TOOLS)
    }

    /// Whether conversation `id`'s turns in a1pa's own loop (an API's) take the work lists'
    /// tools: one that began with them (`Meta::prompt`); one that began before keeps its tools.
    /// A CLI gets them from the local MCP server in every conversation.
    pub(crate) fn worklist_tools_offered(&self, id: &str) -> bool {
        self.convs
            .lock()
            .get(id)
            .is_some_and(|m| m.prompt >= conversations::WORKLIST_TOOLS)
    }

    /// The `Meta::prompt` conversation `id` began with (0 for one not listed): which words its
    /// tools keep.
    pub(crate) fn began(&self, id: &str) -> u8 {
        self.convs.lock().get(id).map_or(0, |m| m.prompt)
    }

    /// Whether conversation `id` takes the tools made at `Meta::prompt` `since`, that chats begun
    /// before need too: one that began with them, or took them since (`offer_late`).
    pub(crate) fn late_offered(&self, id: &str, since: u8) -> bool {
        self.convs
            .lock()
            .get(id)
            .is_some_and(|m| m.prompt.max(m.late_tools) >= since)
    }

    /// Conversation `id`'s next call finds no cache to read (`cold`): it takes from now on the
    /// tools made since it began that chats in progress need too. Offered to a warm one, they
    /// would have it all read again.
    pub(crate) fn offer_late(&self, id: &str, cold: bool) {
        if cold && !self.late_offered(id, conversations::PROMPT) && !self.python_only(id) {
            let update = |m: &mut Meta| m.late_tools = conversations::PROMPT;
            self.convs.lock().update(id, update);
        }
    }

    /// Whether conversation `id`'s turns take the browser's tools (`browser::tools`), in a1pa's
    /// own loop and from the local MCP server alike: one that began with them
    /// (`conversations::BROWSER_TOOLS`); one that began before keeps the tools it began with.
    pub(crate) fn browser_tools_offered(&self, id: &str) -> bool {
        self.began(id) >= conversations::BROWSER_TOOLS
    }

    /// Whether conversation `id`'s `start_chat` takes `agent` (`conversations::AGENT_PARAM`), in
    /// a1pa's own loop and from the local MCP server alike: one that began with it; one that began
    /// before keeps the schema it began with.
    pub(crate) fn agent_param(&self, id: &str) -> bool {
        self.began(id) >= conversations::AGENT_PARAM
    }

    /// Whether conversation `id`'s tools say what they are not for (`conversations::SCOPED_TOOLS`),
    /// in a1pa's own loop and from the local MCP server alike: one that began with those words;
    /// one that began before keeps its own.
    pub(crate) fn scoped_tools(&self, id: &str) -> bool {
        self.convs
            .lock()
            .get(id)
            .is_some_and(|m| m.prompt >= conversations::SCOPED_TOOLS)
    }

    /// Whether conversation `id`'s turns in a1pa's own loop (an API's) take the project's
    /// scripts' tools: one that began with them (`Meta::prompt`); one that began before keeps its
    /// tools. A CLI gets them from the local MCP server in every conversation.
    pub(crate) fn script_tools_offered(&self, id: &str) -> bool {
        self.convs
            .lock()
            .get(id)
            .is_some_and(|m| m.prompt >= conversations::SCRIPT_TOOLS)
    }

    /// Whether conversation `id`'s turns in a1pa's own loop (an API's) offer the provider's own
    /// web search, where its model declares it: as the user set it for the conversation, else on
    /// for one that began with it (`Meta::prompt`), off for one that began before (it keeps its
    /// tools). A CLI keeps its own.
    pub(crate) fn web_search_offered(&self, id: &str) -> bool {
        self.convs.lock().get(id).is_some_and(web_search::on)
    }

    /// Whether conversation `id`'s turns in a1pa's own loop (an API's) take the tools of the
    /// user's MCP servers: one that began with them (`Meta::prompt`); one that began before keeps
    /// its tools. A CLI keeps its own servers.
    pub(crate) fn user_mcp_offered(&self, id: &str) -> bool {
        self.convs
            .lock()
            .get(id)
            .is_some_and(|m| m.prompt >= conversations::MCP_TOOLS)
    }

    /// What a new conversation runs on: the last pick, else the first connector on its default
    /// model; a last pick whose model its connector no longer offers (a key whose provider
    /// stopped listing it) moves to the model that stands for it there, else to its default.
    pub(crate) fn default_pick(&self) -> Option<Pick> {
        let cfg = self.config.read();
        let pick = new_pick(&cfg)?;
        Some(self.offered_pick(&cfg, pick))
    }

    /// `pick` as its connector offers it now: itself, or, on a model it no longer offers (a key
    /// whose provider stopped listing it), the one that stands for it there, else its default
    /// (`Offering::default_model`).
    pub(crate) fn offered_pick(&self, cfg: &Config, pick: Pick) -> Pick {
        let Some(c) = cfg.connector(&pick.connector) else {
            return pick;
        };
        // Shared out of the usage book: what the connector was told it offers.
        let offer = self.usage.lock().offered(&pick.connector);
        let o = connect::Offering::with_offer(c, offer.as_deref());
        if o.offers(&pick.model) {
            return pick;
        }
        // Owned: the pick names its model (one short id).
        let Some(model) = connect::equivalent(o, &pick.model, o)
            .or_else(|| o.default_model())
            .map(str::to_string)
        else {
            return pick;
        };
        o.taken(Pick { model, ..pick })
    }

    /// `pick` with only the effort and the speed its model takes (`Offering::taken`).
    pub(crate) fn taken_by_model(&self, cfg: &Config, pick: Pick) -> Pick {
        let Some(c) = cfg.connector(&pick.connector) else {
            return pick;
        };
        // Shared out of the usage book: what the connector was told it offers.
        let offer = self.usage.lock().offered(&pick.connector);
        connect::Offering::with_offer(c, offer.as_deref()).taken(pick)
    }

    /// What a new conversation in `folders` runs on: the last pick, moved to the account tied
    /// to their project when one is (`projects`), on the model that stands for it there.
    pub(crate) fn pick_in(&self, folders: &[std::path::PathBuf]) -> Option<Pick> {
        let base = self.default_pick();
        let cfg = self.config.read();
        let Some(account) = folders
            .first()
            .and_then(|f| self.projects.account_of(f))
            .filter(|a| cfg.connector(a).is_some())
        else {
            return base;
        };
        match base {
            Some(p) => chat::switch::moved(self, &cfg, &p, &account).or(Some(p)),
            None => {
                let c = cfg.connector(&account)?;
                // Shared out of the usage book: what the account was told it offers.
                let offer = self.usage.lock().offered(&account);
                let model = connect::Offering::with_offer(c, offer.as_deref())
                    .default_model()
                    .map(str::to_string)?;
                Some(Pick {
                    connector: account,
                    model,
                    effort: None,
                    speed: None,
                })
            }
        }
    }

    pub(crate) fn provider(&self, connector: &str) -> Option<Arc<dyn Provider>> {
        self.providers.read().get(connector).cloned()
    }

    pub(crate) fn rebuild_providers(&self) {
        let cfg = self.config.read().clone();
        // The accounts' coding agents take the shell the settings say (`shell`).
        shell::set_choice(cfg.agent_shell);
        // The API keys keep their cache as long as the settings say (`Config::long_cache`).
        let build = Build {
            paths: &self.paths,
            long_cache: cfg.long_cache(),
        };
        let mut map = HashMap::new();
        // Built while the login shell's environment is read: their calls wait for it.
        let gated = login_env::pending();
        for c in &cfg.connectors {
            if let Some(p) = (self.factory)(c, &build) {
                let p: Arc<dyn Provider> = match gated {
                    true => Arc::new(login_env::Gated(p)),
                    false => p,
                };
                map.insert(c.id.clone(), p);
            }
        }
        *self.providers.write() = map;
    }

    /// Startup broadcast: emits the full conversation list once, discovers missing project roots,
    /// and arms snooze, wake, and schedule alarms.
    pub(crate) fn emit_conversations_full(&self) {
        let told = self.listing.lock();
        let (list, soonest, wakes, tasks) = {
            let mut convs = self.convs.lock();
            convs.clear_dirty();
            self.config_dirty
                .store(false, std::sync::atomic::Ordering::Release);
            let list = convs.list();
            let soonest = snooze::soonest_iter(convs.iter());
            let wakes = wake::soonest_iter(convs.iter(), |id| !self.shared.is_elsewhere(id));
            let tasks = self.schedules.soonest_in_convs(&convs);
            (list, soonest, wakes, tasks)
        };
        // A folder linked for the first time: its project is found, then told.
        self.find_projects(&list);
        self.emit(EngineEvent::Conversations(list));
        drop(told);
        // A snooze set, woken or gone: the wake-up follows the soonest, armed once this list is
        // told: one due at once tells its own list after this one. The same for wake-ups.
        self.arm_soonest(soonest);
        self.arm_wakes(wakes);
        self.arm_schedules(tasks);
    }

    /// Incremental broadcast: drains only the conversations created or modified since the last
    /// emit (`EngineEvent::Metas`), avoiding cloning thousands of unchanged `Meta` records.
    pub(crate) fn emit_conversations(&self) {
        let told = self.listing.lock();
        let (set, gone, soonest, wakes, tasks) = {
            let mut convs = self.convs.lock();
            let (set, gone) = convs.take_delta();
            let config_changed = self
                .config_dirty
                .swap(false, std::sync::atomic::Ordering::AcqRel);
            if set.is_empty() && gone.is_empty() {
                drop(convs);
                if config_changed {
                    // `host::hub` flushes `Out::Config` on `Metas`; local UIs refresh config-only
                    // views without rebuilding the list.
                    self.emit(EngineEvent::Metas { set, gone });
                }
                return;
            }
            let soonest = snooze::soonest_iter(convs.iter());
            let wakes = wake::soonest_iter(convs.iter(), |id| !self.shared.is_elsewhere(id));
            let tasks = self.schedules.soonest_in_convs(&convs);
            (set, gone, soonest, wakes, tasks)
        };
        // A folder linked for the first time in any changed conversation: its project is found.
        self.find_projects(&set);
        self.emit(EngineEvent::Metas { set, gone });
        drop(told);
        // A snooze set, woken or gone: the wake-up follows the soonest, armed once this delta is
        // told: one due at once tells its own delta after this one. The same for wake-ups.
        self.arm_soonest(soonest);
        self.arm_wakes(wakes);
        self.arm_schedules(tasks);
    }
}

/// How the user's message goes (`Engine::send_to_models`, the host's `send`, `send_answer` and
/// `send_now`). Cloned with the call that carries it (a few card ids at most).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Going {
    /// After the turn at work, in its queue; it answers no card that waits.
    Send,
    /// As the answer of the approvals' cards named (docs/CONNECTORS.md §6.3): those the front end
    /// saw take a message (shown 1.5 s and 1.5 s without a keystroke there: AGENTS.md §3,
    /// "Focus"), which the engine declines for it once shown 1.5 s here too; it goes to the
    /// running call now. None still waiting: as `Send`.
    Answer(Vec<String>),
    /// Now, to the running call between two tool calls; it answers no card that waits.
    Now,
}
