//! One call to a model: what goes in, what comes out (docs/MEMORY.md §6 and §7,
//! docs/CONNECTORS.md).

use std::sync::Arc;

use serde::{Deserialize, Serialize};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender};
use tokio_util::sync::CancellationToken;

use crate::{Answer, Approval, Decision, Kind, Mode, Questions, Work};

pub type BoxFuture<'a, T> = futures::future::BoxFuture<'a, T>;

/// A text block of a call's input; `mark`: a cache entry ends after it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Block {
    pub text: String,
    pub mark: bool,
}

impl Block {
    pub fn new(text: impl Into<String>, mark: bool) -> Block {
        Block {
            text: text.into(),
            mark,
        }
    }
}

/// The media type of a PDF document sent whole beside a message's text (`Img`), to a model that
/// reads PDFs (`Caps::pdf_bytes`).
pub const PDF: &str = "application/pdf";

/// An image, or a PDF document (`PDF`), sent whole beside the text: its media type and bytes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Img {
    pub mime: String,
    pub data: Arc<[u8]>,
}

/// A message for the model: text and its images.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Say {
    pub text: String,
    pub imgs: Vec<Img>,
}

impl Say {
    pub fn text(text: impl Into<String>) -> Say {
        Say {
            text: text.into(),
            imgs: Vec::new(),
        }
    }
}

/// What a call runs on: a connector (a provider reached with one account), a model, its effort
/// and speed as the provider names them.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Pick {
    pub connector: String,
    pub model: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effort: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub speed: Option<String>,
}

/// The speeds a model may run at beyond its normal one (`Pick::speed`; None is normal), as every
/// connector names them: each translates them into its provider's own switch (docs/CONNECTORS.md
/// §7). A model declares those it offers; a provider's own word for another tier passes as is.
pub const FAST: &str = "fast";
pub const ULTRAFAST: &str = "ultrafast";

/// A tool the model may call.
#[derive(Clone, Debug, PartialEq)]
pub struct ToolSpec {
    pub name: String,
    pub description: String,
    pub schema: serde_json::Value,
}

/// Where a call's tools run: in our loop (API connectors) or behind a local MCP server (CLI
/// connectors).
pub trait ToolHost: Send + Sync {
    /// Whether apps started by a coding agent use the user's desktop. A host that implements
    /// a private application bench opts in explicitly; other hosts keep normal process launch.
    fn apps_on_desktop(&self) -> bool {
        true
    }
    /// A Python-only harness: the CLI must not add its native file, shell or MCP tools.
    fn python_only(&self) -> bool {
        false
    }
    /// The call's tools, the same bytes each time it asks (docs/MEMORY.md §6). Shared: a list
    /// made once is handed out as it is (the engine makes each kind of conversation's once).
    fn specs(&self) -> Arc<[ToolSpec]>;
    fn call(&self, name: String, input: serde_json::Value) -> BoxFuture<'static, Say>;
    /// The local MCP server serving these tools, for connectors that run their own loop.
    fn mcp_url(&self) -> Option<String> {
        None
    }

    /// Whether the conversation offers the provider's own web search beside these tools: a
    /// connector whose API runs one adds it where its model declares it (docs/CONNECTORS.md
    /// §6.18). Fixed for the conversation, as the other tools are.
    fn web_search(&self) -> bool {
        false
    }

    /// Where the CLI's own tools (read, edit, shell…) work beside these, and how freely: a
    /// conversation linked to folders. None: no tools of the CLI's own, a pure chat.
    fn work(&self) -> Option<Work> {
        None
    }

    /// Whether the CLI may offer its own subagent tools. User-selected family limits use
    /// the host's conversations so every launch shares one admission check.
    fn native_subagents(&self) -> bool {
        true
    }

    /// Asks the user about an action of the CLI's own tools; resolves with their answer, however
    /// long they take. Dropped before it resolves, the request is withdrawn (the CLI took it
    /// back, the call ended or was stopped): whatever shows it goes away.
    fn approve(&self, approval: Approval) -> BoxFuture<'static, Decision> {
        let _ = approval;
        Box::pin(async { Decision::Deny })
    }

    /// Asks the user the questions of a CLI's own tool (Claude Code's `AskUserQuestion`, Codex's
    /// `request_user_input`): resolves with an answer for each, in their order, however long they
    /// take. None: no one can answer them now (the CLI is told so, and goes on). Dropped before it
    /// resolves, the call no longer waits: the questions stay with the conversation, and their
    /// answers go to it as the user's message.
    fn ask_user(&self, questions: Questions) -> BoxFuture<'static, Option<Vec<Answer>>> {
        let _ = questions;
        Box::pin(async { None })
    }

    /// The CLI could not work in the conversation's mode, and works in `mode` instead (a setting
    /// of the user's, or the system, forbids full access): the conversation switches to it, and
    /// says so in one calm line.
    fn ran_in(&self, mode: Mode) {
        let _ = mode;
    }

    /// A key that stays the same for every call of one conversation and differs from one
    /// conversation to another (its id; a branch may give its parent's, whose view it starts
    /// from). A provider whose prompt cache follows a session (Codex, docs/CONNECTORS.md §6.7)
    /// makes it that session's, so one turn reads what the one before wrote. None: each call is
    /// a session of its own, and reads nothing of the last one's.
    fn conversation(&self) -> Option<String> {
        None
    }

    /// A turn with Smart-Compact on, for a provider that keeps one session per conversation from
    /// turn to turn (a Google account, docs/CONNECTORS.md §1.7). None: not a conversation's turn.
    fn thread(&self) -> Option<Thread> {
        None
    }

    /// Smart-Compact off (docs/MEMORY.md §9 bis): the agent's own session this call goes on, for
    /// a provider that keeps sessions (`Provider::sessions`). None: a fresh call, as every call
    /// is with Smart-Compact on.
    fn native(&self) -> Option<Native> {
        None
    }

    /// The provider tells the session the call runs on (`Some`: a new one, or the one resumed),
    /// or that the session it was to resume is gone (`None`: the call did not run, and the
    /// engine starts a new session with what it should know).
    fn session(&self, id: Option<String>) {
        let _ = id;
    }

    /// Smart-Compact off, for a provider without sessions of its own: the chat so far, as
    /// messages, oldest first, before the call's blocks.
    fn past(&self) -> Vec<Past> {
        Vec::new()
    }

    /// The agent's own profile the conversation chose (an agent's session option of category
    /// `mode`: Kiro's agents, another agent's modes, docs/CONNECTORS.md §1.4), by the id the agent
    /// gave it. None: the agent's own default.
    fn profile(&self) -> Option<String> {
        None
    }

    /// The CLI's work in the background changed (docs/CONNECTORS.md §6.15): `jobs`, the whole
    /// live set of its process `source` (empty: none left there), and what lets the engine stop
    /// one or read its output while that process lives. Told during the call and after it, as
    /// long as the process holds work.
    fn jobs(
        &self,
        _source: u64,
        _jobs: Vec<crate::Job>,
        _control: std::sync::Arc<dyn crate::JobControl>,
    ) {
    }

    /// Work the CLI left running when its turn ended finished by itself: `report`, said to the
    /// agent as a report of the conversation's (docs/MEMORY.md §7.2), which opens a turn.
    fn job_ended(&self, _report: String) {}
    /// A subagent of the CLI's own told something (`Subagent`): during the call and after it, as
    /// long as its process holds work.
    fn subagent(&self, _told: crate::Subagent) {}
}

/// The conversation a turn with Smart-Compact on belongs to (`ToolHost::thread`).
// Clone: the engine keeps it for the call's host, which hands it to the connector.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Thread {
    /// The conversation's own id (a branch's, never its parent's).
    pub id: String,
    /// Its last turn ran on this same pick, with Smart-Compact on, and nothing came between:
    /// a session it left holds everything the view's new lines stand for.
    pub continues: bool,
    /// The view's ceiling, in bytes (docs/MEMORY.md §4): what a kept session may hold beyond
    /// the view it opened with, counted with that view.
    pub room: u64,
}

/// The agent's own session a call goes on while Smart-Compact is off.
// Clone: the engine keeps what it handed the call, to tell what came of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Native {
    /// The session to resume; None: a new one.
    pub resume: Option<String>,
    /// The call's text is a command of the agent's own that the user sent (`/review 12`): it
    /// goes as typed, for the agent to run, never behind the line that makes it words.
    pub command: bool,
}

/// A message of the chat so far, replayed to a provider without sessions of its own.
// Clone: a tool host hands its list to each call that asks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Past {
    /// The user's (else the agent's).
    pub user: bool,
    pub text: String,
    /// A cache entry ends after it (the last one: the next turn reads up to there).
    pub mark: bool,
}

/// A call's input. The system prompt never changes (no date, no state: docs/MEMORY.md §6).
#[derive(Clone)]
pub struct Ask {
    pub pick: Pick,
    pub system: Arc<str>,
    pub blocks: Vec<Block>,
    /// The images of the call's last block (the turn's messages).
    pub imgs: Vec<Img>,
    /// None: no tools at all (a compaction, a side question).
    pub tools: Option<Arc<dyn ToolHost>>,
    /// Someone waits on the answer (a turn, a side question, a commit message): the call takes
    /// the foreground lane, its reply cut by the output limit goes on, and a request the provider
    /// rejects fails it at once. False: a summary (a compaction, a title), which ends at a cut
    /// and waits out a rejection as an outage (docs/MEMORY.md §4.4). It normally leaves room to
    /// the others; `Provider::call_waited` changes admission only when a turn needs that summary.
    pub foreground: bool,
}

impl std::fmt::Debug for Ask {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Ask")
            .field("pick", &self.pick)
            .field("blocks", &self.blocks.len())
            .field("imgs", &self.imgs.len())
            .field("tools", &self.tools.is_some())
            .field("foreground", &self.foreground)
            .finish()
    }
}

/// Tokens a request used, as the provider counts them, and the web searches its API ran for it
/// (`ToolHost::web_search`, billed apart from the tokens).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Usage {
    /// Input not read from the cache nor written to it.
    pub input: u64,
    pub cache_read: u64,
    pub cache_write: u64,
    pub output: u64,
    /// Searches the provider ran and bills (a failed one is not): priced with the request, then
    /// never written (its cost is in the tally's, nothing reads the count apart).
    #[serde(skip)]
    pub web_searches: u64,
    /// The part of `cache_write` written to live long (Anthropic's hour, OpenAI's twelve hours,
    /// the longer cache of docs/CONNECTORS.md §6.20), which costs more to write: priced with the
    /// request, then never written, as the searches.
    #[serde(skip)]
    pub cache_write_long: u64,
}

impl Usage {
    pub fn add(&mut self, other: Usage) {
        self.input += other.input;
        self.cache_read += other.cache_read;
        self.cache_write += other.cache_write;
        self.output += other.output;
        self.web_searches += other.web_searches;
        self.cache_write_long += other.cache_write_long;
    }

    pub fn prefix(&self) -> u64 {
        self.input + self.cache_read + self.cache_write
    }
}

/// What a call streams out.
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    /// A piece of the reply being written.
    Text(String),
    /// A piece of a thought: shown, never logged (docs/MEMORY.md §2.5).
    Thought(String),
    /// A finished message to log: a reply, a tool call (name and JSON input), a tool result.
    Entry { kind: Kind, text: String },
    /// Tokens one request used.
    Usage(Usage),
    /// A plan limit window as the provider reports it: its name, how much is used (0..=1),
    /// and seconds until it resets.
    Window {
        name: String,
        used: f32,
        resets_in: Option<u64>,
    },
    /// A request failed for a passing reason (`why`, for the log) and is asked again after
    /// `wait_ms`: what it streamed since the last `Entry` is dropped (docs/MEMORY.md §7).
    Retry { why: String, wait_ms: u64 },
    /// The speed a request ran at, as the provider tells it (None: normal), told before its
    /// `Usage`, which it prices; `why`: the provider's word on why it ran slower than asked
    /// (Claude Code's `fast_mode_disabled_reason`, `cooldown`).
    Speed {
        ran: Option<String>,
        why: Option<String>,
    },
    /// The agent's own list of what it does, as it stands now, whole (`todos`): shown, never
    /// logged as such (a CLI's tool call that carries it is logged as any other).
    Todos(Vec<crate::Todo>),
}

/// Why a call failed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stop {
    /// The model answered and failed (a refusal, a stop reason): its input's doing; asked again,
    /// it fails alike.
    Fail,
    /// We ended it: a stop.
    Lost,
    /// The provider or the network failed: asking again later may work.
    Down,
    /// The connector is no longer signed in, or its key is revoked or invalid.
    Auth,
    /// The account reached a usage limit.
    Limit,
    /// An API key out of credit or quota: no window resets it, only its owner can act.
    Credit,
    /// The connector's program is not on this machine (not installed, or its command leads
    /// nowhere): only the user can act. The end's text names the program.
    Missing,
    /// A folder of the work cannot be opened (a drive unplugged, a folder renamed or gone):
    /// nothing was started, and the turn goes again on its own once it is back. Never the
    /// provider's doing. The end's text is the folder, as it is shown.
    Folder,
    /// The reply reached the output limit time and again (docs/CONNECTORS.md §1.1): all it wrote
    /// stands, and the user takes it further by asking ("continue"). Never a refusal.
    Cut,
    /// It failed in a way nothing tells apart (words and statuses no rule knows, a broken
    /// stream): asked again later, as an outage, and said as unknown (AGENTS.md §6).
    Unknown,
}

/// A call's end.
#[derive(Clone, Debug, Default)]
pub struct End {
    pub ok: bool,
    /// The last reply (ok), or why it failed.
    pub text: String,
    /// Messages handed to the call that it never took.
    pub left: Vec<Say>,
    pub stop: Option<Stop>,
}

impl End {
    pub fn ok(text: impl Into<String>) -> End {
        End {
            ok: true,
            text: text.into(),
            left: Vec::new(),
            stop: None,
        }
    }

    pub fn failed(stop: Stop, text: impl Into<String>) -> End {
        End {
            ok: false,
            text: text.into(),
            left: Vec::new(),
            stop: Some(stop),
        }
    }
}

/// A provider's prompt cache (docs/MEMORY.md §6.1).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CacheCaps {
    /// Marks end cache entries (Anthropic); else the provider caches prefixes on its own.
    pub explicit: bool,
    /// How many marks a request may carry.
    pub marks: u32,
    /// How many blocks back from a mark the provider looks for an earlier entry.
    pub lookback: u32,
    /// How long an unused entry lives, in ms.
    pub ttl_ms: u64,
}

/// The images a model's API takes: one that goes beyond is made smaller before it is sent,
/// never refused (the log keeps the original).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ImageCaps {
    /// The longest side, in pixels.
    pub side: u32,
    /// The most pixels.
    pub pixels: u64,
    /// The most bytes of one image, as sent (before base64).
    pub bytes: usize,
    /// Past this many images in one request (0: no such rule), every side is held to
    /// `many_side`.
    pub many: usize,
    pub many_side: u32,
}

impl ImageCaps {
    /// Images as large as anyone sends: nothing is made smaller.
    pub const ANY: ImageCaps = ImageCaps {
        side: u32::MAX,
        pixels: u64::MAX,
        bytes: usize::MAX,
        many: 0,
        many_side: u32::MAX,
    };
}

/// What a model can do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Caps {
    pub vision: bool,
    pub tools: bool,
    pub reasoning: bool,
    /// Its context window, in tokens.
    pub context: u64,
    pub cache: CacheCaps,
    /// How many summaries may run at once on it (the user's own calls are never held by it).
    pub concurrency: u32,
    pub images: ImageCaps,
    /// The bytes of PDF documents it reads whole in one request, as its API takes them (0: it
    /// reads none: a PDF is named in the text, where a coding agent opens it itself).
    pub pdf_bytes: u64,
}

/// A connector's way to call a model.
pub trait Provider: Send + Sync {
    fn caps(&self, model: &str) -> Caps;

    /// The modes `model` works in with the CLI's own tools, in a conversation linked to folders
    /// (`ToolHost::work`); none: it only chats.
    fn modes(&self, model: &str) -> &'static [Mode] {
        let _ = model;
        &[]
    }

    /// Whether it keeps sessions of its own, resumed from one call to the next
    /// (`ToolHost::native`): an agent that compacts its own context while Smart-Compact is off
    /// (docs/MEMORY.md §9 bis). Else the engine replays the chat as messages (`ToolHost::past`).
    fn sessions(&self) -> bool {
        false
    }

    /// One try. `inbox` hands the call messages between its tool calls; `stop` ends it at once.
    fn call(
        &self,
        ask: Ask,
        events: UnboundedSender<Event>,
        inbox: UnboundedReceiver<crate::Input>,
        stop: CancellationToken,
    ) -> BoxFuture<'static, End>;

    /// A dependency the user is waiting for, such as an urgent summary. Connectors with a
    /// background admission queue may bypass that queue, while keeping the request, error
    /// classification and output handling unchanged. Connectors without one use the same call.
    fn call_waited(
        &self,
        ask: Ask,
        events: UnboundedSender<Event>,
        inbox: UnboundedReceiver<crate::Input>,
        stop: CancellationToken,
    ) -> BoxFuture<'static, End> {
        self.call(ask, events, inbox, stop)
    }

    /// A summary: a background call that a turn may come to wait on while it is queued. Its
    /// promotion only moves its admission; it never cancels the request or changes its
    /// rejection semantics. A connector with an admission queue marks the call queued while it
    /// waits for room.
    fn call_promotable(
        &self,
        ask: Ask,
        events: UnboundedSender<Event>,
        inbox: UnboundedReceiver<crate::Input>,
        stop: CancellationToken,
        admission: crate::Admission,
    ) -> BoxFuture<'static, End> {
        if admission.promoted() {
            self.call_waited(ask, events, inbox, stop)
        } else {
            self.call(ask, events, inbox, stop)
        }
    }

    /// Whether a summary a turn waits on would start now, without waiting for room in a queue
    /// of ours (an account's summaries all running). A connector without such a queue always
    /// has room.
    fn room(&self) -> bool {
        true
    }
}
