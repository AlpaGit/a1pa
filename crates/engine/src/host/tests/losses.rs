//! Nothing is lost when the host changes or can't be reached (AGENTS.md §3): a message and a
//! draft no host took, a text typed in the front end that leaves, a message waiting for a usage
//! limit, a message being logged at the handover, a message asked twice.

use std::time::Duration;

use alpaa_core::{Kind, Pick};

use super::raw::{Raw, instance, other_build};
use super::*;
use crate::host::wire::{Call, Out};

fn pick(model: &str) -> Pick {
    Pick {
        connector: "demo".into(),
        model: model.into(),
        effort: None,
        speed: None,
    }
}

fn draft_of(front: &Front, id: &str) -> String {
    front
        .conversations()
        .expect("an answer")
        .into_iter()
        .find(|m| m.id == id)
        .map(|m| m.draft)
        .unwrap_or_default()
}

/// Another build holds the folder: a terminal sends a message and types a draft, then quits.
/// Both wait on disk; the next host takes them in.
#[test]
fn what_no_host_took_is_taken_in_by_the_next_one() {
    let dir = tempfile::tempdir().unwrap();
    let data = data(dir.path());
    let id = {
        let (a, _aev) = front(dir.path(), 0);
        let id = conversation(&a);
        a.quit();
        id
    };
    let other = other_build(&data);
    let (t, tev) = front(dir.path(), 0);
    tev.wait("told", |e| {
        matches!(e, FrontEvent::Link(LinkState::OtherBuild { .. })).then_some(())
    });
    // Asked at once, never waited on: no host can make it now, the screen shows it all the same.
    let made = t.create().expect("shown at once");
    t.send(id.clone(), "an important message".into(), Vec::new());
    t.set_draft(id.clone(), "a draft typed meanwhile".into());
    t.quit();
    assert!(data.join("outbox").read_dir().unwrap().next().is_some());
    drop(other);

    let (c, cev) = front(dir.path(), 0);
    assert!(c.hosting());
    cev.engine(
        "the message, logged",
        user_logged(&id, "an important message"),
    );
    let start = Instant::now();
    while data.join("outbox").read_dir().unwrap().count() > 0 {
        assert!(start.elapsed() < WAIT, "the outbox was never taken in");
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(draft_of(&c, &id), "a draft typed meanwhile");
    assert!(c.conversations().unwrap().iter().any(|m| m.id == made.id));
    c.quit();
}

/// The host quits while each front end typed a line of its own: the one that takes its place
/// keeps both, as when the host does not change.
#[test]
fn a_host_change_keeps_the_text_typed_in_the_front_end_that_leaves() {
    let dir = tempfile::tempdir().unwrap();
    let (a, _aev) = front(dir.path(), 0);
    let id = conversation(&a);
    a.open(id.clone());
    a.set_draft(id.clone(), "A".into());
    let (b, bev) = front(dir.path(), 0);
    bev.link(LinkState::Connected);
    b.open(id.clone());
    let _ = b.conversations();
    a.set_draft(id.clone(), "A\nC typed in A".into());
    a.quit();
    bev.link(LinkState::Hosting);
    b.open(id.clone());
    b.set_draft(id.clone(), "A\nB typed in B".into());
    assert_eq!(draft_of(&b, &id), "C typed in A\n\nA\nB typed in B");
    b.quit();
}

/// A message waits for a usage limit's end; a window takes over. Its engine waits in the same
/// way, and another model picked answers it, as it would have before the takeover.
#[test]
fn a_message_waiting_for_a_limit_survives_a_takeover() {
    let dir = tempfile::tempdir().unwrap();
    let (t, tev) = front(dir.path(), 0);
    t.add_connector(demo::connector());
    let id = t.create().expect("a conversation").id;
    t.set_pick(id.clone(), pick(demo::LIMITED));
    t.open(id.clone());
    t.send(id.clone(), "please answer me".into(), Vec::new());
    let waits = |e: &EngineEvent| {
        matches!(
            e,
            EngineEvent::Turn {
                state: TurnState::Waiting { limit: true, .. },
                ..
            }
        )
        .then_some(())
    };
    tev.engine("waiting at the limit", waits);

    let Claim::Host(seat) = window_claim(dir.path()) else {
        panic!("the window must host");
    };
    let (engine, mut wrx) = Engine::start(options(dir.path(), 0)()).unwrap();
    let engine = Arc::new(engine);
    let _serving = seat.serve(engine.clone(), Who::Window, |_| {});
    window_event(&mut wrx, waits);
    engine.set_pick(&id, pick(demo::MODEL));
    window_event(&mut wrx, reply_logged(&id));
    let draft = engine
        .conversations()
        .into_iter()
        .find(|m| m.id == id)
        .map(|m| m.draft);
    assert_eq!(
        draft.as_deref(),
        Some(""),
        "not given back as if never sent"
    );
    t.quit();
    engine.shutdown();
}

/// A message sent just as the engine lets the folder go is in the next engine's log once.
#[test]
fn a_message_being_logged_at_a_handover_is_logged_once() {
    let dir = tempfile::tempdir().unwrap();
    let (a, _arx) = Engine::start(options(dir.path(), 0)()).unwrap();
    a.add_connector(demo::connector());
    let id = a.create().id;
    a.send(&id, "posted just before".into());
    a.hand_over();
    drop(a);
    let (b, mut brx) = Engine::start(options(dir.path(), 0)()).unwrap();
    let start = Instant::now();
    let logged = loop {
        assert!(start.elapsed() < WAIT, "never logged");
        b.open(&id);
        let count = window_event(&mut brx, |e| match e {
            EngineEvent::Opened { id: i, count } if *i == id => Some(*count),
            _ => None,
        });
        b.load(&id, 0, count);
        let users = window_event(&mut brx, |e| match e {
            EngineEvent::Messages { id: i, roots, .. } if *i == id => Some(
                roots
                    .iter()
                    .filter(|r| r.kind == Kind::User && r.text == "posted just before")
                    .count(),
            ),
            _ => None,
        });
        if users > 0 {
            break users;
        }
        std::thread::sleep(Duration::from_millis(50));
    };
    assert_eq!(logged, 1);
    b.shutdown();
}

/// The same call reaches the host twice (its answer lost with a link that broke): the message
/// is logged once.
#[test]
fn a_message_asked_twice_is_logged_once() {
    let dir = tempfile::tempdir().unwrap();
    let data = data(dir.path());
    let (host, hev) = front(dir.path(), 0);
    let id = conversation(&host);
    host.open(id.clone());
    let (_, token) = instance(&data);
    for _ in 0..2 {
        let mut raw = Raw::knock(&data, &token, 4242);
        raw.send(&Call {
            n: 1,
            again: None,
            command: Command::send {
                id: id.clone(),
                text: "once".into(),
                files: Vec::new(),
            },
        });
        raw.until("the answer to call 1", |line| {
            matches!(serde_json::from_str(line), Ok(Out::Reply { n: 1, .. }))
        });
    }
    hev.engine("the reply", reply_logged(&id));
    // A second message would have been logged by now.
    std::thread::sleep(Duration::from_millis(500));
    host.open(id.clone());
    let count = hev.engine("opened", |e| match e {
        EngineEvent::Opened { id: i, count } if *i == id => Some(*count),
        _ => None,
    });
    assert_eq!(count, 2, "one message, one reply");
    host.quit();
}

/// The texts of the user's messages `front` (hosting) has in `id`, as its engine logged them.
fn user_texts(front: &Front, seen: &Seen, id: &str) -> Vec<String> {
    front.open(id.to_string());
    let count = seen.engine("opened", |e| match e {
        EngineEvent::Opened { id: i, count } if *i == id => Some(*count),
        _ => None,
    });
    front.load(id.to_string(), 0, count);
    seen.engine("the page", |e| match e {
        EngineEvent::Messages { id: i, roots, .. } if *i == id => Some(
            roots
                .iter()
                .filter(|r| r.kind == Kind::User)
                .map(|r| r.text.clone())
                .collect(),
        ),
        _ => None,
    })
}

/// A host takes in a terminal's outbox and lets the folder go meanwhile: what it did not run
/// stays on disk, and the next host runs it. Every message once, none lost.
#[test]
fn an_outbox_taken_in_while_the_host_lets_go_loses_nothing() {
    use crate::host::outbox::Entry;
    let dir = tempfile::tempdir().unwrap();
    let data = data(dir.path());
    let id = {
        let (a, _aev) = front(dir.path(), 0);
        let id = conversation(&a);
        a.quit();
        id
    };
    const N: u64 = 300;
    let entries: Vec<Entry> = (1..=N)
        .map(|k| {
            let text = format!("m{k}");
            (
                (77, k),
                Command::send {
                    id: id.clone(),
                    text,
                    files: Vec::new(),
                },
            )
        })
        .collect();
    std::fs::create_dir_all(data.join("outbox")).unwrap();
    let file = data.join("outbox").join("000000000000004d.json");
    std::fs::write(&file, serde_json::to_vec(&entries).unwrap()).unwrap();
    // A host that lets the folder go as soon as it took it: in the middle of taking it in.
    let (b, _bev) = front(dir.path(), 0);
    b.quit();
    let (c, cev) = front(dir.path(), 0);
    assert!(c.hosting());
    let start = Instant::now();
    let texts = loop {
        assert!(start.elapsed() < WAIT * 3, "never all logged");
        let texts = user_texts(&c, &cev, &id);
        if texts.len() as u64 >= N && !file.exists() {
            break texts;
        }
        std::thread::sleep(Duration::from_millis(100));
    };
    let mut sorted = texts.clone();
    sorted.sort();
    sorted.dedup();
    assert_eq!(sorted.len(), texts.len(), "none twice");
    assert_eq!(texts.len() as u64, N, "none lost");
    c.quit();
}

/// A client acts on a queued message by the host's own id for it: taken back, it is that one.
#[test]
fn a_client_takes_back_a_queued_message_by_the_hosts_id() {
    let dir = tempfile::tempdir().unwrap();
    let (host, hev) = front(dir.path(), 40);
    let id = conversation(&host);
    host.open(id.clone());
    host.send(id.clone(), "first".into(), Vec::new());
    hev.engine("the turn", |e| {
        matches!(
            e,
            EngineEvent::Turn {
                state: TurnState::Running,
                ..
            }
        )
        .then_some(())
    });
    host.send(id.clone(), "second".into(), Vec::new());
    host.send(id.clone(), "third".into(), Vec::new());
    let engine = host.engine().expect("hosting");
    let queue = |list: Vec<crate::conversations::Meta>| {
        list.into_iter()
            .find(|m| m.id == id)
            .map(|m| m.queue)
            .unwrap_or_default()
    };
    let theirs = queue(engine.conversations());
    assert_eq!(theirs.len(), 2);
    let (client, cev) = front(dir.path(), 40);
    cev.link(LinkState::Connected);
    let mine = queue(client.known_conversations());
    assert_eq!(mine, theirs, "the same ids on both sides");
    let (tx, rx) = mpsc::channel();
    client.unqueue_then(id.clone(), theirs[1].id, move |text| {
        let _ = tx.send(text);
    });
    let back = rx.recv_timeout(WAIT).expect("an answer");
    assert_eq!(back.map(|o| o.text).as_deref(), Some("third"));
    client.quit();
    host.quit();
}

/// A host took messages' calls and went before answering (a crash): its front end sends the calls
/// again to the next host, which never saw them. A message the host that went logged (its
/// receipt names its call) or queued runs once; a call in the same words that never reached it
/// runs too, and so does the user's own message in the same words, a call of its own: a message
/// is found by the call that sent it, never by its words (the code the review found took two
/// alike for one).
#[test]
fn a_message_sent_again_after_its_host_went_is_logged_once() {
    use super::super::commands::{At, Command};
    use crate::conversations::{Out, Queued, Sending};
    let dir = tempfile::tempdir().unwrap();
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap();
    let start = || {
        Engine::start_on(
            rt.handle().clone(),
            Options {
                paths: Paths::in_dir(dir.path()),
                // No model: a message is logged, and its turn has nothing to wait for.
                factory: Arc::new(|_, _| None),
                pricer: Arc::new(|_, _| 0),
            },
        )
    };
    let send = |engine: &Engine, id: &str, text: &str, n: u64, again: Option<i64>| {
        Command::send {
            id: id.into(),
            text: text.into(),
            files: Vec::new(),
        }
        .run(&At {
            engine,
            writer: 7,
            again,
            from: Some((7, n)),
            conn: 0,
        });
    };
    // The user's messages, a long one's pages joined.
    let users = |engine: &Engine, id: &str| -> Vec<String> {
        let chat = engine.inner.chats.lock().get(id).cloned();
        let mut out = Vec::new();
        let mut open = String::new();
        for r in chat
            .iter()
            .flat_map(|c| (0..c.mem.count()).filter_map(|i| c.mem.message(i)))
        {
            if r.kind != Kind::User {
                continue;
            }
            open.push_str(&r.text);
            if !r.more {
                out.push(std::mem::take(&mut open));
            }
        }
        out
    };
    let until = |engine: &Engine, id: &str, want: &[&str]| {
        let start = Instant::now();
        while users(engine, id) != want {
            assert!(start.elapsed() < WAIT, "{:?}", users(engine, id));
            std::thread::sleep(Duration::from_millis(10));
        }
    };
    let since = crate::conversations::now_ms();
    let (first, _events) = start();
    let id = first.create().id;
    send(&first, &id, "hello", 1, None);
    until(&first, &id, &["hello"]);
    // Its own receipt gone once the journal flushed: else it would take the one put below for
    // its own, under a slow machine.
    let began = Instant::now();
    while first
        .inner
        .convs
        .lock()
        .get(&id)
        .is_some_and(|m| !m.sending.is_empty())
    {
        assert!(began.elapsed() < WAIT, "the receipt never went");
        std::thread::sleep(Duration::from_millis(10));
    }
    // Gone before its answers went out: call 1 logged, its receipt still on disk (it goes once
    // the journal is flushed); call 2 queued behind a turn; call 3, in the same words, never
    // reached it. What it knew of its calls goes with it, and its files are free, as a crashed
    // process leaves them.
    first.inner.convs.lock().update(&id, |m| {
        m.sending = vec![Sending {
            at: Some(0),
            out: Out::text("hello".into()),
            from: Some((7, 1)),
            returned: false,
            taken: false,
        }];
        m.queue
            .push(Queued::sent_by(Out::text("ok".into()), Some((7, 2))));
    });
    first.hand_over();
    drop(first);
    let (next, _events) = start();
    send(&next, &id, "hello", 1, Some(since));
    send(&next, &id, "ok", 2, Some(since));
    send(&next, &id, "ok", 3, Some(since));
    send(&next, &id, "hello", 4, None);
    until(&next, &id, &["hello", "ok", "ok", "hello"]);
    // Asked again once more, later, every one of them is known by its call: none runs again.
    for n in 1..=4 {
        assert!(next.inner.reached(&id, (7, n)), "call {n}");
    }
    next.shutdown();
}

/// An edit, a fresh start, a fork and an account added, each asked again of the next host after its host
/// went before answering: each takes effect once. The branch or the conversation the first made
/// is the one answered, the account it added is not added twice (failed on the code the review
/// found: a second branch, a second account).
#[test]
fn an_edit_an_account_or_a_fresh_start_sent_again_takes_effect_once() {
    use super::super::commands::{At, Command};
    let dir = tempfile::tempdir().unwrap();
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap();
    let (engine, _events) = Engine::start_on(
        rt.handle().clone(),
        Options {
            paths: Paths::in_dir(dir.path()),
            factory: Arc::new(|_, _| None),
            pricer: Arc::new(|_, _| 0),
        },
    );
    // A scenario's machine: no login opens anything.
    engine.pretend(crate::demo::machine::Machine::parse(""));
    let since = crate::conversations::now_ms();
    let run = |command: Command, n: u64, again: Option<i64>| {
        command.run(&At {
            engine: &engine,
            writer: 7,
            again,
            from: Some((7, n)),
            conn: 0,
        })
    };
    let id = engine.create().id;
    engine.send(&id, "a question".into());
    let start = Instant::now();
    while engine
        .inner
        .chats
        .lock()
        .get(&id)
        .is_none_or(|c| c.mem.count() == 0)
    {
        assert!(start.elapsed() < WAIT, "never logged");
        std::thread::sleep(Duration::from_millis(5));
    }
    let edit = || Command::branch {
        id: id.clone(),
        at: 0,
        text: Some("a better question".into()),
    };
    let first = run(edit(), 1, None);
    let again = run(edit(), 1, Some(since));
    assert!(first["id"].is_string(), "{first}");
    assert_eq!(first["id"], again["id"], "the same branch answered");
    let branches = engine
        .inner
        .convs
        .lock()
        .list()
        .into_iter()
        .filter(|m| m.parent.as_ref().is_some_and(|p| p.id == id))
        .count();
    assert_eq!(branches, 1);
    // A fresh start sent again: the conversation it made is the one answered.
    let fresh = || Command::fresh_start {
        id: id.clone(),
        brief: "Key points.".into(),
    };
    let first = run(fresh(), 3, None);
    let again = run(fresh(), 3, Some(since));
    assert!(first["id"].is_string(), "{first}");
    assert_eq!(first["id"], again["id"], "the same fresh start answered");
    // A Python continuation reconnected after delivery also answers its existing branch.
    let python = || Command::continue_with_python {
        id: id.clone(),
        python_only: true,
    };
    // A fork sent again: the conversation it made is the one answered.
    let fork = || Command::fork {
        id: id.clone(),
        through: None,
    };
    let first_fork = run(fork(), 5, None);
    let again_fork = run(fork(), 5, Some(since));
    assert!(first_fork["id"].is_string(), "{first_fork}");
    assert_eq!(first_fork["id"], again_fork["id"], "the same fork answered");
    let first_python = run(python(), 4, None);
    let again_python = run(python(), 4, Some(since));
    assert_eq!(first_python["python_only"], true);
    assert_eq!(
        first_python["id"], again_python["id"],
        "the same Python branch answered"
    );
    let carried = engine
        .inner
        .convs
        .lock()
        .list()
        .into_iter()
        .filter(|m| m.carries_on.as_deref() == Some(id.as_str()))
        .count();
    assert_eq!(carried, 1);
    let add = || Command::add_account {
        kind: crate::config::ConnectorKind::AnthropicAccount,
        name: "Claude".into(),
    };
    run(add(), 2, None);
    run(add(), 2, Some(since));
    assert_eq!(engine.config().connectors.len(), 1, "one account");
    engine.shutdown();
}

/// A message from an agent outside a1pa taken in twice under the same call (sent again to a new
/// host, or found in an outbox the host had already answered) is logged once; one to a
/// conversation in the trash is dropped.
#[test]
fn a_message_from_outside_taken_in_twice_is_logged_once() {
    use super::super::commands::{At, Command};
    let dir = tempfile::tempdir().unwrap();
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap();
    let (engine, _events) = Engine::start_on(
        rt.handle().clone(),
        Options {
            paths: Paths::in_dir(dir.path()),
            // No model: a message is logged, and its turn has nothing to wait for.
            factory: Arc::new(|_, _| None),
            pricer: Arc::new(|_, _| 0),
        },
    );
    let send = |id: &str, text: &str, n: u64| {
        Command::send_outside {
            id: id.into(),
            text: text.into(),
        }
        .run(&At {
            engine: &engine,
            writer: 7,
            again: None,
            from: Some((7, n)),
            conn: 0,
        });
    };
    let users = |id: &str| -> Vec<String> {
        let chat = engine.inner.chats.lock().get(id).cloned();
        chat.iter()
            .flat_map(|c| (0..c.mem.count()).filter_map(|i| c.mem.message(i)))
            .filter(|r| r.kind == Kind::User)
            .map(|r| r.text)
            .collect()
    };
    let id = engine.create().id;
    let gone = engine.create().id;
    engine.trash(&gone);
    send(&id, "hello", 1);
    send(&id, "hello", 1);
    send(&gone, "lost", 2);
    send(&id, "after", 3);
    let start = Instant::now();
    while users(&id) != ["hello", "after"] {
        assert!(start.elapsed() < WAIT, "{:?}", users(&id));
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(users(&gone).is_empty());
}
