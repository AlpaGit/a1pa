//! A conversation's turns (docs/MEMORY.md §7).
//!
//! One turn at a time. A message is logged as it arrives, in the order the user sent it; the
//! running call takes it between tool calls if it goes whole beside its view, else the next call
//! does. Each call is fresh: the view is the only continuity. Nothing blocks the user: failures
//! put the messages back in the queue and repair themselves (docs/CONNECTORS.md §4 and §5), and a
//! stop gives back to the draft what no model got.
//!
//! - `open`: the conversation's memory, opened once (a branch is forked from its parent).
//! - `send`: the user's messages, logged in order, then queued.
//! - `turns`: the queue's turns, stops, wake-ups, the log of replies.
//! - `call`: one call to a model and what its end means; `ask`, its input with Smart-Compact on,
//!   `native`, with it off (docs/MEMORY.md §9 bis).
//! - `switch`: the automatic switch between connectors.

pub(crate) mod again;
pub(crate) mod ask;
mod call;
pub(crate) mod fit;
pub(crate) mod native;
mod open;
mod queue;
mod send;
mod settle;
pub(crate) mod switch;
mod turns;

use std::sync::Arc;

use alpaa_core::{Pick, Say};
use alpaa_memory::{Memory, NewMsg};
use parking_lot::Mutex;
use tokio::sync::mpsc::UnboundedSender;
use tokio_util::sync::CancellationToken;

pub(crate) use open::regenerate;
pub(crate) use switch::line as switch_line;
pub use switch::{LINE, Strategy, list as switch_list};
pub(crate) use turns::{kick, stop};

use crate::{EngineEvent, Inner};

/// The head of a turn's last block.
pub const HEAD: &str = "Turn: the user's new message:\n\n";

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum TurnState {
    Idle,
    /// Waiting for the summaries its view needs (seconds at most).
    Settling,
    Running,
    /// Waiting to ask again, on its own: the provider is down or busy, or (`limit`) the
    /// connector reached its usage limit. `until`: when it asks again (ms since the epoch), if
    /// known. `why`: the provider's words, for the log. `in_call`: the call itself waits (its
    /// provider's own retries), and a message sent meanwhile waits in the queue as during any
    /// call; else the turn waits between calls, and a message sent then goes at once.
    Waiting {
        why: String,
        until: Option<i64>,
        limit: bool,
        #[serde(default)]
        in_call: bool,
    },
}

/// When a turn began, on the wall clock (ms since the epoch), and the message it opened with (its
/// first page): the waiting line counts from there and draws its verb by it, the same in every
/// interface whenever it joined (`EngineEvent::Turn`). A turn begins each time the engine starts
/// asking: a message sent, the queue, a message asked again after a usage limit, a refusal or a
/// restart. A message sent into it ("Send now") and a retry after an outage leave it as it was.
/// `opener`: None for a turn that came back without asking (a cut turn's approvals asked again
/// after a restart): the journal says it then.
// Copy: two numbers, told with each state of the turn.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Began {
    pub at: i64,
    pub opener: Option<u64>,
}

/// Pages `[id, end)` logged as one message.
pub(crate) type Range = (u64, u64);

pub(crate) struct ChatState {
    pub busy: bool,
    /// Messages for the next call; `sent`: those the running call has.
    pub wait: Vec<Range>,
    pub sent: Vec<Range>,
    /// The messages of `wait` as the user sent them, by their first page, until a model gets
    /// them: a stop gives them back so, their files as files (the journal holds a text file's
    /// words inside the message). Empty for those a restart found waiting: the journal then.
    pub outs: Vec<(u64, crate::conversations::Out)>,
    pub inbox: Option<UnboundedSender<Say>>,
    /// What the running call's model reads of files, once the call's own messages took their
    /// PDFs: a message it gets between tool calls is made for that model (`send::take`).
    pub reader: crate::attach::Reader,
    /// The model refused a request with these messages' PDFs (too long for it, too many pages, a
    /// PDF it could not read): the next ones go without them, named only, until a call answers
    /// (`call`): never a loop of the same refusal.
    pub no_pdfs: bool,
    /// Counts the calls started: a message made for the running call's model goes to that call
    /// only (`send::take`).
    pub calls: u64,
    /// Stops the running call.
    pub halt: Option<CancellationToken>,
    /// A wake-up armed to ask again on its own (an outage, a limit until it resets).
    pub wake: Option<CancellationToken>,
    /// Messages a model refused or a provider rejected: asked again only if the user picks
    /// another model, never in a loop.
    pub refused: Vec<Range>,
    /// Outages in a row: the wait before asking again grows with them.
    pub downs: u32,
    /// A call's entries a disk error kept from the log: logged, in order, with the next ones.
    pub unlogged: Vec<NewMsg>,
    /// A try to log `unlogged` again is armed.
    pub relog: bool,
    /// Counts the times the conversation went idle: a maintenance at rest runs only if no turn
    /// came since it was planned.
    pub rests: u64,
    /// The user just wrote, or picked a model: the next call asks even a model at its usage
    /// limit, once (a refused request costs nothing; AGENTS.md §3, principle zero).
    pub anyway: bool,
    /// While that call waits on a summary: one compaction may ask the conversation's own model
    /// at its limit (`compactor_picks`).
    pub compact_once: bool,
    /// The wake-up armed waits for a usage limit's end.
    pub limit_wait: bool,
    /// Something the turn waits on changed while it was ending (a limit lifted, a connector
    /// back): it looks again before it waits.
    pub recheck: bool,
    /// Smart-Compact off, on an API: the summary the chat goes on from, once read or made
    /// (`native::api`); its file may still be being written.
    pub summary: Option<native::api::Summary>,
    /// The model found the last request too long: the next one goes on a summary made at once
    /// (`shrink`); `shrunk`: the call under way does, so a second refusal ends as any refusal.
    pub shrink: bool,
    pub shrunk: bool,
    /// The approvals a turn cut by a restart waited on, asked again: the user's answers decide
    /// whether it goes on (`resume::ask_again`).
    pub asking: Option<tokio::task::AbortHandle>,
    /// The goal's reviewer at work (its number and what stops it), and how many were started:
    /// one whose place was taken (a turn, a stop, a new goal) changes nothing (`goal`).
    pub judge: Option<(u64, CancellationToken)>,
    pub judges: u64,
    /// What the agent said of goal `.0` through its tool in this turn: the reviewer's fallback.
    pub declared: Option<(i64, crate::goal::Said)>,
    /// The automatic switch's last move of the conversation: the next one waits
    /// `policy::DELAY_MS` unless its connector can't answer, and does not undo it unless the
    /// connector left recovered (`policy::Bar`). In memory: after a restart, nothing holds.
    pub moved: Option<switch::Moved>,
    /// Where the last turn's messages began: the reviewer reads from there.
    pub turn_from: Option<u64>,
    /// The goal's rounds in a row without a tool call (a fact for the reviewer alone).
    pub idle: u32,
    /// The turns' parts this run, for their average (`context`).
    pub sums: crate::context::Sums,
}

impl ChatState {
    fn new() -> ChatState {
        ChatState {
            busy: false,
            wait: Vec::new(),
            sent: Vec::new(),
            outs: Vec::new(),
            inbox: None,
            reader: crate::attach::Reader::default(),
            no_pdfs: false,
            calls: 0,
            halt: None,
            wake: None,
            refused: Vec::new(),
            downs: 0,
            unlogged: Vec::new(),
            relog: false,
            rests: 0,
            anyway: false,
            compact_once: false,
            limit_wait: false,
            recheck: false,
            summary: None,
            shrink: false,
            shrunk: false,
            asking: None,
            judge: None,
            judges: 0,
            declared: None,
            moved: None,
            turn_from: None,
            idle: 0,
            sums: crate::context::Sums::default(),
        }
    }
}

pub(crate) struct Chat {
    pub id: String,
    pub mem: Memory,
    pub st: Mutex<ChatState>,
    /// Held while entries are logged: what a call logs keeps its order with what a disk error
    /// kept back, and with what is logged outside a call (`logged`).
    log: Mutex<()>,
}

impl Chat {
    /// Logs outside a call (a goal's report, the user's `/goal clear`), in order with what a
    /// call logs.
    pub(crate) fn logged<T>(&self, push: impl FnOnce(&Memory) -> T) -> T {
        let _order = self.log.lock();
        push(&self.mem)
    }

    pub fn new(id: &str, mem: Memory) -> Arc<Chat> {
        Arc::new(Chat {
            id: id.to_string(),
            mem,
            st: Mutex::new(ChatState::new()),
            log: Mutex::new(()),
        })
    }
}

impl Inner {
    /// What this conversation runs on now.
    pub(crate) fn pick_of(&self, id: &str) -> Option<Pick> {
        self.convs
            .lock()
            .get(id)
            .and_then(|m| m.pick.clone())
            .or_else(|| self.default_pick())
    }

    pub(crate) fn emit(&self, ev: EngineEvent) {
        // Every message logged passes here: the search index follows.
        if let EngineEvent::Logged { id, roots } = &ev {
            self.search.logged(id, roots.iter().map(|r| r.kind));
        }
        // And every turn's state and approval: the clock of the turn at work follows (`timing`).
        self.time_event(&ev);
        // A conversation that waits for the user is back from its snooze for good (`snooze`).
        if let EngineEvent::Approval { id, .. } | EngineEvent::Failure { id, .. } = &ev {
            self.wake_early(id);
        }
        // What a turn failed with goes in its report; an approval asked is told to the
        // conversation that started this one (`subchats`), off this call: it writes metas.
        if let EngineEvent::Failure { id, failure } = &ev {
            self.subchats.note_failure(id, failure.kind, &failure.text);
        }
        if let EngineEvent::Approval { id, approval } = &ev
            && let Some(me) = self.me.get().and_then(std::sync::Weak::upgrade)
        {
            // Copied: the task owns what it reports.
            let (id, approval) = (id.clone(), approval.clone());
            self.rt
                .spawn(async move { me.approval_asked(&id, &approval) });
        }
        let _ = self.events.send(ev);
    }

    /// Tells a turn's state, with when the turn began (`Began`); once it is over, the turn that
    /// ended, and it is forgotten. A state with no turn begun (a cut turn's approvals asked again)
    /// begins one now.
    pub(crate) fn turn_state(&self, id: &str, state: TurnState) {
        let began = {
            let mut began = self.began.lock();
            if state == TurnState::Idle {
                began.remove(id)
            } else if let Some(b) = began.get(id) {
                Some(*b)
            } else {
                let b = Began {
                    at: crate::conversations::now_ms(),
                    opener: None,
                };
                // Its key owned by the map, once per turn.
                began.insert(id.to_string(), b);
                Some(b)
            }
        };
        self.emit(EngineEvent::Turn {
            id: id.to_string(),
            state,
            began,
        });
    }

    /// A turn begins, opened by message `opener`. After an outage (`after_outage`), the turn
    /// that waited goes on: it keeps when it began and its message.
    pub(crate) fn begin_turn(&self, id: &str, opener: Option<u64>, after_outage: bool) {
        let mut began = self.began.lock();
        let b = Began {
            at: crate::conversations::now_ms(),
            opener,
        };
        match began.get_mut(id) {
            Some(_) if after_outage => {}
            Some(old) => *old = b,
            // Its key owned by the map, once per turn.
            None => {
                began.insert(id.to_string(), b);
            }
        }
    }

    /// Answers what waits in every open conversation (a connector reconnected or added). A
    /// turn ending meanwhile looks again before it waits.
    pub(crate) fn resume_all(self: &Arc<Self>) {
        self.resume_where(true);
    }

    /// A usage limit lifted or moved: each conversation waiting on one looks again (it goes, or
    /// waits until the new time). One waiting on an outage keeps its own pace.
    pub(crate) fn resume_limited(self: &Arc<Self>) {
        self.resume_where(false);
    }

    fn resume_where(self: &Arc<Self>, all: bool) {
        let chats: Vec<Arc<Chat>> = self.chats.lock().values().cloned().collect();
        for chat in chats {
            let go = {
                let mut st = chat.st.lock();
                if st.busy {
                    st.recheck = true;
                    false
                } else {
                    all || st.limit_wait
                }
            };
            if go {
                kick(self, &chat);
            }
        }
    }

    /// A pick changed: what a model refused is asked again on the new one, what waited goes,
    /// tried once even if that model is at its usage limit.
    pub(crate) fn picked(self: &Arc<Self>, id: &str) {
        let Some(chat) = self.chats.lock().get(id).cloned() else {
            return;
        };
        {
            let mut st = chat.st.lock();
            if !st.refused.is_empty() {
                let refused = std::mem::take(&mut st.refused);
                let rest = std::mem::take(&mut st.wait);
                st.wait = refused.into_iter().chain(rest).collect();
            }
            st.anyway = !st.wait.is_empty();
        }
        kick(self, &chat);
    }
}
