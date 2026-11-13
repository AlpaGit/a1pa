//! The terminal as a client of its data folder's engine, with real engines over loopback (the
//! demo connector, no network): another front end hosts the engine (as the window does), the
//! terminal connects, and a conversation open in both moves live in both.

use std::sync::Arc;
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

use alpaa_engine::config::Paths;
use alpaa_engine::host::{Front, FrontEvent};
use alpaa_engine::{EngineEvent, Options, demo};
use alpaa_tui::app::App;
use alpaa_tui::items::Item;
use alpaa_tui::port::{FrontPort, Msg};
use crossterm::event::{Event, KeyCode, KeyEvent, KeyModifiers};
use ratatui::Terminal;
use ratatui::backend::TestBackend;

fn options(dir: &std::path::Path) -> impl Fn() -> Options + Send + Sync + 'static {
    let dir = dir.to_path_buf();
    move || Options {
        paths: Paths::in_dir(&dir),
        factory: demo::factory(Duration::ZERO, None),
        pricer: Arc::new(|_: &alpaa_core::Pick, _: &alpaa_core::Usage| 0),
        features: Default::default(),
    }
}

/// Feeds the app what comes (and its timers, on a clock `ahead` of the real one) until `done`,
/// 20 s at most.
fn drive(
    app: &mut App<FrontPort>,
    rx: &Receiver<Msg>,
    ahead: Duration,
    done: impl Fn(&App<FrontPort>) -> bool,
) {
    let start = Instant::now();
    while !done(app) {
        assert!(start.elapsed() < Duration::from_secs(20), "never came");
        if let Ok(msg) = rx.recv_timeout(Duration::from_millis(20)) {
            app.handle(msg);
        }
        app.tick(Instant::now() + ahead);
    }
}

fn screen(app: &mut App<FrontPort>, w: u16, h: u16) -> Vec<String> {
    let Ok(mut terminal) = Terminal::new(TestBackend::new(w, h));
    let mut cache = alpaa_tui::view::Cache::default();
    for _ in 0..2 {
        let Ok(_) = terminal.draw(|f| alpaa_tui::view::render(f, app, &mut cache));
    }
    let buf = terminal.backend().buffer();
    (0..h)
        .map(|y| {
            (0..w)
                .map(|x| buf[(x, y)].symbol())
                .collect::<String>()
                .trim_end()
                .to_string()
        })
        .collect()
}

#[test]
fn the_terminal_writes_through_the_host_and_both_see_it() {
    alpaa_engine::lang::set(alpaa_engine::lang::Lang::En);
    let dir = tempfile::tempdir().expect("a folder");
    let data = Paths::in_dir(dir.path()).data;
    // Never the machine's home: nothing of the user's is scanned or imported.
    alpaa_engine::import::tests_home(&data, None);
    let (host_tx, host_rx) = mpsc::channel();
    let host = Front::start(&data, options(dir.path()), move |ev| {
        let _ = host_tx.send(ev);
    });
    assert!(host.hosting());
    host.add_connector(demo::connector());
    let id = host.create().expect("a conversation").id;
    host.rename(id.clone(), "Shared".into());

    // The terminal starts on the same data: a client.
    let (tx, rx) = mpsc::channel();
    let sink = tx.clone();
    let front = Arc::new(Front::start(&data, options(dir.path()), move |ev| {
        let msg = match ev {
            FrontEvent::Engine(ev) => Msg::Engine(ev),
            FrontEvent::Link(state) => Msg::Link(state),
        };
        let _ = sink.send(msg);
    }));
    assert!(!front.hosting());
    let port = FrontPort {
        front: front.clone(),
        tx,
        listing: Default::default(),
        dictation: Default::default(),
        data: data.clone(),
    };
    let list = front.conversations().unwrap_or_default();
    let connectors = front.connectors().unwrap_or_default();
    let mut app = App::new(port, list, connectors);
    assert_eq!(app.current.as_deref(), Some(id.as_str()));

    // Written in the terminal: logged by the host's engine, answered, shown in both.
    for c in "Bonjour".chars() {
        app.input(Event::Key(KeyEvent::new(
            KeyCode::Char(c),
            KeyModifiers::NONE,
        )));
    }
    app.input(Event::Key(KeyEvent::new(
        KeyCode::Enter,
        KeyModifiers::NONE,
    )));
    drive(&mut app, &rx, Duration::ZERO, |a| {
        a.thread()
            .is_some_and(|t| t.items.iter().any(|i| matches!(i, Item::Agent { .. })))
    });
    let start = Instant::now();
    let mut host_saw = false;
    while !host_saw {
        assert!(
            start.elapsed() < Duration::from_secs(20),
            "the host never saw it"
        );
        if let Ok(FrontEvent::Engine(ev)) = host_rx.recv_timeout(Duration::from_millis(50))
            && let EngineEvent::Logged { id: i, roots } = *ev
        {
            host_saw = i == id && roots.iter().any(|r| r.text == "Bonjour");
        }
    }
    // Tall enough for the whole exchange (the thread follows its end).
    let lines = screen(&mut app, 100, 48);
    println!("\n=== the terminal, a client ===\n{}", lines.join("\n"));
    assert!(lines.iter().any(|l| l.contains("┃  Bonjour")));
    assert!(
        lines
            .iter()
            .any(|l| l.contains("module de synchronisation"))
    );

    // The host's front end types a draft there: the terminal's composer, empty, takes it in
    // once the user paused (the pause told by the clock the app is given, not waited out).
    host.set_draft(id.clone(), "typed in the window".into());
    drive(&mut app, &rx, alpaa_tui::app::TYPING, |a| {
        a.composer()
            .is_some_and(|c| c.text == "typed in the window")
    });
    front.quit();
    host.quit();
}
