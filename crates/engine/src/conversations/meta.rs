//! What a conversation's `meta.json` holds, as it is read and written: the meta itself, its
//! queue, the message on its way, where an import came from. Kept apart from the list for the
//! files' length.

use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use alpaa_core::Pick;
use serde::{Deserialize, Serialize};

use super::Attachment;

/// A message waiting in a conversation's queue. Its `id` names it while the app runs, so a row
/// the user acts on is never mistaken for its neighbour once the head has left. It is given in
/// RAM, when the message is queued or read back, and never written: on disk the queue is its
/// texts alone, as many bytes as before ids existed, and an empty queue is not written at all.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Queued {
    pub id: u64,
    pub text: String,
    /// The files joined to it (`files`).
    pub files: Vec<Attachment>,
    /// The client's call that sent it (its front end's number and the call's, `host::calls`),
    /// while it waits: a call sent again to the next host finds its message by that, never by
    /// its words (two messages alike are two). None: sent from the host's own window.
    pub from: Option<(u64, u64)>,
    /// The other models it goes to once it leaves, each on a branch (`fan`). In RAM only: a
    /// queue read back from the disk sends to the conversation's model alone.
    pub also: Vec<Pick>,
    /// RAM only: promoted to the current call, or zero until that call has an inbox.
    /// The durable queue remains the source of truth until the connector claims it.
    pub now: Option<u64>,
}

impl Queued {
    pub fn new(out: Out) -> Queued {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        Queued {
            id: NEXT.fetch_add(1, Ordering::Relaxed),
            text: out.text,
            files: out.files,
            from: None,
            also: Vec::new(),
            now: None,
        }
    }

    /// `new`, sent by a client's call `from` (None: by the host's own window).
    pub fn sent_by(out: Out, from: Option<(u64, u64)>) -> Queued {
        Queued {
            from,
            ..Queued::new(out)
        }
    }

    /// A message a client shows queued while it reaches no host: an id no engine gives (theirs
    /// count up from 1), so acting on it never names another message.
    pub fn local(out: Out) -> Queued {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        Queued {
            id: 1 << 63 | NEXT.fetch_add(1, Ordering::Relaxed),
            text: out.text,
            files: out.files,
            from: None,
            also: Vec::new(),
            now: None,
        }
    }

    pub fn out(self) -> Out {
        Out {
            text: self.text,
            files: self.files,
        }
    }
}

/// On disk: its text alone, as before files existed; `[text, files]` with files; `[text, files,
/// [front, call]]` while a client's call that sent it may be asked again.
impl Serialize for Queued {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        match (&self.from, self.files.is_empty()) {
            (Some(from), _) => (&self.text, &self.files, from).serialize(s),
            (None, true) => self.text.serialize(s),
            (None, false) => (&self.text, &self.files).serialize(s),
        }
    }
}

impl<'de> Deserialize<'de> for Queued {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Queued, D::Error> {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Written {
            Text(String),
            WithFiles(String, Vec<Attachment>),
            Sent(String, Vec<Attachment>, (u64, u64)),
        }
        Ok(match Written::deserialize(d)? {
            Written::Text(text) => Queued::new(Out::text(text)),
            Written::WithFiles(text, files) => Queued::new(Out { text, files }),
            Written::Sent(text, files, from) => Queued::sent_by(Out { text, files }, Some(from)),
        })
    }
}

/// A message of the user's: its text and the files joined to it.
// Clone: the meta keeps a copy of a message on its way while its lane holds the other.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Out {
    pub text: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub files: Vec<Attachment>,
}

impl Out {
    pub fn text(text: String) -> Out {
        Out {
            text,
            files: Vec::new(),
        }
    }
}

/// A message being edited, as typed so far: its first id, its words, and its files as chips (a
/// sent message's files come back as chips, never as the fences a model reads). Written as
/// `[first, text, files]`; `[first, text]` is an edit kept by an older build, its files still
/// in its text or with its message (`files` None: read from the message again).
// Clone: the window keeps the edit it hands the engine until the engine has it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Edit {
    pub first: u64,
    pub text: String,
    pub files: Option<Vec<Attachment>>,
}

impl Serialize for Edit {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        match &self.files {
            None => (self.first, &self.text).serialize(s),
            Some(files) => (self.first, &self.text, files).serialize(s),
        }
    }
}

impl<'de> Deserialize<'de> for Edit {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Edit, D::Error> {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Written {
            Text(u64, String),
            WithFiles(u64, String, Vec<Attachment>),
        }
        Ok(match Written::deserialize(d)? {
            Written::Text(first, text) => Edit {
                first,
                text,
                files: None,
            },
            Written::WithFiles(first, text, files) => Edit {
                first,
                text,
                files: Some(files),
            },
        })
    }
}

/// Where a branch comes from: its parent and the message it was cut before.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Parent {
    pub id: String,
    pub at: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Meta {
    pub id: String,
    /// Empty: not named yet (the first message names it).
    #[serde(default)]
    pub title: String,
    pub created: i64,
    pub updated: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pick: Option<Pick>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent: Option<Parent>,
    /// When it went to the trash (None: not in it).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trashed: Option<i64>,
    /// What the user typed and has not sent: never lost (AGENTS.md §3).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub draft: String,
    /// A message being edited in the window, as typed so far (`Edit`; AGENTS.md §3: what was
    /// typed survives a crash; sending it makes a branch). Not written while none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub edit: Option<Edit>,
    /// The files joined to the draft, in their order (`files`): one list for every front end,
    /// shown alike in each. Not written while empty.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub files: Vec<Attachment>,
    /// Messages sent while a turn was at work, not sent yet (AGENTS.md §3, "File").
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub queue: Vec<Queued>,
    /// The folders the conversation works in, in the order they were added: each one's git
    /// repository shows beside it. Metas written with a single `folder` read as a list of one.
    #[serde(
        default,
        alias = "folder",
        deserialize_with = "one_or_many",
        skip_serializing_if = "Vec::is_empty"
    )]
    pub folders: Vec<PathBuf>,
    /// Imported: where from (`import`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub src: Option<Src>,
    /// Where it changed model or account (`marks`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub marks: Vec<crate::marks::Mark>,
    /// Pinned at the top of the list, since then (ms since the epoch); None: not pinned.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pinned: Option<i64>,
    /// Out of the list until then (ms since the epoch), unless it waits for the user first
    /// (`sections`); None: not snoozed. A message of the user clears it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub snoozed: Option<i64>,
    /// Settled by hand: its work is done, it goes with the settled ones. A message of the user
    /// brings it back. Not written while false.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub settled: bool,
    /// Brought back from the settled ones then (ms since the epoch): the list's inactive delay
    /// counts from there (`sections`). Cleared by the next message of the user, settled again.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub back: Option<i64>,
    /// How freely its coding agent acts in its folders (docs/CONNECTORS.md §6.2); None: as the
    /// settings say (`Config::default_mode`). One a newer version wrote reads as none here.
    #[serde(
        default,
        deserialize_with = "lenient_mode",
        skip_serializing_if = "Option::is_none"
    )]
    pub mode: Option<alpaa_core::Mode>,
    /// One Python tool instead of the normal harness. Absent in existing conversations.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub python_only: bool,
    /// Keep the original wire key so existing provider sessions resume after an upgrade.
    #[serde(default, rename = "smart", skip_serializing_if = "Sessions::is_empty")]
    pub sessions: Sessions,
    /// Its turns' review by a1pa's own reviewer (`review`); None: as the settings say
    /// (`Config::review`). Not written while none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub review: Option<bool>,
    /// Whether its turns offer the provider's own web search (`ToolHost::web_search`); None: on
    /// for a conversation that began with it (`Meta::prompt`), off for one that began before (it
    /// keeps its tools). Not written while none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub web: Option<bool>,
    /// Its feature is not yet in production, in a project that is (`cutover`): what it brought
    /// changes by a hard cutover. Not written while false (as its project).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub unreleased: bool,
    /// Its project was tied to an account since its last turn (`projects`): its next turn moves
    /// to that account, unless the user picks by hand meanwhile. Not written while false.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub to_project: bool,
    /// The user picked its account or model by hand since the switch last moved it: the switch
    /// keeps it there until its own line (`chat::switch`). Not written while false.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub by_hand: bool,
    /// Messages of the user on their way to the journal (`chat::send`): each one's place there
    /// is written before it is logged, so a crash between the two never loses it nor logs it
    /// twice (the journal is its receipt). Not written while empty: at rest, zero bytes.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sending: Vec<Sending>,
    /// The agent's own profile it chose (docs/CONNECTORS.md §1.4, `ToolHost::profile`), with the
    /// connector it was chosen on, where alone it holds: `[connector, profile]`. None: the agent's
    /// own default. Not written while none.
    /// One a newer version wrote in another shape reads as none here.
    #[serde(
        default,
        deserialize_with = "lenient_profile",
        skip_serializing_if = "Option::is_none"
    )]
    pub profile: Option<(String, String)>,
    /// Its goal (`goal`): an objective its agent works toward across turns until a reviewer
    /// confirms it is met. Not written while none. One a newer version wrote in another shape
    /// reads as none here.
    #[serde(
        default,
        deserialize_with = "lenient_goal",
        skip_serializing_if = "Option::is_none"
    )]
    pub goal: Option<crate::goal::Goal>,
    /// The conversation that started it (`subchats`): its reports go there, and it lives in that
    /// one's track rather than in the list. None: the user's own, or detached. Not written while
    /// none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub launched_by: Option<String>,
    /// a1pa's own reviewer of a turn of the conversation that started it (`review`): its first
    /// turn's report says it reviewed, with its model and its findings counted, and a Stop of that
    /// conversation stops it. Not written while false.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub reviewer: bool,
    /// The git working copy it works in, its first folder (`copies`): the repository it came
    /// from, its branch, its base. Not written while none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub copy: Option<crate::copies::WorkCopy>,
    /// Conversations that wrote to it and get the report of its turn, besides the one that started
    /// it (`subchats`): the turn their message opened, or the one they asked the end of. Not written while empty.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub answer_to: Vec<String>,
    /// Reports and messages of other conversations on their way to its journal, kept until they
    /// are logged (`subchats::mail`): a crash never loses one nor logs it twice. Not written while
    /// empty: at rest, zero bytes.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub mail: Vec<Mail>,
    /// The clients' calls whose commands run in it (`bang`), until each one's end is in its mail:
    /// a call sent again to the next host (this one crashed) runs no command twice. Not written
    /// while empty: at rest, and for the host's own window, zero bytes.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ran: Vec<(u64, u64)>,
    /// Its wake-ups (`wake`): an instruction that comes back at its cadence. Not written while
    /// none; one a newer version wrote in another shape is left out.
    #[serde(
        default,
        skip_serializing_if = "Vec::is_empty",
        deserialize_with = "crate::wake::lenient"
    )]
    pub wakes: Vec<crate::wake::Wake>,
    /// The system prompt and the tools it began with (docs/MEMORY.md §10 and §7.1: once a
    /// conversation began, they never change): 0, the prompt before the sub-agents paragraph; 1,
    /// with it; 2, the same prompt, and its tools take the wake-ups' and the scheduled tasks' (an
    /// API's turns too); 3, and `ask` too; 4, and the room's (`rooms`); 5, and the work lists'
    /// (`worklists`); up to `PROMPT`, the versions it names. A branch keeps its parent's. Not
    /// written while 0: the conversations that began before.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub prompt: u8,
    /// The run of a scheduled task it is (`schedules`): its task, the moment it was due, and
    /// whether it goes with the settled ones once its first turn ended well. Not written while
    /// none; one of another shape reads as none.
    #[serde(
        default,
        deserialize_with = "crate::schedules::lenient_run",
        skip_serializing_if = "Option::is_none"
    )]
    pub run: Option<crate::schedules::Run>,
    /// The questions its agent asked the user, waiting for their answers or shown as answered
    /// until the user writes (`questions`). Not written while none; a set of another shape is
    /// left out.
    #[serde(
        default,
        skip_serializing_if = "Vec::is_empty",
        deserialize_with = "crate::questions::lenient"
    )]
    pub questions: Vec<crate::questions::Set>,
    /// Its agent's questions take their recommended choice on their own (`questions`, the Auto
    /// mode); None: as the settings say (`Config::auto_answers`). Not written while none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auto_answers: Option<bool>,
    /// This family's own subagent settings; none follows the nearest parent, then settings.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subagents: Option<crate::subchats::limits::Limits>,
    /// Ended by its parent: automatic work remains stopped across a restart. A user's new
    /// message clears it; the conversation and its journal stay readable.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub ended: bool,
    /// A room (`rooms`): its projects, the conversations put in it or taken out, those
    /// disconnected, where each read. Not written for a conversation that is no room.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub room: Option<crate::rooms::Room>,
    /// The conversation it carries on from, started fresh with its key points (`fresh`): the
    /// old one's id, its link; the old one names it back from the list (`fresh::next_of`). Not
    /// written while none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub carries_on: Option<String>,
    /// The conversation it was forked from and where (`fork`): a conversation of its own, in the
    /// list or in its launcher's track, whose journal reads its past in that one's, as a
    /// branch's does (`chat::past`). Not written while none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub forked: Option<Parent>,
    /// Plan mode as the user turned it on (`plus::plan`): the mode it goes back to, and the plan
    /// a turn answered, ready to run. Not written outside Plan; one a newer version wrote in
    /// another shape reads as none here.
    #[serde(
        default,
        deserialize_with = "lenient_plan",
        skip_serializing_if = "Option::is_none"
    )]
    pub plan: Option<crate::plus::plan::PlanWait>,
    /// The last time another app gave this conversation back (`moving`): what it told is done
    /// once, in the same write as this.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub came_back: Option<crate::moving::CameBack>,
    /// The commands its agent left running, and the last ones that ended (`longrun`). Not written
    /// while none; one a newer version wrote in another shape is left out.
    #[serde(
        default,
        skip_serializing_if = "Vec::is_empty",
        deserialize_with = "crate::longrun::lenient"
    )]
    pub background: Vec<crate::longrun::Run>,
    /// It takes the tools of those commands, though it began before them (as an earlier version
    /// wrote it; `late_tools` since). Not written while false.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub background_tools: bool,
    /// The last `Meta::prompt` when a call of its found no cache to read (`Inner::offer_late`): of
    /// the tools made since it began, it takes those in-progress chats need too
    /// (`BACKGROUND_TOOLS`, `RENAME_CHAT`), up to that one. Not written while 0.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub late_tools: u8,
    /// Who gave its title, when it is not a1pa (its first line, a quick model, the one it started
    /// with). None in a conversation of before it was kept: not known (`subchats::rename`).
    #[serde(
        default,
        deserialize_with = "lenient_titled",
        skip_serializing_if = "Option::is_none"
    )]
    pub titled: Option<Titled>,
    /// The short names it had in its room under its former titles, the last few: a post that
    /// still says one reaches it (`rooms`). Not written while none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub known_as: Vec<String>,
}

/// Who gave a conversation its title. Copied: a tag.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Titled {
    /// The user, by hand or by asking an agent for it: no one else changes it.
    User,
    /// An agent (`rename_chat`).
    Agent,
}

/// Who gave a title, or none for one this version does not know.
fn lenient_titled<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<Titled>, D::Error> {
    let v = serde_json::Value::deserialize(d)?;
    Ok(serde_json::from_value(v).ok())
}

impl Meta {
    /// Conversation `id` waits for the report of this one's turn.
    pub(crate) fn awaited_by(&mut self, id: &str) {
        if !self.answer_to.iter().any(|w| w == id) {
            // Owned: the meta keeps who waits for its report.
            self.answer_to.push(id.to_string());
        }
    }
}

/// The system prompt and the tools a new conversation begins with: 7, the sub-agents paragraph
/// (docs/MEMORY.md §10), the tools of wake-ups and scheduled tasks, `ask` (decisions of
/// 2026-11-11), the room's (`rooms`), the work lists' (`worklists`), those of the user's MCP
/// servers (`user_mcp`), the project's scripts' (`scripts`), 8, the provider's own web search
/// (`ToolHost::web_search`), 9, `generate_image` where a connector makes images (`image_gen`),
/// 10, the scoped words of the work lists' tools and of `generate_image` (`SCOPED_TOOLS`), and
/// 11, `generate_image` from an image (`IMAGE_FROM`), 12, `start_chat`'s `agent`
/// (`AGENT_PARAM`), 13, the browser's three tools (`BROWSER_TOOLS`), 14, an explicit
/// durable end of a child (`END_CHILD`), 16, the bench's (`BENCH_TOOLS`), 17, `show_image`
/// (`SHOW_IMAGE`), 18, `discord` (`DISCORD_TOOL`), 19, `fork_chat` (`FORK_TOOL`), 20, the
/// background commands' two (`BACKGROUND_TOOLS`) and `message_chat`'s `when_done` (`WHEN_DONE`),
/// and 21, `rename_chat` (`RENAME_CHAT`).
pub const PROMPT: u8 = 21;
/// The first `Meta::prompt` whose tools take `rename_chat` (`subchats::rename`), wherever they are
/// served. One that began before takes it as the background commands' (`Meta::late_tools`). Since
/// then too, `Meta::titled` says each title the user gave.
pub const RENAME_CHAT: u8 = 21;
/// The first `Meta::prompt` whose tools take the background commands' (`longrun`), wherever they
/// are served. One that began before takes them once a call of its finds no cache to read
/// (`Meta::late_tools`): chats go on for weeks, and need them as much.
pub const BACKGROUND_TOOLS: u8 = 20;
/// The first `Meta::prompt` whose `message_chat` takes `when_done` and says what comes back of a
/// message (`subchats`), wherever it is served: one that began before keeps its words, and reads
/// the same in the tool's answer.
pub const WHEN_DONE: u8 = 20;
/// The first `Meta::prompt` whose tools take `fork_chat` (`subchats::fork`: its agent forks its
/// own conversation), wherever they are served (a1pa's own loop and the local MCP server): one
/// that began before keeps the tools it began with, its cache whole.
pub const FORK_TOOL: u8 = 19;
/// First fixed local MCP kit offering the private application desktop's tools.
pub const BENCH_TOOLS: u8 = 16;
/// The first `Meta::prompt` whose tools take `show_image` (`show_image`: images shown to the user
/// in the chat), wherever they are served (a1pa's own loop and the local MCP server): one that
/// began before keeps the tools it began with, its cache whole.
pub const SHOW_IMAGE: u8 = 17;
/// The first `Meta::prompt` whose tools take `discord` (read-only access to the user's Discord
/// through the local bridge), wherever they are served (a1pa's own loop and the local MCP
/// server): one that began before keeps the tools it began with, its cache whole.
pub const DISCORD_TOOL: u8 = 18;
/// The Python-only surface, selected by a separate flag rather than a permission mode.
pub const PYTHON: u8 = 15;

/// The first tools whose `stop_chat` accepts an explicit durable end of a descendant.
pub const END_CHILD: u8 = 14;

/// The first `Meta::prompt` whose tools take the wake-ups' and the scheduled tasks'.
pub const TIMED_TOOLS: u8 = 2;

/// The first `Meta::prompt` whose tools take `ask` in a1pa's own loop (an API's turns): a CLI's
/// gets it from the local MCP server in every conversation.
pub const ASK_TOOL: u8 = 3;

/// The first `Meta::prompt` whose tools take the room's in a1pa's own loop (an API's turns): a
/// CLI's gets them from the local MCP server in every conversation.
pub const ROOM_TOOLS: u8 = 4;

/// The first `Meta::prompt` whose tools take the work lists' in a1pa's own loop (an API's
/// turns): a CLI's gets them from the local MCP server in every conversation.
pub const WORKLIST_TOOLS: u8 = 5;

/// The first `Meta::prompt` whose tools take those of the user's MCP servers in a1pa's own loop
/// (an API's turns): a CLI keeps its own servers.
pub const MCP_TOOLS: u8 = 6;

/// The first `Meta::prompt` whose tools take the project's scripts' in a1pa's own loop (an API's
/// turns): a CLI gets them from the local MCP server in every conversation.
pub const SCRIPT_TOOLS: u8 = 7;

/// The first `Meta::prompt` whose turns offer the provider's own web search by default (an API's
/// turns, where its model declares it): a CLI keeps its own.
pub const WEB_TOOLS: u8 = 8;

/// The first `Meta::prompt` whose tools take `generate_image` in a1pa's own loop (an API's turns),
/// where a connector of the user's makes images: a CLI gets it from the local MCP server in every
/// conversation.
pub const IMAGE_TOOLS: u8 = 9;

/// The first `Meta::prompt` whose tools say what they are not for, wherever they are served
/// (a1pa's own loop and the local MCP server): the work lists' serve only a list the user
/// launched (a model took `add_item` for its own task list), and `generate_image` leaves logos
/// and icons to an SVG. One that began before keeps the words it began with.
pub const SCOPED_TOOLS: u8 = 10;

/// The first `Meta::prompt` whose `generate_image` takes images to start from (`images`, 1 to
/// 16), wherever it is served, and whose user messages' images go to a model with where they are
/// kept (`attach::Reader::paths`): one that began before keeps the schema and words it began with.
pub const IMAGE_FROM: u8 = 11;

/// The first `Meta::prompt` whose `start_chat` takes `agent`, a ready-made agent's name or a
/// preset's (`ready`), wherever it is served: one that began before keeps the schema and words it
/// began with (the tools stay fixed, its cache whole).
pub const AGENT_PARAM: u8 = 12;

/// The first `Meta::prompt` whose tools take the browser's (`browser::tools`: open a page, read
/// it, act on it), wherever they are served (a1pa's own loop and the local MCP server): one that
/// began before keeps the tools it began with, its cache whole (docs/MEMORY.md §7.1, the
/// user's decision of 2026-11-13 on its measure).
pub const BROWSER_TOOLS: u8 = 13;

fn is_zero(v: &u8) -> bool {
    *v == 0
}

/// A report or a message of another conversation on its way to this one's journal: its text, and
/// where it goes there once that is known (the journal's length just before it is logged).
/// Written as `[at, text]`, or `[at, text, call]` for the end of a command a client sent.
// Clone: the meta keeps it while its delivery reads its text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mail {
    pub at: Option<u64>,
    pub text: String,
    /// The client's call that ran the command this reports the end of (`bang`), until it is
    /// logged: a call sent again to the next host finds it by that, and never runs it twice.
    pub from: Option<(u64, u64)>,
}

impl Mail {
    /// Mail of nobody's call (a report, another conversation's message).
    pub fn new(text: String) -> Mail {
        Mail {
            at: None,
            text,
            from: None,
        }
    }
}

impl Serialize for Mail {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        match &self.from {
            Some(from) => (self.at, &self.text, from).serialize(s),
            None => (self.at, &self.text).serialize(s),
        }
    }
}

impl<'de> Deserialize<'de> for Mail {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Mail, D::Error> {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Written {
            Text(Option<u64>, String),
            Called(Option<u64>, String, (u64, u64)),
        }
        Ok(match Written::deserialize(d)? {
            Written::Text(at, text) => Mail {
                at,
                text,
                from: None,
            },
            Written::Called(at, text, from) => Mail {
                at,
                text,
                from: Some(from),
            },
        })
    }
}

/// A message on its way to the journal: its text and files, and where it goes there once that
/// is known (the journal's length just before it is logged). Written as `[at, text]`, or
/// `[at, text, files]` with files.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sending {
    pub at: Option<u64>,
    pub out: Out,
    /// The client's call that sent it (its front end's number and the call's, `host::calls`),
    /// while it waits: a call sent again to the next host finds its message by that, never by
    /// its words (two messages alike are two). None: sent from the host's own window.
    pub from: Option<(u64, u64)>,
    /// A durable end already returned this receipt's words to the draft. Kept until its lane
    /// settles it, so neither a later user send nor a restart can submit it again.
    pub returned: bool,
    /// The lane handed it to the chat state. RAM only: the journal settles it after a crash.
    pub(crate) taken: bool,
}

impl Serialize for Sending {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        if self.returned {
            return (self.at, &self.out.text, &self.out.files, self.from, true).serialize(s);
        }
        match (&self.from, self.out.files.is_empty()) {
            (Some(from), _) => (self.at, &self.out.text, &self.out.files, from).serialize(s),
            (None, true) => (self.at, &self.out.text).serialize(s),
            (None, false) => (self.at, &self.out.text, &self.out.files).serialize(s),
        }
    }
}

impl<'de> Deserialize<'de> for Sending {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Sending, D::Error> {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Written {
            Text(Option<u64>, String),
            WithFiles(Option<u64>, String, Vec<Attachment>),
            Sent(Option<u64>, String, Vec<Attachment>, (u64, u64)),
            Returned(
                Option<u64>,
                String,
                Vec<Attachment>,
                Option<(u64, u64)>,
                bool,
            ),
        }
        Ok(match Written::deserialize(d)? {
            Written::Text(at, text) => Sending {
                at,
                out: Out::text(text),
                from: None,
                returned: false,
                taken: false,
            },
            Written::WithFiles(at, text, files) => Sending {
                at,
                out: Out { text, files },
                from: None,
                returned: false,
                taken: false,
            },
            Written::Sent(at, text, files, from) => Sending {
                at,
                out: Out { text, files },
                from: Some(from),
                returned: false,
                taken: false,
            },
            Written::Returned(at, text, files, from, returned) => Sending {
                at,
                out: Out { text, files },
                from,
                returned,
                taken: false,
            },
        })
    }
}

/// Where an imported conversation comes from: its source's key (`cc:<session>`,
/// `chatgpt:<chat>`…), how far the source was read (bytes of a log, messages of a chat, records
/// of a JSONL memory), and the records its journal held then. Written as `[key, at, end]`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "(String, u64, u64)", into = "(String, u64, u64)")]
pub struct Src {
    pub key: String,
    pub at: u64,
    pub end: u64,
}

impl From<(String, u64, u64)> for Src {
    fn from((key, at, end): (String, u64, u64)) -> Src {
        Src { key, at, end }
    }
}

impl From<Src> for (String, u64, u64) {
    fn from(s: Src) -> (String, u64, u64) {
        (s.key, s.at, s.end)
    }
}

/// A mode, or none for one this version does not know (a newer version's): the meta still reads.
pub(crate) fn lenient_mode<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> Result<Option<alpaa_core::Mode>, D::Error> {
    let v = serde_json::Value::deserialize(d)?;
    Ok(serde_json::from_value(v).ok())
}

/// A profile as this version writes it; another shape (a newer version's) reads as none.
fn lenient_profile<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> Result<Option<(String, String)>, D::Error> {
    let v = serde_json::Value::deserialize(d)?;
    Ok(serde_json::from_value(v).ok())
}

/// Plan mode's record as this version writes it; another shape reads as none.
fn lenient_plan<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> Result<Option<crate::plus::plan::PlanWait>, D::Error> {
    let v = serde_json::Value::deserialize(d)?;
    Ok(serde_json::from_value(v).ok())
}

/// A goal as this version writes it; another shape (a newer version's) reads as none.
fn lenient_goal<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> Result<Option<crate::goal::Goal>, D::Error> {
    let v = serde_json::Value::deserialize(d)?;
    Ok(serde_json::from_value(v).ok())
}

/// A list of folders, or the single folder older metas hold.
fn one_or_many<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Vec<PathBuf>, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Folders {
        One(PathBuf),
        Many(Vec<PathBuf>),
    }
    Ok(match Option::<Folders>::deserialize(d)? {
        None => Vec::new(),
        Some(Folders::One(f)) => vec![f],
        Some(Folders::Many(v)) => v,
    })
}

/// The native session is stored alongside the conversation. Older metadata may also
/// contain obsolete preferences, which serde ignores.
// Clone: part of Meta, shared with every interface.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Sessions {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session: Option<Session>,
    /// `session` is the one of the conversation it was forked from, gone on as a copy at its
    /// next call where the provider copies sessions (`Native::fork`), its own after. Not
    /// written while false.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub fork: bool,
}

impl Sessions {
    fn is_empty(&self) -> bool {
        self.session.is_none() && !self.fork
    }
}

/// Provider, session id, journal position and working folder.
// Clone: a part of `Meta`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    from = "(String, String, u64, String)",
    into = "(String, String, u64, String)"
)]
pub struct Session {
    pub connector: String,
    pub id: String,
    pub upto: u64,
    pub folder: String,
}

impl From<(String, String, u64, String)> for Session {
    fn from((connector, id, upto, folder): (String, String, u64, String)) -> Session {
        Session {
            connector,
            id,
            upto,
            folder,
        }
    }
}

impl From<Session> for (String, String, u64, String) {
    fn from(s: Session) -> (String, String, u64, String) {
        (s.connector, s.id, s.upto, s.folder)
    }
}
