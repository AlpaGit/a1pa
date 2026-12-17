//! What the host sends its clients: every event of the engine, in the order the engine emits it
//! (a tap on its outlet), serialized once on this thread and handed to each client's writer.
//!
//! - A client that joins gets the settings, the list, the connectors, and what streams at that
//!   moment (`Mirror`): a reply half written, a turn running, a failure shown, approvals waiting.
//! - What answers one client (a page, an opening, a command's reply) goes to it alone.
//! - The list goes whole at the welcome, then as what changed (`Out::Metas`); the settings go
//!   when they change (`Out::Config`). No API key ever goes (`commands::unkeyed`).
//! - Each client's lines wait in a queue of its own. One that falls `BEHIND` (suspended, frozen)
//!   is let go at once: it joins again, and its welcome holds what the engine holds then.

use std::collections::{HashMap, HashSet};
use std::net::{Shutdown, TcpStream};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, Sender};

use alpaa_core::Kind;

use super::commands::{unkeyed, unkeyed_views};
use super::wire::{self, Answer, Out};
use crate::config::Config;
use crate::conversations::{Meta, sort_list};
use crate::drafts::Writer;
use crate::{Engine, EngineEvent, Failure, TurnState};

/// Bytes waiting to go to one client past which it is let go.
const BEHIND: usize = if cfg!(test) {
    256 * 1024
} else {
    64 * 1024 * 1024
};

pub(super) enum Hub {
    /// An event, for every client (None) or the one front end it answers.
    Event(EngineEvent, Option<Writer>),
    Join {
        conn: u64,
        writer: Writer,
        client: Client,
    },
    Reply {
        conn: u64,
        n: u64,
        value: serde_json::Value,
    },
    Failed {
        conn: u64,
        n: u64,
    },
    Leave(u64),
    /// Tells every client the folder goes to a window, then lets them go.
    HandOver,
    /// Tells every client the user quit the host, then lets them go (one takes its place).
    QuitByUser,
    /// Lets every client go: the host quits (one of them takes its place).
    Close,
}

/// A client as the hub writes to it.
pub(super) struct Client {
    pub out: Sender<Arc<[u8]>>,
    /// Bytes handed to its writer and not written yet.
    pub queued: Arc<AtomicUsize>,
    /// Its socket, shut to let it go at once (its writer may be stuck writing).
    pub cut: TcpStream,
}

impl Client {
    /// False: it fell behind, or is gone; it is let go.
    fn take(&self, line: &Arc<[u8]>) -> bool {
        // Counted before this line: one line, however long, always goes to a client that keeps up.
        let queued = self.queued.fetch_add(line.len(), Ordering::SeqCst);
        if queued > BEHIND || self.out.send(line.clone()).is_err() {
            tracing::info!("host: a client fell behind; it joins again");
            let _ = self.cut.shutdown(Shutdown::Both);
            return false;
        }
        true
    }
}

/// Whether the hub needs an event while no client is there: what streams, for the next one
/// that joins. The rest is not even cloned then.
pub(super) fn mirrored(ev: &EngineEvent) -> bool {
    matches!(
        ev,
        EngineEvent::Delta { .. }
            | EngineEvent::Restream { .. }
            | EngineEvent::Logged { .. }
            | EngineEvent::Turn { .. }
            | EngineEvent::Failure { .. }
            | EngineEvent::Approval { .. }
            | EngineEvent::Approved { .. }
    )
}

#[derive(Default)]
struct Clients {
    conns: HashMap<u64, (Writer, Client)>,
    /// The list and the settings as the clients have them.
    list: HashMap<String, Meta>,
    config: Option<Config>,
}

impl Clients {
    /// `line` to every client `to` names (all for None).
    fn deliver(&mut self, line: &Arc<[u8]>, to: Option<Writer>) {
        self.conns
            .retain(|_, (w, c)| to.is_some_and(|t| t != *w) || c.take(line));
    }

    fn send(&mut self, out: &Out, to: Option<Writer>) {
        if let Some(line) = wire::line(out) {
            self.deliver(&line, to);
        }
    }

    /// What changed in the list since the clients had it.
    fn changed(&mut self, now: &[Meta]) -> Option<Out> {
        let mut set = Vec::new();
        for m in now {
            if self.list.get(&m.id) != Some(m) {
                set.push(wire::listed(m));
            }
        }
        let ids: HashSet<&str> = now.iter().map(|m| m.id.as_str()).collect();
        let gone: Vec<String> = self
            .list
            .keys()
            .filter(|id| !ids.contains(id.as_str()))
            .cloned()
            .collect();
        for id in &gone {
            self.list.remove(id);
        }
        for (m, _) in &set {
            self.list.insert(m.id.clone(), m.clone());
        }
        (!set.is_empty() || !gone.is_empty()).then_some(Out::Metas { set, gone })
    }

    /// Applies an incremental conversation delta against the clients' view in O(delta).
    fn apply_delta(&mut self, set: &[Meta], gone: &[String]) -> Option<Out> {
        // Allocated: only removed ids that clients actually held.
        let mut removed = Vec::with_capacity(gone.len());
        for id in gone {
            if self.list.remove(id).is_some() {
                // Cloned: wire message owns each removed id.
                removed.push(id.clone());
            }
        }
        // Allocated: only conversations that actually changed since the clients' last state.
        let mut changed = Vec::with_capacity(set.len());
        for m in set {
            if self.list.get(&m.id) != Some(m) {
                removed.retain(|r| r != &m.id);
                changed.push(wire::listed(m));
                // Cloned: hub tracks what clients hold so duplicate deltas are filtered out.
                self.list.insert(m.id.clone(), m.clone());
            }
        }
        (!changed.is_empty() || !removed.is_empty()).then_some(Out::Metas {
            set: changed,
            gone: removed,
        })
    }

    /// The settings, if they changed since the clients had them.
    fn config(&mut self, engine: &Engine) -> Option<Out> {
        let now = unkeyed(engine.config());
        (self.config.as_ref() != Some(&now)).then(|| {
            self.config = Some(now.clone());
            Out::Config(Box::new(now))
        })
    }
}

/// A name for this host's run, drawn once: the standard library's hasher keys come from the
/// system's random source, so two runs never share one.
fn run_name() -> u64 {
    use std::hash::{BuildHasher, Hasher};
    let mut h = std::collections::hash_map::RandomState::new().build_hasher();
    h.write_u128(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos()),
    );
    h.finish()
}

pub(super) fn run(rx: Receiver<Hub>, engine: &Engine) {
    let name = run_name();
    let mut clients = Clients::default();
    let mut mirror = Mirror::default();
    for msg in rx {
        match msg {
            Hub::Event(ev, to) => {
                if to.is_none() {
                    mirror.see(&ev);
                }
                if clients.conns.is_empty() {
                    continue;
                }
                let settings = to.is_none()
                    && matches!(
                        ev,
                        EngineEvent::Conversations(_)
                            | EngineEvent::Metas { .. }
                            | EngineEvent::Connectors(_)
                    );
                // The settings before the event they come with: a client takes them in silently
                // (`Out::Config`), so its front end, told of the list, draws it with them.
                if settings && let Some(out) = clients.config(engine) {
                    clients.send(&out, None);
                }
                let out = match ev {
                    EngineEvent::Conversations(list) if to.is_none() => clients.changed(&list),
                    EngineEvent::Metas { set, gone } if to.is_none() => {
                        clients.apply_delta(&set, &gone)
                    }
                    // `Metas` is never serialized as `Out::Event` (`#[serde(skip)]`); ignore any
                    // targeted send so it can never reach the wire encoder.
                    EngineEvent::Metas { .. } => None,
                    EngineEvent::Connectors(views) => {
                        Some(Out::Event(EngineEvent::Connectors(unkeyed_views(views))))
                    }
                    ev => Some(Out::Event(ev)),
                };
                if let Some(out) = out {
                    clients.send(&out, to);
                }
            }
            Hub::Join {
                conn,
                writer,
                client,
            } => {
                // The list and settings as the other clients have them (what changes is sent
                // against that, to all alike); the engine's own for the first one.
                if clients.conns.is_empty() {
                    clients.list = engine
                        .conversations()
                        .into_iter()
                        .map(|m| (m.id.clone(), m))
                        .collect();
                    clients.config = Some(unkeyed(engine.config()));
                }
                let mut list: Vec<Meta> = clients.list.values().cloned().collect();
                sort_list(&mut list);
                let config = clients
                    .config
                    .clone()
                    .unwrap_or_else(|| unkeyed(engine.config()));
                let welcome = wire::line(&Answer::Welcome {
                    config: Box::new(config),
                    engine: name,
                });
                // The list, then the connectors, right after the welcome: a client takes both
                // before it counts as linked (`Front`). Git Bash as it stands, for the agents'
                // shell in its settings; the list's projects, for its layout; the folders a CLI
                // worked in, for its empty state and its recent folders; the projects' scripts
                // as they run.
                let list = Out::List(list.iter().map(wire::listed).collect());
                let connectors = EngineEvent::Connectors(unkeyed_views(engine.connectors()));
                let git_bash = EngineEvent::GitBash(engine.git_bash());
                let update = EngineEvent::Update(engine.update());
                let projects = EngineEvent::Projects(engine.projects());
                let worked = EngineEvent::Worked(engine.worked());
                let schedules = EngineEvent::Schedules(engine.schedules());
                let worklists = EngineEvent::Worklists(engine.worklists());
                let scripts = EngineEvent::Scripts(engine.script_runs());
                let requests = EngineEvent::Requests(engine.requests());
                // Each linked folder's TEMP markers, as last found.
                let unfinished = engine.unfinished().into_iter().map(EngineEvent::Unfinished);
                // Last, the end of what streams now: a client tells from there which turn ended
                // while its link was down.
                let mut lines = welcome
                    .into_iter()
                    .chain(wire::line(&list))
                    .chain(
                        [
                            connectors, git_bash, update, projects, worked, schedules, worklists,
                            scripts, requests,
                        ]
                        .into_iter()
                        .chain(unfinished)
                        .chain(mirror.catch_up())
                        .filter_map(|ev| wire::line(&Out::Event(ev))),
                    )
                    .chain(wire::line(&Out::CaughtUp));
                if lines.all(|l| client.take(&l)) {
                    clients.conns.insert(conn, (writer, client));
                }
            }
            Hub::Reply { conn, n, value } => reply(&mut clients, conn, &Out::Reply { n, value }),
            Hub::Failed { conn, n } => reply(&mut clients, conn, &Out::Failed { n }),
            Hub::Leave(conn) => {
                clients.conns.remove(&conn);
            }
            Hub::HandOver => {
                clients.send(&Out::HandingOver, None);
                return;
            }
            Hub::QuitByUser => {
                clients.send(&Out::QuitByUser, None);
                return;
            }
            Hub::Close => return,
        }
    }
}

fn reply(clients: &mut Clients, conn: u64, out: &Out) {
    let gone = match (clients.conns.get(&conn), wire::line(out)) {
        (Some((_, c)), Some(line)) => !c.take(&line),
        _ => false,
    };
    if gone {
        clients.conns.remove(&conn);
    }
}

/// What a conversation streams now, as the front ends see it from the events: a client that
/// joins gets it, so a reply half written shows whole, a turn running shows running.
#[derive(Default)]
pub(crate) struct Mirror(HashMap<String, Live>);

#[derive(Default)]
struct Live {
    turn: Option<TurnState>,
    /// When the turn at work began: one that joins counts from there.
    began: Option<crate::Began>,
    text: String,
    thinking: String,
    failure: Option<Failure>,
    /// The coding agent's approvals waiting on the user: one that joins can answer them.
    asks: Vec<alpaa_core::Approval>,
    /// Where the last call of each kind's context went: one that joins shows it before the
    /// next call.
    spreads: crate::context::Last,
    /// What its coding agent runs in the background: one that joins shows it.
    jobs: Vec<alpaa_core::Job>,
    /// The agent's own list in the turn at work: one that joins shows it.
    todos: Vec<alpaa_core::Todo>,
    /// The CLI's own subagents that run: one that joins shows them in the track (their threads
    /// it reads when it opens one, `cli_agent`).
    agents: Vec<crate::cli_agents::CliAgent>,
}

impl Mirror {
    pub(crate) fn see(&mut self, ev: &EngineEvent) {
        let (id, live) = match ev {
            EngineEvent::Delta { id, thought, text } => {
                let live = self.0.entry(id.clone()).or_default();
                if *thought {
                    live.thinking.push_str(text);
                } else {
                    live.text.push_str(text);
                }
                (id, live)
            }
            EngineEvent::Restream { id } => {
                let live = self.0.entry(id.clone()).or_default();
                live.text.clear();
                live.thinking.clear();
                (id, live)
            }
            EngineEvent::Logged { id, roots } if roots.iter().any(|r| r.kind != Kind::User) => {
                let live = self.0.entry(id.clone()).or_default();
                live.text.clear();
                live.thinking.clear();
                (id, live)
            }
            EngineEvent::Turn { id, state, began } => {
                let live = self.0.entry(id.clone()).or_default();
                live.began = *began;
                match state {
                    TurnState::Idle => {
                        live.turn = None;
                        live.text.clear();
                        live.thinking.clear();
                        // An approval belongs to its call: none waits once the turn is over,
                        // whether it said so or not (a stop, a takeover). The agent's list is the
                        // turn's.
                        live.asks.clear();
                        live.todos.clear();
                    }
                    TurnState::Running => {
                        live.failure = None;
                        live.turn = Some(state.clone());
                    }
                    TurnState::Waiting { in_call: false, .. } => {
                        live.asks.clear();
                        live.turn = Some(state.clone());
                    }
                    _ => live.turn = Some(state.clone()),
                }
                (id, live)
            }
            EngineEvent::Failure { id, failure } => {
                let live = self.0.entry(id.clone()).or_default();
                live.failure = Some(failure.clone());
                (id, live)
            }
            EngineEvent::Approval { id, approval } => {
                let live = self.0.entry(id.clone()).or_default();
                live.asks.retain(|a| a.id != approval.id);
                live.asks.push(approval.clone());
                (id, live)
            }
            EngineEvent::Approved { id, approval, .. } => {
                let live = self.0.entry(id.clone()).or_default();
                live.asks.retain(|a| a.id != *approval);
                (id, live)
            }
            EngineEvent::Jobs { id, jobs } => {
                let live = self.0.entry(id.clone()).or_default();
                // Cloned: kept for one that joins, a few short strings a job.
                live.jobs = jobs.clone();
                (id, live)
            }
            EngineEvent::Todos { id, todos } => {
                let live = self.0.entry(id.clone()).or_default();
                // Cloned: kept for one that joins, a few short steps.
                live.todos = todos.clone();
                (id, live)
            }
            EngineEvent::Context { id, spread } => {
                let live = self.0.entry(id.clone()).or_default();
                // Cloned: kept for one that joins, a few hundred bytes a kind of call.
                live.spreads.keep(spread.clone());
                (id, live)
            }
            EngineEvent::CliAgent { id, agent } => {
                let live = self.0.entry(id.clone()).or_default();
                live.agents.retain(|a| a.call != agent.call);
                if agent.ended.is_none() {
                    // Cloned: kept for one that joins while it runs, a few short strings.
                    live.agents.push(agent.clone());
                }
                (id, live)
            }
            _ => return,
        };
        if live.turn.is_none()
            && live.text.is_empty()
            && live.thinking.is_empty()
            && live.failure.is_none()
            && live.asks.is_empty()
            && live.spreads.is_empty()
            && live.jobs.is_empty()
            && live.todos.is_empty()
            && live.agents.is_empty()
        {
            let id = id.clone();
            self.0.remove(&id);
        }
    }

    /// What streams now, as the events that would show it.
    pub(crate) fn catch_up(&self) -> Vec<EngineEvent> {
        let mut out = Vec::new();
        for (id, live) in &self.0 {
            if let Some(state) = &live.turn {
                out.push(EngineEvent::Turn {
                    id: id.clone(),
                    state: state.clone(),
                    began: live.began,
                });
            }
            for (thought, text) in [(true, &live.thinking), (false, &live.text)] {
                if !text.is_empty() {
                    out.push(EngineEvent::Delta {
                        id: id.clone(),
                        thought,
                        text: text.clone(),
                    });
                }
            }
            if let Some(failure) = &live.failure {
                out.push(EngineEvent::Failure {
                    id: id.clone(),
                    failure: failure.clone(),
                });
            }
            out.extend(live.asks.iter().map(|a| EngineEvent::Approval {
                id: id.clone(),
                approval: a.clone(),
            }));
            out.extend(
                live.spreads
                    .all()
                    .iter()
                    .map(|spread| EngineEvent::Context {
                        id: id.clone(),
                        spread: spread.clone(),
                    }),
            );
            if !live.jobs.is_empty() {
                out.push(EngineEvent::Jobs {
                    id: id.clone(),
                    // Cloned: the catch-up's own copy, a few short strings a job.
                    jobs: live.jobs.clone(),
                });
            }
            if !live.todos.is_empty() {
                out.push(EngineEvent::Todos {
                    id: id.clone(),
                    // Cloned: the catch-up's own copy, a few short steps.
                    todos: live.todos.clone(),
                });
            }
            out.extend(live.agents.iter().map(|a| EngineEvent::CliAgent {
                id: id.clone(),
                // Cloned: the catch-up's own copy, a few short strings.
                agent: a.clone(),
            }));
        }
        out
    }
}
