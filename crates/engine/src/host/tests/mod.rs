//! A host and its clients in one process, over loopback, on a throwaway data folder: what one
//! front end sends shows in every one, a window takes over from a terminal, a client takes the
//! place of a host that quits, and another build is told. `losses`: nothing is lost on the way;
//! `bounds`: what a stranger, a slow client or a frozen host can't do.

mod again;
mod bounds;
mod commands;
mod losses;
mod raw;
mod shape;

use std::io::BufReader;
use std::path::Path;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

use alpaa_core::{Kind, Pick};
use tokio::sync::mpsc::UnboundedReceiver;

use super::wire::{self, Answer, Knock};
use super::*;
use crate::config::Paths;
use crate::{Engine, EngineEvent, Options, TurnState, demo};

const WAIT: Duration = Duration::from_secs(20);

fn options(dir: &Path, pace_ms: u64) -> impl Fn() -> Options + Send + Sync + 'static {
    let dir = dir.to_path_buf();
    move || Options {
        paths: Paths::in_dir(&dir),
        factory: demo::factory(Duration::from_millis(pace_ms), None),
        pricer: Arc::new(|_: &Pick, _: &alpaa_core::Usage| 0),
        features: Default::default(),
    }
}

fn data(dir: &Path) -> std::path::PathBuf {
    Paths::in_dir(dir).data
}

/// A window's claim on the folder, `WAIT` at most: the window knocks until the host lets the
/// folder go, as it should, so a host that never does fails here rather than hangs.
fn window_claim(dir: &Path) -> Claim {
    let (tx, rx) = mpsc::channel();
    // Owned: the thread that knocks keeps the folder's path.
    let data = data(dir);
    std::thread::spawn(move || {
        let _ = tx.send(claim(&data, Who::Window));
    });
    rx.recv_timeout(WAIT)
        .expect("the window took the folder in time")
}

/// What a front end got.
struct Seen(Receiver<FrontEvent>);

impl Seen {
    fn wait<T>(&self, what: &str, mut f: impl FnMut(&FrontEvent) -> Option<T>) -> T {
        let end = Instant::now() + WAIT;
        loop {
            let left = end.saturating_duration_since(Instant::now());
            assert!(!left.is_zero(), "never came: {what}");
            match self.0.recv_timeout(left) {
                Ok(ev) => {
                    if let Some(t) = f(&ev) {
                        return t;
                    }
                }
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                // Never a loop that spins to the end of the wait.
                Err(mpsc::RecvTimeoutError::Disconnected) => {
                    panic!("the front end went before: {what}")
                }
            }
        }
    }

    fn link(&self, state: LinkState) {
        self.wait(&format!("{state:?}"), |e| {
            matches!(e, FrontEvent::Link(s) if *s == state).then_some(())
        });
    }

    fn engine<T>(&self, what: &str, mut f: impl FnMut(&EngineEvent) -> Option<T>) -> T {
        self.wait(what, |e| match e {
            FrontEvent::Engine(ev) => f(ev),
            FrontEvent::Link(_) => None,
        })
    }
}

fn front(dir: &Path, pace_ms: u64) -> (Front, Seen) {
    let (tx, rx) = mpsc::channel();
    let front = Front::start(&data(dir), options(dir, pace_ms), move |ev| {
        let _ = tx.send(ev);
    });
    (front, Seen(rx))
}

/// The user's message `text` logged in `id`.
fn user_logged(id: &str, text: &str) -> impl FnMut(&EngineEvent) -> Option<()> {
    let (id, text) = (id.to_string(), text.to_string());
    move |e| match e {
        EngineEvent::Logged { id: i, roots } if *i == id => roots
            .iter()
            .any(|r| r.kind == Kind::User && r.text == text)
            .then_some(()),
        _ => None,
    }
}

fn reply_logged(id: &str) -> impl FnMut(&EngineEvent) -> Option<()> {
    let id = id.to_string();
    move |e| match e {
        EngineEvent::Logged { id: i, roots } if *i == id => {
            roots.iter().any(|r| r.kind == Kind::Agent).then_some(())
        }
        _ => None,
    }
}

/// A conversation on the demo connector, from a front end that hosts.
fn conversation(front: &Front) -> String {
    front.add_connector(demo::connector());
    front.create().expect("a conversation").id
}

#[test]
fn a_message_sent_from_a_client_is_logged_and_streams_to_both() {
    let dir = tempfile::tempdir().unwrap();
    let (host, hev) = front(dir.path(), 0);
    assert!(host.hosting());
    hev.link(LinkState::Hosting);
    let id = conversation(&host);

    let (client, cev) = front(dir.path(), 0);
    assert!(!client.hosting());
    cev.link(LinkState::Connected);
    // The welcome holds the list.
    cev.engine("the list", |e| match e {
        EngineEvent::Conversations(list) => list.iter().any(|m| m.id == id).then_some(()),
        _ => None,
    });
    assert_eq!(client.settings().connectors.len(), 1);

    client.open(id.clone());
    client.send(id.clone(), "Bonjour".into(), Vec::new());
    for seen in [&hev, &cev] {
        seen.engine("the message", user_logged(&id, "Bonjour"));
        seen.engine("a piece of the reply", |e| {
            matches!(e, EngineEvent::Delta { id: i, thought: false, .. } if *i == id).then_some(())
        });
        seen.engine("the reply", reply_logged(&id));
    }
    // A command that answers, through the host.
    let found = client.conversations().expect("an answer");
    assert!(found.iter().any(|m| m.id == id));
    let cold = client.create().expect("an unopened conversation");
    let live = client
        .debug_state()
        .expect("live counters through the host");
    assert_eq!(live.pid, std::process::id());
    let row = live
        .conversations
        .iter()
        .find(|c| c.id == id)
        .expect("the open memory");
    assert!(row.memory.count >= 2, "both messages were logged");
    assert!(
        !live.conversations.iter().any(|c| c.id == cold.id),
        "diagnosis opens no memory"
    );
    client.quit();
    host.quit();
}

/// A client and its host with nothing to say to each other stay linked: neither the host's wait
/// for a knock nor the client's for an answer stays on the socket that reads. Under Windows a
/// cloned socket keeps timeouts of its own, and every quiet terminal and phone was cut, its
/// screen emptied, every 2 s. Read from the sockets themselves: no wait for the time to pass.
#[test]
fn a_quiet_client_stays_linked_past_the_knock_waits() {
    let dir = tempfile::tempdir().unwrap();
    let (host, _hev) = front(dir.path(), 0);
    let id = conversation(&host);
    let (client, cev) = front(dir.path(), 0);
    cev.link(LinkState::Connected);
    // The host's side and the client's (of every try at linking): each reads with no wait left.
    let left = client.waits_left();
    assert!(
        left.len() >= 2 && left.iter().all(Option::is_none),
        "{left:?}"
    );
    // And the link answers, never made again.
    let found = client.conversations().expect("an answer");
    assert!(found.iter().any(|m| m.id == id));
    // Its catch-up aside: the end of what the welcome streamed, not a new link.
    let relinked = cev.0.try_iter().any(|e| {
        matches!(
            e,
            FrontEvent::Link(LinkState::Connected | LinkState::Hosting)
        )
    });
    assert!(!relinked, "the link was cut and made again");
    client.quit();
    host.quit();
}

#[test]
fn a_client_joining_mid_stream_gets_the_reply_so_far() {
    let dir = tempfile::tempdir().unwrap();
    let (host, hev) = front(dir.path(), 15);
    let id = conversation(&host);
    host.open(id.clone());
    host.send(id.clone(), "Bonjour".into(), Vec::new());
    let mut written = String::new();
    hev.engine("a few words", |e| match e {
        EngineEvent::Delta { id: i, text, .. } if *i == id => {
            written.push_str(text);
            (written.len() > 20).then_some(())
        }
        _ => None,
    });

    let (client, cev) = front(dir.path(), 15);
    cev.link(LinkState::Connected);
    cev.engine("the turn running", |e| {
        matches!(e, EngineEvent::Turn { id: i, state: TurnState::Running, .. } if *i == id)
            .then_some(())
    });
    // Its first piece is the reply from its start, not from the moment it joined.
    let first = cev.engine("the reply so far", |e| match e {
        EngineEvent::Delta { id: i, text, .. } if *i == id => Some(text.clone()),
        _ => None,
    });
    assert!(first.starts_with(&written), "{first:?} / {written:?}");
    // Then the end of what streamed at its welcome: from there it knows which turn ended while
    // its link was down.
    cev.link(LinkState::CaughtUp { same_run: false });
    client.quit();
    host.quit();
}

/// Waits on the window's own channel.
fn window_event<T>(
    rx: &mut UnboundedReceiver<EngineEvent>,
    mut f: impl FnMut(&EngineEvent) -> Option<T>,
) -> T {
    let end = Instant::now() + WAIT;
    loop {
        assert!(Instant::now() < end, "the window never got it");
        match rx.try_recv() {
            Ok(ev) => {
                if let Some(t) = f(&ev) {
                    return t;
                }
            }
            Err(_) => std::thread::sleep(Duration::from_millis(5)),
        }
    }
}

#[test]
fn a_window_starting_takes_over_from_a_terminal_host_with_a_turn_queued() {
    let dir = tempfile::tempdir().unwrap();
    let (terminal, tev) = front(dir.path(), 30);
    let id = conversation(&terminal);
    terminal.open(id.clone());
    terminal.send(id.clone(), "first".into(), Vec::new());
    tev.engine("the turn running", |e| {
        matches!(e, EngineEvent::Turn { id: i, state: TurnState::Running, .. } if *i == id)
            .then_some(())
    });
    terminal.send(id.clone(), "second".into(), Vec::new());
    tev.engine("the queue", |e| match e {
        EngineEvent::Conversations(list) => list
            .iter()
            .any(|m| m.id == id && m.queue.iter().any(|q| q.text == "second"))
            .then_some(()),
        _ => None,
    });

    // A window starts on the folder: the terminal lets it go.
    let Claim::Host(seat) = window_claim(dir.path()) else {
        panic!("the window must host");
    };
    let (engine, mut wrx) = Engine::start(options(dir.path(), 0)()).unwrap();
    let engine = Arc::new(engine);
    let _serving = seat.serve(engine.clone(), Who::Window, |_| {});
    // The queue the terminal left goes from the window's engine.
    window_event(&mut wrx, |e| user_logged(&id, "second")(e));
    // The terminal is the window's client now. As its screen does on a new link, it opens the
    // conversation there, and what was logged meanwhile loads.
    tev.link(LinkState::Connected);
    assert!(!terminal.hosting());
    terminal.open(id.clone());
    let count = tev.engine("opened", |e| match e {
        EngineEvent::Opened { id: i, count } if *i == id => Some(*count),
        _ => None,
    });
    terminal.load(id.clone(), 0, count);
    tev.engine("the queued message, loaded", |e| match e {
        EngineEvent::Messages { id: i, roots, .. } if *i == id => roots
            .iter()
            .any(|r| r.kind == Kind::User && r.text == "second")
            .then_some(()),
        _ => None,
    });
    // Its commands go to the window.
    terminal.set_draft(id.clone(), "from the terminal".into());
    window_event(&mut wrx, |e| {
        matches!(e, EngineEvent::Drafted { id: i, text } if *i == id && text == "from the terminal")
            .then_some(())
    });
    terminal.quit();
    engine.shutdown();
}

#[test]
fn the_host_quitting_hands_over_to_a_client() {
    let dir = tempfile::tempdir().unwrap();
    let (host, _hev) = front(dir.path(), 0);
    let id = conversation(&host);
    let (client, cev) = front(dir.path(), 0);
    cev.link(LinkState::Connected);

    host.quit();
    cev.link(LinkState::Hosting);
    assert!(client.hosting());
    client.open(id.clone());
    client.send(id.clone(), "still here".into(), Vec::new());
    cev.engine("the message", user_logged(&id, "still here"));
    cev.engine("the reply", reply_logged(&id));
    client.quit();
}

/// A host the user quits on purpose tells its clients so (a waiting command stops on it); one
/// that just goes does not.
#[test]
fn a_host_the_user_quits_says_so_to_its_clients() {
    let dir = tempfile::tempdir().unwrap();
    let (host, _hev) = front(dir.path(), 0);
    let (client, cev) = front(dir.path(), 0);
    cev.link(LinkState::Connected);
    host.quit_by_user();
    cev.link(LinkState::Hosting);
    assert!(client.host_quit_by_user());
    let (other, oev) = front(dir.path(), 0);
    oev.link(LinkState::Connected);
    client.quit();
    oev.link(LinkState::Hosting);
    assert!(!other.host_quit_by_user());
    other.quit();
}

#[test]
fn a_host_of_another_build_is_told_then_replaced_once_it_goes() {
    let dir = tempfile::tempdir().unwrap();
    let Claim::Host(mut seat) = claim(&data(dir.path()), Who::Terminal) else {
        panic!("the first claim hosts");
    };
    let listener = seat.listener.take().expect("a port");
    std::thread::spawn(move || {
        for stream in listener.incoming().take(2) {
            let Ok(mut stream) = stream else { continue };
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let _: Option<Knock> = wire::recv(&mut reader, wire::KNOCK_MAX).ok().flatten();
            let other = Answer::OtherBuild {
                build: "9.9.9+other".into(),
            };
            let _ = wire::send(&mut stream, &other);
        }
    });
    let (client, cev) = front(dir.path(), 0);
    let theirs = cev.wait("told", |e| match e {
        FrontEvent::Link(LinkState::OtherBuild { theirs }) => Some(theirs.clone()),
        _ => None,
    });
    assert_eq!(theirs, "9.9.9+other");
    assert!(!client.hosting());
    // That host goes: this one takes its place.
    drop(seat);
    cev.link(LinkState::Hosting);
    assert!(client.hosting());
    client.quit();
}

#[test]
fn a_front_end_that_joins_sees_the_agents_list_until_the_turn_ends() {
    use alpaa_core::{Todo, TodoState};
    let mut mirror = hub::Mirror::default();
    mirror.see(&EngineEvent::Todos {
        id: "c1".into(),
        todos: vec![Todo {
            text: "Fix".into(),
            state: TodoState::Doing,
            doing: None,
        }],
    });
    let told = mirror.catch_up();
    assert!(
        matches!(&told[..], [EngineEvent::Todos { todos, .. }] if todos.len() == 1),
        "{told:?}"
    );
    mirror.see(&EngineEvent::Turn {
        id: "c1".into(),
        state: crate::TurnState::Idle,
        began: None,
    });
    assert!(mirror.catch_up().is_empty(), "the list is the turn's");
}

/// One that joins sees the subagents that run (across turns: one in the background outlives its
/// turn), and no longer one that ended.
#[test]
fn a_front_end_that_joins_sees_the_subagents_that_run() {
    let mut mirror = hub::Mirror::default();
    let agent = |call: &str, ended: Option<i64>| EngineEvent::CliAgent {
        id: "c1".into(),
        agent: crate::cli_agents::CliAgent {
            call: call.into(),
            what: "Run the tests".into(),
            kind: String::new(),
            started: 1,
            ended,
            ok: ended.is_some(),
            background: true,
            cli: "Codex".into(),
            traffic: Vec::new(),
        },
    };
    mirror.see(&agent("a1", None));
    mirror.see(&agent("a2", None));
    mirror.see(&EngineEvent::Turn {
        id: "c1".into(),
        state: crate::TurnState::Idle,
        began: None,
    });
    mirror.see(&agent("a1", Some(2)));
    let told = mirror.catch_up();
    assert!(
        matches!(&told[..], [EngineEvent::CliAgent { agent, .. }] if agent.call == "a2"),
        "{told:?}"
    );
    mirror.see(&agent("a2", Some(3)));
    assert!(mirror.catch_up().is_empty());
}

#[test]
fn a_front_end_that_joins_sees_the_approvals_waiting() {
    use alpaa_core::{Approval, Decision, Need};
    let approval = |id: &str| Approval {
        id: id.into(),
        need: Need::Command,
        tool: "Bash".into(),
        what: "echo hi".into(),
        why: None,
        input: serde_json::Value::Null,
        covers: Default::default(),
    };
    let mut mirror = hub::Mirror::default();
    for id in ["p1", "p2"] {
        mirror.see(&EngineEvent::Approval {
            id: "c1".into(),
            approval: approval(id),
        });
    }
    mirror.see(&EngineEvent::Approved {
        id: "c1".into(),
        approval: "p1".into(),
        decision: Some(Decision::Allow),
    });
    let waiting: Vec<String> = mirror
        .catch_up()
        .into_iter()
        .filter_map(|e| match e {
            EngineEvent::Approval { approval, .. } => Some(approval.id),
            _ => None,
        })
        .collect();
    assert_eq!(
        waiting,
        ["p2"],
        "the one still waiting, answerable from the new front end"
    );
    mirror.see(&EngineEvent::Approved {
        id: "c1".into(),
        approval: "p2".into(),
        decision: None,
    });
    assert!(mirror.catch_up().is_empty(), "nothing left to show");
}
