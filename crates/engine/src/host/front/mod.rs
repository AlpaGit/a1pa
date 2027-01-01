//! A front end on its data folder (the terminal): it hosts the engine when no one does, else it
//! is a client of the front end that does, and it switches on its own:
//!
//! - A window starts while it hosts: it lets the folder go (`hand_over`) and comes back as a
//!   client of the window. It does not take the folder back for a while (`GRACE`), so the window
//!   gets it; the clients it served wait in the same way.
//! - Its host quits or crashes: it takes the folder if it is free and starts the engine, else it
//!   connects to whichever client took it.
//! - Its host is another build: it says so (`LinkState::OtherBuild`) and tries again.
//!
//! Its commands are the engine's (`commands`): run here when it hosts, sent to the host when it
//! is a client. A command sent and not answered is sent again to the next host, under the same
//! name, so it runs once (`Calls`); one asked while no host is reached waits for it, and what of
//! it still means something later is kept on disk meanwhile (`outbox`), shown as waiting. Nothing
//! here waits on the socket: a host that takes no more lines is left, and reached again.
//!
//! The engine knows, for each front end, the draft as that front end last had it (`drafts`).
//! This front end keeps the same, and gives it to every new engine first: a host that changed
//! never makes its next save replace what was typed elsewhere meanwhile.

mod client;
mod files;
mod link;
mod reads;

use std::collections::{BTreeMap, HashMap};
use std::net::Shutdown;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, mpsc};
use std::time::{Duration, SystemTime};

use parking_lot::Mutex;
use serde::de::DeserializeOwned;
use serde_json::Value;

use super::commands::Command;
use super::outbox::Outbox;
use super::seat::{self, Claim, Who};
use crate::config::Config;
use crate::conversations::{Meta, fresh, new_id};
use crate::drafts::Writer;
use crate::{Engine, EngineEvent, Options};
use link::{Link, Reach, Role, State};

/// How long a front end that let the folder go for a window (or was told so by its host) waits
/// for that window before it may take the folder itself.
const GRACE: Duration = Duration::from_secs(15);
/// How long an answer is awaited by `ask` (a handover takes a second or two). Under test a
/// handover takes milliseconds, but a host's answer may take more than a second on a machine
/// running hundreds of tests: a test that asks waits for it rather than failing.
const ASK: Duration = if cfg!(test) {
    Duration::from_secs(5)
} else {
    Duration::from_secs(3)
};

/// What reaches the front end: the engine's events, and where it stands.
#[derive(Debug)]
pub enum FrontEvent {
    Engine(Box<EngineEvent>),
    Link(LinkState),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LinkState {
    /// This process runs the engine. What the front end showed of the turns is void: the
    /// engine's events follow.
    Hosting,
    /// A client of the front end that runs the engine. The same.
    Connected,
    /// Connected, and what streamed there at that moment has all come (the turns at work, their
    /// failures). On the same run of the host as before (`same_run`), a turn seen at work before
    /// the link and not at work now ended meanwhile; on another run, the former one cut it, and
    /// the new one resumes it or says so.
    CaughtUp { same_run: bool },
    /// Another app has a1pa's work (`moving`): no engine runs here, and this front end ends.
    Moved,
    /// The front end that runs the engine is another build of a1pa: this one waits until it
    /// quits (it then takes its place) or is the same build.
    OtherBuild { theirs: String },
}

pub struct Front {
    link: Arc<Link>,
}

type Sink = Box<dyn Fn(FrontEvent) + Send + Sync>;
type Answered = Box<dyn FnOnce(Value) + Send>;

impl Front {
    /// Takes its place on the data folder: hosts (starting the engine with `options`), or
    /// connects to the host. `sink` gets the events, from other threads.
    pub fn start(
        data: &Path,
        options: impl Fn() -> Options + Send + Sync + 'static,
        sink: impl Fn(FrontEvent) + Send + Sync + 'static,
    ) -> Front {
        Front::begin(data, Some(Box::new(options)), sink)
    }

    /// A front end that never runs the engine (the conversations' MCP server, `outside`): a
    /// client of the front end that does, waiting for one while none runs.
    pub fn client(data: &Path, sink: impl Fn(FrontEvent) + Send + Sync + 'static) -> Front {
        Front::begin(data, None, sink)
    }

    fn begin(
        data: &Path,
        options: Option<Box<dyn Fn() -> Options + Send + Sync>>,
        sink: impl Fn(FrontEvent) + Send + Sync + 'static,
    ) -> Front {
        let me = me();
        let link = Arc::new(Link {
            data: data.to_path_buf(),
            me,
            options,
            sink: Box::new(sink),
            st: Mutex::new(State {
                role: Role::Off,
                next: 1,
                waiting: BTreeMap::new(),
                config: Config::default(),
                grace: None,
                quit_by_user: false,
                linking: true,
                quit: false,
                told_other: None,
                engine: None,
                same_run: false,
                list: Vec::new(),
                connectors: Vec::new(),
                bases: HashMap::new(),
                outboxed: false,
            }),
            epoch: AtomicU64::new(0),
            emit: Mutex::new(()),
            outbox: Outbox::new(data, me),
        });
        let claim = match link.options {
            Some(_) => seat::claim(data, Who::Terminal),
            None => Claim::Client,
        };
        match claim {
            Claim::Host(seat) => link.host(Some(seat)),
            Claim::Alone => link.host(None),
            Claim::Moved => {
                link.new_link(LinkState::Moved);
            }
            Claim::Client | Claim::Shown => {
                if link.connect() != Reach::Linked {
                    link.clone().relink_in_background();
                }
            }
        }
        Front { link }
    }

    /// Under test: the read waits left on this client's link, its host's side and its own, as
    /// each was linked (`host::LEFT_WAITS`).
    #[cfg(test)]
    pub(crate) fn waits_left(&self) -> Vec<Option<Duration>> {
        let left = crate::host::LEFT_WAITS
            .lock()
            .map(|l| l.clone())
            .unwrap_or_default();
        left.into_iter()
            .filter(|(me, _)| *me == self.link.me)
            .map(|(_, wait)| wait)
            .collect()
    }

    /// Whether an engine is reached now: this process runs it, or a link to the one that does
    /// stands (a host that left is noticed when its link closes, before another is found).
    pub fn reached(&self) -> bool {
        !matches!(self.link.st.lock().role, Role::Off)
    }

    /// Whether the host this front end was a client of said the user quit it on purpose: a
    /// command that waits stops there, rather than starting a host of its own.
    pub fn host_quit_by_user(&self) -> bool {
        self.link.st.lock().quit_by_user
    }

    /// The data folder it is a front end of.
    pub fn data(&self) -> &Path {
        &self.link.data
    }

    /// Whether this process runs the engine now.
    pub fn hosting(&self) -> bool {
        matches!(self.link.st.lock().role, Role::Host { .. })
    }

    /// The engine, while this process runs it.
    pub fn engine(&self) -> Option<Arc<Engine>> {
        match &self.link.st.lock().role {
            Role::Host { engine, .. } => Some(engine.clone()),
            _ => None,
        }
    }

    /// The conversations as last known, never waited on: the engine's own when hosting, else
    /// as the host last told them (at the welcome, then as they change).
    pub fn known_conversations(&self) -> Vec<Meta> {
        let st = self.link.st.lock();
        match &st.role {
            Role::Host { engine, .. } => engine.conversations(),
            _ => st.list.clone(),
        }
    }

    /// Conversation `id` as last known (as `known_conversations`), the list not copied.
    pub fn known_conversation(&self, id: &str) -> Option<Meta> {
        let st = self.link.st.lock();
        match &st.role {
            // Copied: the one meta, out of the lock.
            Role::Host { engine, .. } => engine.inner.convs.lock().get(id).cloned(),
            // Copied: the one meta, out of the lock.
            _ => st.list.iter().find(|m| m.id == id).cloned(),
        }
    }

    /// The connectors as last known, never waited on (as `known_conversations`).
    pub fn known_connectors(&self) -> Vec<crate::ConnectorView> {
        let st = self.link.st.lock();
        match &st.role {
            Role::Host { engine, .. } => engine.connectors(),
            _ => st.connectors.clone(),
        }
    }

    /// The settings as last known (a client knows them from its host).
    pub fn settings(&self) -> Config {
        let st = self.link.st.lock();
        match &st.role {
            Role::Host { engine, .. } => engine.config(),
            _ => st.config.clone(),
        }
    }

    /// The front end goes: hosting, it lets its clients go (one takes its place), stops every
    /// turn where it is, closes every memory and writes its files first. What no host answered
    /// yet is kept on disk first, for the next host to take in (`outbox`).
    pub fn quit(&self) {
        self.quit_as(false);
    }

    /// The same, the user quitting on purpose (Quit): hosting, its clients are told so first
    /// (`Out::QuitByUser`).
    pub fn quit_by_user(&self) {
        self.quit_as(true);
    }

    fn quit_as(&self, by_user: bool) {
        let (role, kept, outboxed) = {
            let mut st = self.link.st.lock();
            st.quit = true;
            let _emit = self.link.emit.lock();
            self.link.epoch.fetch_add(1, Ordering::SeqCst);
            let kept = self.link.kept(&st);
            (
                std::mem::replace(&mut st.role, Role::Off),
                kept,
                st.outboxed,
            )
        };
        if !kept.is_empty() || outboxed {
            self.link.outbox.flush(kept);
        }
        match role {
            Role::Host { engine, serving } => {
                if let Some(s) = &serving {
                    s.close(by_user);
                }
                engine.hand_over();
                drop(serving);
                // The front end goes, its process with it: the calls the handover stopped take
                // their scratch folders first (left, they would wait for the next start's repair).
                alpaa_connectors::scratch_settled(crate::leave::SCRATCH_END);
            }
            Role::Client { stream, .. } => {
                let _ = stream.shutdown(Shutdown::Both);
            }
            Role::Off => {}
        }
    }

    pub(crate) fn tell(&self, command: Command) {
        self.link.go(command, None);
    }

    /// Asks and waits for the answer, `ASK` at most (none at all while no host can answer):
    /// for what a front end needs before it goes on (its first list). Given up, the command is
    /// never asked again.
    pub(crate) fn ask<T: DeserializeOwned>(&self, command: Command) -> Option<T> {
        self.ask_within(command, ASK)
    }

    /// Asks and waits for the answer, `within` at most (none at all while no host can answer).
    pub(crate) fn ask_within<T: DeserializeOwned>(
        &self,
        command: Command,
        within: Duration,
    ) -> Option<T> {
        let (tx, rx) = mpsc::channel();
        let n = self.link.go(
            command,
            Some(Box::new(move |v| {
                let _ = tx.send(v);
            })),
        );
        let wait = if self.link.unreachable() {
            Duration::ZERO
        } else {
            within
        };
        match rx.recv_timeout(wait) {
            Ok(v) => serde_json::from_value(v).ok(),
            Err(_) => {
                self.link.st.lock().waiting.remove(&n);
                None
            }
        }
    }

    /// Opens a conversation: `Opened` comes back as an event. The draft as the engine records
    /// it for this front end comes back too, and is kept (`drafts`).
    pub fn open(&self, id: String) {
        let link = Arc::downgrade(&self.link);
        let conv = id.clone();
        let n = self.link.number();
        self.link.go_as(
            n,
            Command::open { id },
            Some(Box::new(move |v| {
                if let (Some(link), Ok(base)) = (link.upgrade(), serde_json::from_value(v)) {
                    link.opened(&conv, n, base);
                }
            })),
        );
    }

    /// A new conversation, shown at once under an id of this front end's: the engine makes it
    /// under that id, now or as soon as a host is reached.
    pub fn create(&self) -> Option<Meta> {
        self.create_in(Vec::new())
    }

    /// The same, tied to `folders` (those of the conversation shown, or a project's).
    pub fn create_in(&self, folders: Vec<std::path::PathBuf>) -> Option<Meta> {
        // Copied: the meta shown at once and the command each keep the folders (a path or two).
        let meta = fresh(
            new_id(),
            crate::new_pick(&self.settings()),
            None,
            String::new(),
            folders.clone(),
        );
        self.link.provisional(&meta);
        // Copied: the meta goes back to the caller, the command keeps its id.
        let id = meta.id.clone();
        let command = match folders.is_empty() {
            true => Command::create_as { id },
            false => Command::create_in { id, folders },
        };
        self.link.go(command, None);
        Some(meta)
    }

    /// Queued message `q` taken back: `then` gets its text and files once the engine answers
    /// (None: it had already left). Never waits.
    pub fn unqueue_then(
        &self,
        id: String,
        q: u64,
        then: impl FnOnce(Option<crate::conversations::Out>) + Send + 'static,
    ) {
        self.link.go(
            Command::unqueue { id, q },
            Some(Box::new(move |v| {
                then(
                    serde_json::from_value::<Option<crate::conversations::Out>>(v)
                        .ok()
                        .flatten(),
                );
            })),
        );
    }
}

/// A number of this process's own, never `LOCAL`.
fn me() -> Writer {
    let t = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos() as u64);
    (t ^ (u64::from(std::process::id()) << 32)) | 1
}

fn spawn(name: &str, f: impl FnOnce() + Send + 'static) {
    if let Err(e) = std::thread::Builder::new().name(name.into()).spawn(f) {
        tracing::error!("host: {name}: {e}");
    }
}
