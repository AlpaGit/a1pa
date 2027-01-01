//! What the engine tells the app (AGENTS.md §6: the UI only talks to the engine through
//! commands and events). Every event but `Git` is serializable: it travels as it is to the front
//! ends a host serves (`host`).

use std::collections::BTreeMap;

use alpaa_memory::Root;
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use tokio::sync::mpsc::UnboundedSender;

use crate::TurnState;
use crate::config::ConnectorConfig;
use crate::conversations::Meta;
use crate::drafts::{LOCAL, Writer};
use crate::git;
use crate::usage::ConnectorUsage;

/// Why a turn could not go on, as the conversation shows it (AGENTS.md §3: a sentence, in place,
/// with an action).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum FailureKind {
    /// The connector is signed out, or its key is invalid: reconnect, or use another account.
    Auth,
    /// The account reached a usage limit: the queue goes on its own once it resets.
    Limit,
    /// The API key has no credit left: its owner adds some, or another model answers.
    Credit,
    /// The provider is unavailable: retried on its own.
    Down,
    /// The model refused, or the provider rejects the request as it is: another model may
    /// answer it (picking one asks it again).
    Refused,
    /// No connector can run this conversation.
    NoConnector,
    /// The disk refused a write: what could not be written is kept (a message the user sent
    /// back in the draft, the rest in memory and written again on its own).
    Disk,
    /// The conversation's files could not be read to open it (not held by another a1pa, which
    /// is `Disk` with the store's "locked" words): nothing is touched, and it is opened again
    /// when it is shown again.
    Unreadable,
    /// The connector's program is not on this machine (not installed, or its command leads
    /// nowhere): install it, or change its command. The text names the program.
    Missing,
    /// The reply reached the output limit time and again: all it wrote stands, and "continue"
    /// from the user takes it further. Not a refusal: nothing is asked again of another model.
    Cut,
    /// It failed in a way nothing tells apart (AGENTS.md §6): retried on its own, as an outage,
    /// with the provider's or the program's words.
    Unknown,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Failure {
    pub kind: FailureKind,
    /// The provider's or the system's own words (the app shows them as they are), or empty:
    /// the kind says the rest.
    pub text: String,
    pub connector: Option<String>,
}

/// Whether a connector works, as far as we know.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Link {
    /// Not checked yet (an account: its check is on its way).
    #[default]
    Unknown,
    Connected,
    Disconnected,
    /// Its program is not on this machine (an account's CLI not installed, or not where its
    /// settings say): only the user can act, by installing it or changing its command.
    Missing,
    /// Checked, and its state could not be read (its CLI's status said nothing a1pa knows):
    /// calls tell.
    Unread,
}

impl Link {
    /// Whether a call can be asked of it at all, as far as we know.
    pub fn reachable(self) -> bool {
        !matches!(self, Link::Disconnected | Link::Missing)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ConnectorView {
    pub config: ConnectorConfig,
    pub link: Link,
    /// As of today: an earlier day's spending is not today's.
    pub usage: ConnectorUsage,
    /// Every model of it at its usage limit until then (ms since the epoch).
    pub limited: Option<i64>,
    /// Models (or families of models: `opus`) at their own usage limit, until when: the
    /// account's other models still answer.
    pub limited_models: BTreeMap<String, i64>,
    /// The modes its coding agent works in, in a conversation linked to folders, from the most
    /// supervised (`Provider::modes`, for any model it lists); none: it only chats there.
    #[serde(default)]
    pub modes: Vec<alpaa_core::Mode>,
    /// A server's model list being read, or why it could not be (`servers`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub listing: Option<crate::servers::Listing>,
    /// Its CLI at a version a1pa cannot work with, or being updated (`clis`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cli: Option<crate::clis::CliView>,
    /// Every model its account told it can use, with their efforts and speeds (none told, or
    /// not an account: its catalog's). Read through `connect::Offering`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub offered: Vec<alpaa_connectors::OfferedModel>,
    /// The commands its CLI told it knows (built in, the user's skills and plugins), offered at
    /// `/` in its conversations (`slash`); none told, or no CLI: empty.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub commands: Vec<alpaa_connectors::OfferedCommand>,
    /// The commands its CLI announces in conversations' folders, with the user's settings and
    /// the folders' own (`slash::folders`), offered there in place of `commands`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub in_folders: Vec<crate::slash::FolderCommands>,
    /// It makes the images an agent asks for (`image_gen::maker_of`, read on the host: a client
    /// is sent no key).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub images: bool,
    /// Its login apart runs (`Engine::sign_in_apart`): its button says so, takes no click.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub apart: bool,
    /// Its folder is its CLI's own: it follows the CLI's sign-in on this computer
    /// (`connect::follows_cli`, worked out by the engine, which knows the home folder).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub follows_cli: bool,
    /// Its place on the Usage page, from 0 (`usage::order`): worked out by the engine with each
    /// list it sends, so every interface lists the accounts in one order, which moves only when
    /// a new list comes.
    #[serde(default)]
    pub usage_place: usize,
}

impl ConnectorView {
    /// Until when `model` can't be asked on this connector (its account's limit, or its own),
    /// as of when the view was made; None: it can.
    pub fn limited_for(&self, model: &str) -> Option<i64> {
        self.limited
            .into_iter()
            .chain(
                self.limited_models
                    .iter()
                    .filter(|(key, _)| crate::connect::binds(key, model))
                    .map(|(_, &until)| until),
            )
            .max()
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum EngineEvent {
    /// Full conversation list snapshot (startup, host welcome, or reconnect).
    Conversations(Vec<Meta>),
    /// Incremental conversation list update: conversations created or changed (`set`), and
    /// conversations removed (`gone`). Never serialized inside `Out::Event` (the host translates
    /// it to `Out::Metas` on the wire, and clients translate `Out::Metas` back to this variant).
    #[serde(skip)]
    Metas {
        set: Vec<Meta>,
        gone: Vec<String>,
    },
    /// Another app has a1pa's work: the front end that hosts quits (`moving`).
    #[serde(skip)]
    MovedOut,
    /// The list's projects changed: a folder's was found, the user said something of one.
    Projects(crate::projects::Projects),
    /// A judgment of the rules a project keeps in one tool only ended (`tool_rules::judge`): what
    /// "Optimize the instructions" offers is looked at again.
    RulesJudged,
    /// The folders a CLI last worked in on this machine (`import::worked`), read once by the
    /// engine for every front end: the empty state's suggestions, the recent folders.
    Worked(Vec<std::path::PathBuf>),
    /// The scheduled tasks changed: one set, edited, run, removed (`schedules`).
    Schedules(Vec<crate::schedules::Schedule>),
    /// The work lists changed: an item added, taken, done, verified, a list started (`worklists`).
    Worklists(Vec<crate::worklists::List>),
    /// An item of a work list was verified: every front end says it in one calm line (`text`).
    WorklistDone {
        list: String,
        item: u32,
        text: String,
    },
    Opened {
        id: String,
        count: u64,
    },
    /// The conversation asked for could not be opened, and not because another a1pa holds it
    /// (a `Failure` says why): what waited on its opening (a page, a message to show) is void.
    /// To the front end that asked only, as `Opened`.
    Unopened {
        id: String,
    },
    /// Messages asked for (`Engine::load`).
    Messages {
        id: String,
        from: u64,
        roots: Vec<Root>,
    },
    /// Messages logged now: the user's, replies, tool calls, results.
    Logged {
        id: String,
        roots: Vec<Root>,
    },
    /// A piece of the reply (or thought) being written.
    Delta {
        id: String,
        thought: bool,
        text: String,
    },
    /// What streamed since the last logged message is void: the request is asked again.
    Restream {
        id: String,
    },
    /// A turn's state. `began`: when the turn at work began and the message it opened with; on
    /// `Idle`, the turn that just ended (its duration is kept from there), if one did.
    Turn {
        id: String,
        state: TurnState,
        #[serde(default)]
        began: Option<crate::Began>,
    },
    Failure {
        id: String,
        failure: Failure,
    },
    /// Text back in a conversation's draft, before what it holds: a message that could not be
    /// saved, or that a stop took back before any model got it (AGENTS.md §3).
    Draft {
        id: String,
        text: String,
    },
    /// A conversation's draft as it stands now, after a front end changed it: another front end
    /// showing it takes it in, unless its field holds text it has not saved yet (`drafts`).
    Drafted {
        id: String,
        text: String,
    },
    /// The automatic switch moved the conversation to another connector.
    Switched {
        id: String,
        from: String,
        to: String,
        why: String,
    },
    Connectors(Vec<ConnectorView>),
    /// Where a turn's context goes (`context`): weighed when its call goes, then once more with
    /// what the provider counted.
    Context {
        id: String,
        spread: crate::context::Spread,
    },
    /// The conversation's coding agent asks the user before an action (docs/CONNECTORS.md
    /// §6.3): every front end shows it, the first to answer answers (`Engine::answer`).
    Approval {
        id: String,
        approval: alpaa_core::Approval,
    },
    /// An approval resolved: answered (`decision`), or taken back with no answer (the CLI took
    /// it back, its call ended or was stopped). Its card goes.
    Approved {
        id: String,
        approval: String,
        decision: Option<alpaa_core::Decision>,
    },
    /// What conversation `id`'s coding agent runs in the background now, the whole set (empty:
    /// nothing left): shown near the composer (`jobs`).
    Jobs {
        id: String,
        jobs: Vec<alpaa_core::Job>,
    },
    /// One of conversation `id`'s CLI's own subagents started, went on in the background, ended
    /// or was given more to do (`cli_agents`): its row, put in the place of the one of the same
    /// call.
    CliAgent {
        id: String,
        agent: crate::cli_agents::CliAgent,
    },
    /// A running subagent of conversation `id` wrote entry `n` of its thread (`cli_agents`): a
    /// front end that read the thread already has those before it.
    CliAgentEntry {
        id: String,
        call: String,
        n: usize,
        entry: crate::cli_agents::ThreadEntry,
    },
    /// The agent's own list of what it does in the turn at work of conversation `id`, whole, as
    /// it now stands (`alpaa_core::todos`): a discreet card checked as it goes, gone once the turn
    /// ends.
    Todos {
        id: String,
        todos: Vec<alpaa_core::Todo>,
    },
    /// The coding agent could not work in the conversation's mode (a setting of the user's, or
    /// the system, forbids full access) and works in `mode`: the conversation switched to it,
    /// and says so in one calm line.
    RanIn {
        id: String,
        mode: alpaa_core::Mode,
    },
    /// The speed a call of conversation `id` ran at, as its provider told it, when a speed was
    /// asked or it ran at one: slower than `asked` (None: normal), the interfaces say why in one
    /// line (`speed::ran_slower`); the same, that line goes.
    SpeedRan {
        id: String,
        asked: Option<String>,
        ran: Option<String>,
        why: Option<String>,
    },
    /// A side question asked beside a conversation (`side`): its exchanges as kept, the answer
    /// being written, a failure. Every front end shows the same side chat.
    Side {
        id: String,
        update: crate::side::SideUpdate,
    },
    /// The brief of a fresh start being written for a conversation (`fresh`): as far as it
    /// came, whole, or why there is none. Only the front end that asked shows it.
    Brief {
        id: String,
        update: crate::fresh::BriefUpdate,
    },
    /// A working copy's work that no interface asked for (a copy given back by Undo, made again
    /// at the start, prepared again past a setup a1pa's closing cut short) came to this: each
    /// interface says it under the composer of conversations `ids` (`copies::said::aside_line`).
    CopyAside {
        ids: Vec<String>,
        aside: crate::copies::Aside,
    },
    /// A sync with no gesture of a repository came to this (`sync`): each interface says it
    /// under the composer of conversations `ids`, those that work in it (`sync::said::line`).
    Synced {
        ids: Vec<String>,
        said: crate::git_sync::SyncSaid,
    },
    /// The projects' scripts as they run (`scripts`): every run at work or ended since the app
    /// started, told whole at each change (a start, an end, a service's health).
    Scripts(Vec<crate::scripts::Run>),
    /// A linked folder's TEMP markers, found again and changed (`unfinished`): every front end
    /// keeps each folder's list, the same seen from every conversation of the project.
    Unfinished(crate::unfinished::Marks),
    /// Git Bash as the settings show it under the agents' shell, on Windows: a1pa's own copy
    /// being fetched or unpacked, a failed try, none (`own_git`).
    GitBash(crate::own_git::GitBash),
    /// Where a1pa's own update stands (`update`).
    Update(crate::update::Update),
    /// A conversation folder's repository: a look, or an action's progress. It stays with the
    /// front end that hosts the engine (the window's git panel): its types are not serialized.
    #[serde(skip)]
    Git {
        folder: std::path::PathBuf,
        update: git::GitUpdate,
    },
    /// The phones as the settings and the pairing screen show them (`phone`). It stays with
    /// the front end that hosts the engine, as `Git` does.
    #[serde(skip)]
    Phones(crate::phone::PhonesView),
    /// The pairing, to a front end served by the host that holds it open (`phone::PairingView`):
    /// the terminal's palette shows its code.
    Pairing(crate::phone::PairingView),
    /// One of a ChatGPT account's banked resets was spent, or could not be (`resets`): every
    /// front end says it in one line.
    ResetSpent {
        connector: String,
        said: crate::resets::ResetSaid,
    },
    /// External requests boards of every configured project (`requests`).
    Requests(Vec<crate::requests::ProjectRequests>),
    /// New pending requests arrived on a project (`requests`): the window notifies the user.
    RequestsArrived(crate::requests::NewRequestNotice),
    /// Progress of a technical rephrase side call for a request (`requests::rephrase`).
    RequestRephrase {
        project: std::path::PathBuf,
        seq: u64,
        update: crate::requests::RephraseUpdate,
    },
}

impl EngineEvent {
    /// Whether it travels to the front ends a host serves (`Git` and `Phones` stay with the
    /// front end that hosts).
    pub fn travels(&self) -> bool {
        !matches!(
            self,
            EngineEvent::Git { .. } | EngineEvent::Phones(_) | EngineEvent::MovedOut
        )
    }

    /// Borrowed slice of conversations carried by a full snapshot (`Conversations`) or an
    /// incremental update (`Metas`), or `None` for any other event.
    pub fn metas(&self) -> Option<&[Meta]> {
        match self {
            EngineEvent::Conversations(list) | EngineEvent::Metas { set: list, .. } => Some(list),
            _ => None,
        }
    }
}

/// The front ends a host serves, as the engine sees them: called with every event, in order, and
/// the front end it answers (None: every one); it says false once it is gone (then dropped).
pub(crate) type Tap = Box<dyn FnMut(&EngineEvent, Option<Writer>) -> bool + Send>;

/// Where the engine's events go: the front end in this process, and the taps a host adds for
/// the front ends it serves. One lock for all: every one of them sees the events in the same
/// order.
pub(crate) struct Outlet {
    local: UnboundedSender<EngineEvent>,
    taps: Mutex<Vec<Tap>>,
}

impl Outlet {
    pub(crate) fn new(local: UnboundedSender<EngineEvent>) -> Outlet {
        Outlet {
            local,
            taps: Mutex::new(Vec::new()),
        }
    }

    /// To every tap, then to this process's front end. Err: that front end is gone.
    pub(crate) fn send(&self, ev: EngineEvent) -> Result<(), ()> {
        let mut taps = self.taps.lock();
        taps.retain_mut(|tap| tap(&ev, None));
        self.local.send(ev).map_err(|_| ())
    }

    /// To front end `w` alone: what it asked (a page, an opening) is no other's to hold
    /// (AGENTS.md §8: a front end holds what it reads).
    pub(crate) fn send_to(&self, w: Writer, ev: EngineEvent) {
        if w == LOCAL {
            let _ = self.local.send(ev);
            return;
        }
        let mut taps = self.taps.lock();
        taps.retain_mut(|tap| tap(&ev, Some(w)));
    }

    pub(crate) fn tap(&self, tap: Tap) {
        self.taps.lock().push(tap);
    }
}
