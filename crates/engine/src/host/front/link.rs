//! The link to the engine behind a `Front`: the engine run here, or a socket to the host
//! (`client`), what waits meanwhile, and how it changes.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::net::{Shutdown, TcpStream};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::SyncSender;
use std::sync::{Arc, Weak};
use std::time::{Duration, Instant};

use parking_lot::Mutex;
use serde_json::Value;

use super::{Answered, FrontEvent, GRACE, LinkState, Sink, spawn};
use crate::config::Config;
use crate::conversations::{Meta, Out, Queued};
use crate::drafts::{LOCAL, Writer, put_before};
use crate::host::commands::{At, Command};
use crate::host::outbox::{Entry, Outbox};
use crate::host::seat::{Seat, Who};
use crate::host::server::{Knocked, Serving};
use crate::host::wire::{self, Call};
use crate::{ConnectorView, Engine, EngineEvent, Options};

/// How often a host of another build is tried again (shorter under test).
pub(super) const OTHER_AGAIN: Duration = if cfg!(test) {
    Duration::from_millis(100)
} else {
    Duration::from_secs(2)
};

pub(super) struct Link {
    pub data: PathBuf,
    /// This process's number for its drafts and its calls, as a client (`drafts`, `Calls`).
    pub me: Writer,
    /// How it starts the engine when none runs; none: a client-only front end, which never
    /// does.
    pub options: Option<Box<dyn Fn() -> Options + Send + Sync>>,
    pub sink: Sink,
    pub st: Mutex<State>,
    /// The current link's number: what an older one still says is dropped.
    pub epoch: AtomicU64,
    /// Held while a link changes and while an event goes out: an event of an older link never
    /// follows the newer link's state.
    pub emit: Mutex<()>,
    pub outbox: Outbox,
}

pub(super) struct State {
    pub role: Role,
    pub next: u64,
    /// Commands sent and not answered, in order.
    pub waiting: BTreeMap<u64, Pending>,
    pub config: Config,
    /// Until then, the folder is left for a window that takes over.
    pub grace: Option<Instant>,
    /// The host said the user quit it on purpose (`Out::QuitByUser`).
    pub quit_by_user: bool,
    /// A thread is looking for a host.
    pub linking: bool,
    pub quit: bool,
    pub told_other: Option<String>,
    /// The list as this front end was last told it (a client applies `Out::Metas` to it).
    pub list: Vec<Meta>,
    /// The connectors as this front end was last told them.
    pub connectors: Vec<ConnectorView>,
    /// The draft each conversation's field has, as the engine records it for this front end.
    pub bases: HashMap<String, Base>,
    /// The outbox file holds something.
    pub outboxed: bool,
    /// The run of the host this front end was last a client of (`Answer::Welcome`): linked
    /// again to the same one, what waited goes again as it was, never as sent again.
    pub engine: Option<u64>,
    /// The host linked last is the run linked before it: its catch-up says which turn ended
    /// meanwhile (another run cut them, it says nothing of them).
    pub same_run: bool,
}

pub(super) enum Role {
    Host {
        engine: Arc<Engine>,
        serving: Option<Serving>,
    },
    Client {
        lines: SyncSender<Arc<[u8]>>,
        stream: TcpStream,
    },
    Off,
}

pub(super) struct Pending {
    pub command: Command,
    pub answered: Option<Answered>,
    /// When it first went to a host (ms since the epoch); None while it never did. Sent again,
    /// it says so (`wire::Call::again`).
    pub sent: Option<i64>,
    /// The host run it first went to (`Answer::Welcome::engine`): asked again of that same run,
    /// it goes as it was; of another, as sent again.
    pub to: Option<u64>,
    /// For a command that sets a draft: the draft this front end had before it, if known.
    pub before: Option<String>,
}

/// A draft as the engine records it for this front end, and the call that set it.
pub(super) struct Base {
    text: String,
    at: u64,
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Reach {
    Linked,
    OtherBuild,
    NoHost,
}

impl Link {
    /// No host to send to, and the one holding the folder is another build.
    pub fn unreachable(&self) -> bool {
        let st = self.st.lock();
        matches!(st.role, Role::Off) && st.told_other.is_some()
    }

    /// A call's number.
    pub fn number(&self) -> u64 {
        let mut st = self.st.lock();
        let n = st.next;
        st.next += 1;
        n
    }

    pub fn go(&self, command: Command, answered: Option<Answered>) -> u64 {
        let n = self.number();
        self.go_as(n, command, answered);
        n
    }

    /// Runs call `n` here (hosting), sends it (a client), or keeps it for the next host.
    pub fn go_as(&self, n: u64, command: Command, answered: Option<Answered>) {
        let before = {
            let mut st = self.st.lock();
            command.draft_after().and_then(|(id, after)| {
                let base = Base {
                    text: after.to_string(),
                    at: n,
                };
                st.bases.insert(id.to_string(), base).map(|b| b.text)
            })
        };
        self.dispatch(n, command, answered, before);
    }

    /// Call `n` to wherever it goes now: `before` is the draft this front end had before it.
    fn dispatch(
        &self,
        n: u64,
        command: Command,
        answered: Option<Answered>,
        before: Option<String>,
    ) {
        let mut guard = self.st.lock();
        let st = &mut *guard;
        match &st.role {
            Role::Host { engine, serving } => {
                let engine = engine.clone();
                let gate = serving.as_ref().map(Serving::gate);
                drop(guard);
                let at = At {
                    engine: &engine,
                    writer: LOCAL,
                    again: None,
                    from: None,
                    conn: 0,
                };
                let run = || command.clone().run(&at);
                let ran = match &gate {
                    Some(gate) => gate.run(run),
                    None => Some(run()),
                };
                match (ran, answered) {
                    (Some(value), Some(answered)) => answered(value),
                    (Some(_), None) => {}
                    // The folder is being let go (this front end left the host's role before
                    // the gate closed): it goes where the link stands now, to the next host.
                    (None, answered) => self.dispatch(n, command, answered, before),
                }
            }
            Role::Client { lines, stream } => {
                // Kept once it went (or failed to: the host may have read it all the same), with
                // the run it went to.
                let first = st.waiting.get(&n);
                let sent = first
                    .and_then(|p| p.sent)
                    .or_else(|| Some(crate::conversations::now_ms()));
                let to = first.and_then(|p| p.to).or(st.engine);
                // Copied: the waiting call keeps the command until its answer comes.
                let call = Call {
                    n,
                    command: command.clone(),
                    again: None,
                };
                // A host that takes no more lines is left: the reading thread notices, and
                // what waits goes to the next one.
                if wire::line(&call).is_none_or(|l| lines.try_send(l).is_err()) {
                    let _ = stream.shutdown(Shutdown::Both);
                }
                st.waiting.insert(
                    n,
                    Pending {
                        command,
                        answered,
                        sent,
                        to,
                        before,
                    },
                );
            }
            Role::Off => {
                let shown = show_waiting(st, &command);
                let before = coalesce(st, &command, before);
                st.waiting.insert(
                    n,
                    Pending {
                        command,
                        answered,
                        sent: None,
                        to: None,
                        before,
                    },
                );
                self.sync_outbox(st);
                drop(guard);
                if let Some(list) = shown {
                    self.tell_list(list);
                }
            }
        }
    }

    /// The engine answered an opening with the draft it records for this front end: kept,
    /// unless a later command of this front end set it since.
    pub fn opened(&self, id: &str, n: u64, text: String) {
        let mut st = self.st.lock();
        if st.bases.get(id).is_none_or(|b| b.at < n) {
            st.bases.insert(id.to_string(), Base { text, at: n });
        }
    }

    /// Text came back before every field (`EngineEvent::Draft`): the engine put it before the
    /// draft as each front end has it, and so does this one, unless a draft command of its own
    /// is still on its way (the engine sets the draft from that one after this).
    pub fn given_back(&self, ev: &EngineEvent) {
        let EngineEvent::Draft { id, text } = ev else {
            return;
        };
        let mut st = self.st.lock();
        let pending = st
            .waiting
            .values()
            .any(|p| p.command.draft_after().is_some_and(|(i, _)| i == id));
        if let (false, Some(base)) = (pending, st.bases.get_mut(id)) {
            base.text = put_before(text, &base.text);
        }
    }

    /// A conversation a client just made: in its list until the host's list holds it.
    pub fn provisional(&self, meta: &Meta) {
        let mut st = self.st.lock();
        if !matches!(st.role, Role::Host { .. }) && !st.list.iter().any(|m| m.id == meta.id) {
            st.list.insert(0, meta.clone());
        }
    }

    /// What waits and still means something later, as the outbox keeps it: before a
    /// conversation's first draft, the draft this front end had then.
    pub fn kept(&self, st: &State) -> Vec<Entry> {
        if matches!(st.role, Role::Host { .. }) {
            return Vec::new();
        }
        let mut out = Vec::new();
        let mut drafts = HashSet::new();
        for (n, p) in &st.waiting {
            if !p.command.lasting() {
                continue;
            }
            if let Some((id, _)) = p.command.draft_after()
                && drafts.insert(id.to_string())
                && let Some(base) = &p.before
            {
                let seen = Command::seen {
                    id: id.to_string(),
                    base: base.clone(),
                };
                out.push(((self.me, 0), seen));
            }
            out.push(((self.me, *n), p.command.clone()));
        }
        out
    }

    /// The outbox follows what waits, while no host takes it (or until what it held went).
    pub fn sync_outbox(&self, st: &mut State) {
        if !matches!(st.role, Role::Off) && !st.outboxed {
            return;
        }
        let kept = self.kept(st);
        if kept.is_empty() && !st.outboxed {
            return;
        }
        st.outboxed = !kept.is_empty();
        self.outbox.keep(kept);
    }

    /// The drafts as this front end has them, for a new engine: before what waits for it.
    pub fn seen(&self, st: &State) -> Vec<Command> {
        st.bases
            .iter()
            .filter_map(|(id, base)| {
                let first = st
                    .waiting
                    .values()
                    .find(|p| p.command.draft_after().is_some_and(|(i, _)| i == id));
                let text = match first {
                    Some(p) => p.before.clone()?,
                    None => base.text.clone(),
                };
                Some(Command::seen {
                    id: id.clone(),
                    base: text,
                })
            })
            .collect()
    }

    /// Starts the engine here and serves the others (`seat`: the folder held).
    pub fn host(self: &Arc<Self>, seat: Option<Seat>) {
        let Some(options) = &self.options else {
            tracing::error!("host: a client-only front end was asked to run the engine");
            return;
        };
        let (engine, rx) = match Engine::start(options()) {
            Ok(e) => e,
            Err(e) => {
                tracing::error!("host: the engine did not start: {e}");
                drop(seat);
                let link = self.clone();
                spawn("a1pa-link", move || {
                    std::thread::sleep(OTHER_AGAIN);
                    link.relink();
                });
                return;
            }
        };
        let engine = Arc::new(engine);
        let weak: Weak<Link> = Arc::downgrade(self);
        let serving = seat.map(|s| {
            s.serve(engine.clone(), Who::Terminal, move |k| {
                if k == Knocked::TakeOver
                    && let Some(link) = weak.upgrade()
                {
                    link.hand_over();
                }
            })
        });
        let (epoch, answers) = {
            let mut st = self.st.lock();
            if st.quit {
                drop(st);
                drop(serving);
                engine.hand_over();
                return;
            }
            st.config = engine.config();
            st.linking = false;
            st.told_other = None;
            // Its own engine from now on: the next host it is a client of is another.
            st.engine = None;
            // A call this front end sent to the host that went keeps its name here: the
            // message it sent is found by it (`chat::again`).
            let at = |again, from| At {
                engine: &engine,
                writer: LOCAL,
                again,
                from,
                conn: 0,
            };
            // The drafts as this front end had them with the engine before, then what waited
            // for a host, in order: what went to the host before, as sent again.
            for seen in self.seen(&st) {
                seen.run(&at(None, None));
            }
            let me = self.me;
            let answers: Vec<(Answered, Value)> = std::mem::take(&mut st.waiting)
                .into_iter()
                .filter_map(|(n, p)| {
                    let value = p.command.run(&at(p.sent, Some((me, n))));
                    p.answered.map(|a| (a, value))
                })
                .collect();
            if std::mem::take(&mut st.outboxed) {
                self.outbox.keep(Vec::new());
            }
            st.role = Role::Host {
                engine: engine.clone(),
                serving,
            };
            (self.new_link(LinkState::Hosting), answers)
        };
        for (answered, value) in answers {
            answered(value);
        }
        let link = self.clone();
        spawn("a1pa-engine-events", move || {
            let mut rx = rx;
            while let Some(ev) = rx.blocking_recv() {
                link.given_back(&ev);
                if !link.emit_for(epoch, FrontEvent::Engine(Box::new(ev))) {
                    return;
                }
            }
        });
    }

    /// A new link: its number, its state told first.
    pub fn new_link(&self, state: LinkState) -> u64 {
        let _emit = self.emit.lock();
        let epoch = self.epoch.fetch_add(1, Ordering::SeqCst) + 1;
        (self.sink)(FrontEvent::Link(state));
        epoch
    }

    /// To the front end, if link `epoch` is still the current one; false once it is not.
    pub fn emit_for(&self, epoch: u64, ev: FrontEvent) -> bool {
        let _emit = self.emit.lock();
        if self.epoch.load(Ordering::SeqCst) != epoch {
            return false;
        }
        (self.sink)(ev);
        true
    }

    /// The list as this front end shows it while no host is reached (what waits in it shown).
    fn tell_list(&self, list: Vec<Meta>) {
        let _emit = self.emit.lock();
        (self.sink)(FrontEvent::Engine(Box::new(EngineEvent::Conversations(
            list,
        ))));
    }

    /// A window takes over: once the commands running are done, the clients are told, every
    /// turn stops where it is, every memory is closed, the files are written; then the folder
    /// goes, and this front end comes back as the window's client.
    pub(super) fn hand_over(self: &Arc<Self>) {
        // This process owns the desktop and the job handles. Keep serving it until a zero
        // inventory is confirmed; another process cannot inherit these live bench objects.
        if !matches!(crate::bench::has_windows(), Ok(false)) {
            return;
        }
        let (engine, serving) = {
            let mut st = self.st.lock();
            let Role::Host { engine, serving } = std::mem::replace(&mut st.role, Role::Off) else {
                return;
            };
            {
                let _emit = self.emit.lock();
                self.epoch.fetch_add(1, Ordering::SeqCst);
            }
            st.grace = Some(Instant::now() + GRACE);
            st.linking = true;
            // What waits meanwhile shows in it.
            st.list = engine.conversations();
            (engine, serving)
        };
        if let Some(s) = &serving {
            s.hand_over();
        }
        engine.hand_over();
        drop(serving);
        // Its runtime may wait for work on its blocking threads: never this one.
        spawn("a1pa-engine-gone", move || drop(engine));
        self.clone().relink_in_background();
    }
}

/// A message sent while no host is reached shows in its conversation's queue, as the engine
/// will queue it: the list to tell, if it changed.
fn show_waiting(st: &mut State, command: &Command) -> Option<Vec<Meta>> {
    let (Command::send { id, text, files }
    | Command::send_answer {
        id, text, files, ..
    }
    | Command::send_now { id, text, files }) = command
    else {
        return None;
    };
    let m = st.list.iter_mut().find(|m| m.id == *id)?;
    // Copied: the command keeps its own, to go once a host is reached.
    m.queue.push(Queued::local(Out {
        text: text.clone(),
        files: files.clone(),
    }));
    Some(st.list.clone())
}

/// While no host is reached, only a conversation's last draft matters: earlier drafts waiting
/// for it are dropped (each is the whole field), and the draft this front end had before the
/// first of them goes to the first draft command that stays. The draft as it stands: `before`.
fn coalesce(st: &mut State, command: &Command, before: Option<String>) -> Option<String> {
    let Command::set_draft { id, .. } = command else {
        return before;
    };
    let older: Vec<u64> = st
        .waiting
        .iter()
        .filter(|(_, p)| matches!(&p.command, Command::set_draft { id: i, .. } if i == id))
        .map(|(n, _)| *n)
        .collect();
    let mut first = None;
    for n in older {
        if let Some(p) = st.waiting.remove(&n)
            && first.is_none()
        {
            first = Some((n, p.before));
        }
    }
    let Some((from, first_before)) = first else {
        return before;
    };
    // A message sent in between now comes first for that conversation: it starts from there.
    let between = st
        .waiting
        .range_mut(from..)
        .map(|(_, p)| p)
        .find(|p| p.command.draft_after().is_some_and(|(i, _)| i == id));
    match between {
        Some(p) => {
            p.before = first_before;
            before
        }
        None => first_before,
    }
}
