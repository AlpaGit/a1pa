//! What can't happen: a stranger without the folder's token driving the engine, two engines on
//! one folder, a slow client or a frozen host growing memory or freezing a screen, a line without
//! end, a page meant for one front end reaching another, a key sent to a client.

use std::time::Duration;

use alpaa_core::Pick;

use super::raw::{Raw, deaf_host, flood, instance};
use super::*;
use crate::conversations::Parent;
use crate::host::wire::{Call, KNOCK_MAX};

/// A knock without the folder's token gets nothing at all, not even the build: what it asks
/// never runs. The folder's own front ends get in, and never get an API key.
#[test]
fn only_a_knock_bearing_the_folders_token_is_answered() {
    let dir = tempfile::tempdir().unwrap();
    let data = data(dir.path());
    let (host, _hev) = front(dir.path(), 0);
    let id = conversation(&host);
    let mut key = demo::connector();
    key.id = "perso".into();
    key.key = Some("sk-SECRET-0123".into());
    host.add_connector(key);
    let (_, token) = instance(&data);
    assert_eq!(token.len(), 32);
    for bad in ["", "0123456789abcdef0123456789abcdef"] {
        let mut raw = Raw::knock(&data, bad, 1);
        raw.send(&Call {
            n: 1,
            again: None,
            command: Command::rename {
                id: id.clone(),
                title: "renamed by a stranger".into(),
            },
        });
        assert_eq!(raw.line(), None, "nothing said to a stranger");
    }
    let title = host
        .conversations()
        .unwrap()
        .into_iter()
        .find(|m| m.id == id)
        .map(|m| m.title);
    assert_eq!(title.as_deref(), Some(""));

    let mut raw = Raw::knock(&data, &token, 1);
    let welcome = raw.line().expect("welcomed");
    assert!(welcome.contains("Welcome") && !welcome.contains("sk-SECRET"));
    let connectors = raw.until("the connectors", |l| l.contains("Connectors"));
    assert!(connectors.contains("perso") && !connectors.contains("sk-SECRET"));
    host.quit();
}

/// Two windows start together while a terminal hosts: one hosts, the other is shown. Never a
/// window with an engine of its own and no lock.
#[test]
fn two_windows_racing_for_a_terminals_folder_never_run_two_engines() {
    let dir = tempfile::tempdir().unwrap();
    let (t, _tev) = front(dir.path(), 0);
    assert!(t.hosting());
    let (tx, rx) = mpsc::channel();
    // Each window's thread, and what tells the one that hosts to let the folder go.
    let mut windows = Vec::new();
    for _ in 0..2 {
        let (tx, dir) = (tx.clone(), dir.path().to_path_buf());
        let (end, ended) = mpsc::channel::<()>();
        let thread = std::thread::spawn(move || match claim(&data(&dir), Who::Window) {
            Claim::Host(seat) => {
                let (engine, _rx) = Engine::start(options(&dir, 1)()).unwrap();
                let engine = Arc::new(engine);
                let serving = seat.serve(engine.clone(), Who::Window, |_| {});
                let _ = tx.send("host");
                // Hosts while the other window claims, until the test has both answers.
                let _ = ended.recv_timeout(Duration::from_secs(40));
                drop(serving);
                engine.shutdown();
            }
            Claim::Shown => {
                let _ = tx.send("shown");
            }
            Claim::Client => {
                let _ = tx.send("client");
            }
            Claim::Moved => {
                let _ = tx.send("moved");
            }
            Claim::Alone => {
                let _ = tx.send("alone");
            }
        });
        windows.push((thread, end));
    }
    let mut got: Vec<&str> = (0..2)
        .map(|_| rx.recv_timeout(Duration::from_secs(40)).expect("a claim"))
        .collect();
    got.sort();
    t.quit();
    // The hosting window lets go and ends before the folder goes: its index closed with it.
    for (thread, end) in windows {
        drop(end);
        thread.join().expect("the window's thread");
    }
    assert_eq!(got, ["host", "shown"]);
}

/// A client that reads nothing (suspended) while the engine says a lot is let go: the host's
/// memory does not grow with it. It joins again with the engine's state.
#[test]
fn a_client_that_falls_behind_is_let_go() {
    let dir = tempfile::tempdir().unwrap();
    let data = data(dir.path());
    let (host, _hev) = front(dir.path(), 0);
    let id = conversation(&host);
    let (_, token) = instance(&data);
    let mut raw = Raw::knock(&data, &token, 77);
    assert!(raw.line().is_some_and(|l| l.contains("Welcome")));
    for k in 0..400 {
        host.set_draft(id.clone(), format!("{}{k}", "x".repeat(50_000)));
    }
    assert!(raw.closed_within(Duration::from_secs(20)), "still served");
    host.quit();
}

/// A line that never ends closes its connection instead of filling the host's memory.
#[test]
fn a_line_without_end_closes_its_connection() {
    let dir = tempfile::tempdir().unwrap();
    let data = data(dir.path());
    let (host, _hev) = front(dir.path(), 0);
    let (_, token) = instance(&data);
    let mut raw = Raw::knock(&data, &token, 78);
    flood(&mut raw.s, 2 * wire::LINE_MAX);
    assert!(
        raw.closed_within(Duration::from_secs(20)),
        "still reading it"
    );
    // Before the token is checked, a knock is short too.
    let mut stranger = Raw::knock(&data, "", 79);
    flood(&mut stranger.s, 2 * KNOCK_MAX);
    assert!(stranger.closed_within(Duration::from_secs(5)));
    host.quit();
}

/// A host that stops reading never freezes the terminal: its commands go at once, the link is
/// left, and quitting is immediate.
#[test]
fn a_frozen_host_never_blocks_the_terminal() {
    let dir = tempfile::tempdir().unwrap();
    let held = deaf_host(&data(dir.path()));
    let (t, tev) = front(dir.path(), 0);
    tev.link(LinkState::Connected);
    let start = Instant::now();
    let long = "x".repeat(1000);
    // Past the lines a client queues before it counts its host as frozen (`QUEUED`, 4096).
    for _ in 0..5_000 {
        t.stop(long.clone());
    }
    let _ = t.settings();
    assert!(
        start.elapsed() < Duration::from_secs(10),
        "{:?}",
        start.elapsed()
    );
    let quit = Instant::now();
    t.quit();
    assert!(quit.elapsed() < Duration::from_secs(3));
    drop(held);
}

/// What a client opens and loads goes to it alone: the host's own front end never holds pages
/// it did not ask for (AGENTS.md §8).
#[test]
fn a_page_goes_only_to_the_front_end_that_asked() {
    let dir = tempfile::tempdir().unwrap();
    let (a, aev) = front(dir.path(), 0);
    let id = conversation(&a);
    a.open(id.clone());
    a.send(id.clone(), "hello".into(), Vec::new());
    aev.engine("the reply", reply_logged(&id));
    let (b, bev) = front(dir.path(), 0);
    bev.link(LinkState::Connected);
    while aev.0.try_recv().is_ok() {}
    b.open(id.clone());
    bev.engine("opened", |e| {
        matches!(e, EngineEvent::Opened { id: i, .. } if *i == id).then_some(())
    });
    b.load(id.clone(), 0, 2);
    bev.engine("its page", |e| {
        matches!(e, EngineEvent::Messages { id: i, .. } if *i == id).then_some(())
    });
    std::thread::sleep(Duration::from_millis(300));
    while let Ok(ev) = aev.0.try_recv() {
        if let FrontEvent::Engine(ev) = ev {
            assert!(
                !matches!(
                    *ev,
                    EngineEvent::Opened { .. } | EngineEvent::Messages { .. }
                ),
                "{ev:?}"
            );
        }
    }
    b.quit();
    a.quit();
}

/// A conversation that can't be opened (its branch's parent is gone) tells the one who asked,
/// so what waited on its opening is void there.
#[test]
fn a_conversation_that_cannot_open_is_told_to_who_asked() {
    let dir = tempfile::tempdir().unwrap();
    let (host, _hev) = front(dir.path(), 0);
    let engine = host.engine().expect("hosting");
    let orphan = engine.inner.convs.lock().create(
        None,
        Some(Parent {
            id: "gone".into(),
            at: 0,
        }),
        String::new(),
        Vec::new(),
    );
    let (b, bev) = front(dir.path(), 0);
    bev.link(LinkState::Connected);
    b.open(orphan.id.clone());
    bev.engine("unopened", |e| {
        matches!(e, EngineEvent::Unopened { id } if *id == orphan.id).then_some(())
    });
    b.quit();
    host.quit();
}

/// A client knows the settings as they change, without asking: told of the list that shows a
/// new pick, it already holds the settings that pick went into (the model of new
/// conversations), never older ones until some later event. The settings hold it already the
/// instant that list is told, so a host that reads them for its clients at once still sends
/// the new ones, however its threads run.
#[test]
fn a_client_follows_the_settings_without_asking() {
    let dir = tempfile::tempdir().unwrap();
    let (host, _hev) = front(dir.path(), 0);
    let id = conversation(&host);
    let (b, bev) = front(dir.path(), 0);
    bev.link(LinkState::Connected);
    let picked = Pick {
        connector: "demo".into(),
        model: demo::LIMITED.into(),
        effort: None,
        speed: None,
    };
    // The settings as they stand when the list that shows the pick is told: what the host's
    // clients get if it reads them before the caller goes on. Weak: the tap lives in the engine.
    let engine = host.engine().expect("hosting");
    let (inner, (told, at_list)) = (Arc::downgrade(&engine.inner), mpsc::channel());
    let (want_id, want) = (id.clone(), picked.clone());
    engine.inner.events.tap(Box::new(move |ev, _| {
        let Some(list) = ev.metas() else {
            return true;
        };
        let shown = list
            .iter()
            .any(|m| m.id == want_id && m.pick.as_ref() == Some(&want));
        if shown && let Some(inner) = inner.upgrade() {
            let _ = told.send(inner.config.read().default_pick.clone());
        }
        !shown
    }));
    host.set_pick(id.clone(), picked.clone());
    assert_eq!(
        at_list.recv_timeout(WAIT).expect("the list told"),
        Some(picked.clone()),
        "the settings written before the list is told"
    );
    bev.engine("the pick in the list", |e| {
        e.metas()?
            .iter()
            .any(|m| m.id == id && m.pick.as_ref() == Some(&picked))
            .then_some(())
    });
    assert_eq!(
        b.settings().default_pick,
        Some(picked),
        "the settings came with the list"
    );
    b.quit();
    host.quit();
}

/// Settings changed twice in a row by one client reach another as they end: the last one,
/// however close the two.
#[test]
fn a_client_follows_quick_settings_changes() {
    use crate::config::TuiTheme;
    let dir = tempfile::tempdir().unwrap();
    let (host, _hev) = front(dir.path(), 0);
    let (a, aev) = front(dir.path(), 0);
    aev.link(LinkState::Connected);
    let (b, bev) = front(dir.path(), 0);
    bev.link(LinkState::Connected);
    a.set_tui_theme(TuiTheme::Terminal);
    a.set_tui_theme(TuiTheme::A1pa);
    a.set_tui_theme(TuiTheme::Terminal);
    let start = Instant::now();
    while b.settings().tui.theme != TuiTheme::Terminal
        || host.settings().tui.theme != TuiTheme::Terminal
    {
        assert!(start.elapsed() < WAIT, "the settings never followed");
        std::thread::sleep(Duration::from_millis(10));
    }
    // And they stay so: no change of the middle arrives after the last.
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(b.settings().tui.theme, TuiTheme::Terminal);
    assert_eq!(a.settings().tui.theme, TuiTheme::Terminal);
    a.quit();
    b.quit();
    host.quit();
}

/// An approval belongs to its call: a turn over, none is shown to a front end that joins, even
/// if no answer was told (a stop, a takeover).
#[test]
fn approvals_end_with_their_turn_for_one_that_joins() {
    let mut mirror = hub::Mirror::default();
    mirror.see(&EngineEvent::Approval {
        id: "c1".into(),
        approval: alpaa_core::Approval {
            id: "p1".into(),
            need: alpaa_core::Need::Command,
            tool: "Bash".into(),
            what: "echo hi".into(),
            why: None,
            input: serde_json::Value::Null,
            covers: Default::default(),
        },
    });
    mirror.see(&EngineEvent::Turn {
        id: "c1".into(),
        state: TurnState::Idle,
        began: None,
    });
    assert!(mirror.catch_up().is_empty());
}
