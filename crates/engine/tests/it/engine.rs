//! The engine end to end with fake providers (docs/CAHIER_DES_CHARGES.md §L5).

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use alpaa_core::{Ask, BoxFuture, CacheCaps, Caps, End, Event, Kind, Pick, Provider, Stop, Usage};
use alpaa_engine::config::{ConnectorConfig, ConnectorKind, Paths};
use alpaa_engine::context::Call;
use alpaa_engine::{Engine, EngineEvent, FailureKind, Options, TurnState};
use alpaa_memory::prompt::Features;
use parking_lot::Mutex;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender};
use tokio_util::sync::CancellationToken;

type Plan = Box<dyn Fn(&Ask, usize) -> End + Send + Sync>;

/// A provider that answers as told, records its calls, and streams its replies.
struct Fake {
    plan: Plan,
    calls: AtomicUsize,
    asks: Mutex<Vec<Ask>>,
}

impl Fake {
    fn new(plan: impl Fn(&Ask, usize) -> End + Send + Sync + 'static) -> Arc<Fake> {
        Arc::new(Fake {
            plan: Box::new(plan),
            calls: AtomicUsize::new(0),
            asks: Mutex::new(Vec::new()),
        })
    }
}

impl Provider for Fake {
    fn caps(&self, _model: &str) -> Caps {
        Caps {
            vision: false,
            tools: true,
            reasoning: false,
            context: 200_000,
            cache: CacheCaps {
                explicit: true,
                marks: 4,
                lookback: 20,
                ttl_ms: 300_000,
            },
            concurrency: 8,
            images: alpaa_core::ImageCaps::ANY,
            pdf_bytes: 0,
        }
    }

    fn call(
        &self,
        ask: Ask,
        events: UnboundedSender<Event>,
        _inbox: UnboundedReceiver<alpaa_core::Input>,
        _stop: CancellationToken,
    ) -> BoxFuture<'static, End> {
        let n = self.calls.fetch_add(1, Ordering::SeqCst) + 1;
        self.asks.lock().push(ask.clone());
        let end = (self.plan)(&ask, n);
        Box::pin(async move {
            if end.ok && ask.tools.is_some() {
                let _ = events.send(Event::Text(end.text.clone()));
                let _ = events.send(Event::Entry {
                    kind: Kind::Agent,
                    text: end.text.clone(),
                });
                let _ = events.send(Event::Usage(Usage {
                    input: 100,
                    output: 10,
                    ..Default::default()
                }));
            }
            end
        })
    }
}

fn conn(id: &str, kind: ConnectorKind) -> ConnectorConfig {
    ConnectorConfig {
        id: id.into(),
        kind,
        name: id.into(),
        key: Some("k".into()),
        base_url: None,
        config_dir: None,
        server: None,
        agent: None,
        cli: None,
        own_models: None,
    }
}

fn pick(connector: &str) -> Pick {
    Pick {
        connector: connector.into(),
        model: "m".into(),
        effort: None,
        speed: None,
    }
}

/// An engine whose connectors are the given fakes, by id.
fn engine(
    dir: &std::path::Path,
    fakes: Vec<(&str, ConnectorKind, Arc<Fake>)>,
) -> (Engine, UnboundedReceiver<EngineEvent>) {
    let map: Vec<(String, Arc<Fake>)> = fakes
        .iter()
        .map(|(id, _, f)| (id.to_string(), f.clone()))
        .collect();
    let factory: alpaa_engine::Factory =
        Arc::new(move |c: &ConnectorConfig, _: &alpaa_engine::Build| {
            map.iter()
                .find(|(id, _)| *id == c.id)
                .map(|(_, f)| f.clone() as Arc<dyn Provider>)
        });
    // Never the machine's home: nothing of the user's is scanned or imported.
    alpaa_engine::import::tests_home(&Paths::in_dir(dir).data, None);
    alpaa_engine::tests_without_disk_flush();
    let (engine, rx) = Engine::start_on(
        tokio::runtime::Handle::current(),
        Options {
            paths: Paths::in_dir(dir),
            factory,
            pricer: Arc::new(|_, u| u.output * 15),
            features: Features::default(),
        },
    );
    for (id, kind, _) in &fakes {
        engine.add_connector(conn(id, *kind));
    }
    engine.set_config(|c| {
        c.default_pick = Some(pick(fakes[0].0));
        // a1pa's summaries and view, which these tests check, are off by default
        // (docs/MEMORY.md §9 bis).
        c.smart_compact = Some(true);
    });
    (engine, rx)
}

/// Events until one matches, or the deadline.
async fn until(
    rx: &mut UnboundedReceiver<EngineEvent>,
    within: Duration,
    mut pred: impl FnMut(&EngineEvent) -> bool,
) -> Vec<EngineEvent> {
    let start = Instant::now();
    let mut seen = Vec::new();
    loop {
        let left = within.checked_sub(start.elapsed()).unwrap_or_default();
        match tokio::time::timeout(left, rx.recv()).await {
            Ok(Some(ev)) => {
                let done = pred(&ev);
                seen.push(ev);
                if done {
                    return seen;
                }
            }
            _ => panic!("no matching event within {within:?}; saw {seen:#?}"),
        }
    }
}

fn logged(evs: &[EngineEvent], kind: Kind) -> Vec<String> {
    evs.iter()
        .filter_map(|e| match e {
            EngineEvent::Logged { roots, .. } => Some(
                roots
                    .iter()
                    .filter(|r| r.kind == kind)
                    .map(|r| r.text.clone())
                    .collect::<Vec<_>>(),
            ),
            _ => None,
        })
        .flatten()
        .collect()
}

fn idle(e: &EngineEvent) -> bool {
    matches!(
        e,
        EngineEvent::Turn {
            state: TurnState::Idle,
            ..
        }
    )
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_message_is_logged_answered_and_names_the_conversation() {
    let dir = tempfile::tempdir().unwrap();
    let fake = Fake::new(|_, _| End::ok("Bonjour !"));
    let (engine, mut rx) = engine(
        dir.path(),
        vec![("a", ConnectorKind::AnthropicApi, fake.clone())],
    );
    let meta = engine.create();
    engine.send(&meta.id, "Salut, ça va ?".into());
    let evs = until(&mut rx, Duration::from_secs(20), idle).await;
    assert_eq!(logged(&evs, Kind::User), vec!["Salut, ça va ?"]);
    assert_eq!(logged(&evs, Kind::Agent), vec!["Bonjour !"]);
    assert!(
        evs.iter()
            .any(|e| matches!(e, EngineEvent::Delta { text, .. } if text == "Bonjour !"))
    );
    let list = engine.conversations();
    assert_eq!(list[0].title, "Salut, ça va ?");
    // The call: the system prompt, the view, the turn's state, then the message, marked.
    let ask = fake.asks.lock()[0].clone();
    assert!(ask.system.starts_with("You are a1pa"));
    let last = ask.blocks.last().unwrap();
    assert!(last.mark && last.text == "Turn: the user's new message:\n\nSalut, ça va ?");
    let state = &ask.blocks[ask.blocks.len() - 2];
    assert!(state.text.starts_with("Now: ") && !state.mark);
    assert!(
        state
            .text
            .ends_with("This is a turn, not a compaction.\n\n")
    );
    assert!(ask.tools.is_some());
    // The connector's usage was counted.
    let views = engine.connectors();
    assert_eq!(views[0].usage.today.output, 10);
    assert_eq!(views[0].usage.today_micros, 150);
    // Where the turn's context went: weighed before the call, then as the provider counted it;
    // the next turn's weighing keeps the average so far while its call runs.
    let spreads = |evs: &[EngineEvent]| -> Vec<alpaa_engine::context::Spread> {
        evs.iter()
            .filter_map(|e| match e {
                EngineEvent::Context { spread, .. } if spread.call == Call::Turn => {
                    Some(spread.clone())
                }
                _ => None,
            })
            .collect()
    };
    let first = spreads(&evs);
    assert_eq!(first.len(), 2);
    assert!(first[0].counted.is_none());
    assert!(first[0].tokens_of(alpaa_engine::context::Part::Messages) > 0);
    assert_eq!(first[1].counted.as_ref().map(|c| c.first), Some(100));
    engine.send(&meta.id, "Et toi ?".into());
    let evs = until(&mut rx, Duration::from_secs(20), idle).await;
    let next = spreads(&evs);
    assert!(!first[1].average.is_empty());
    assert_eq!(next[0].average, first[1].average);
    engine.shutdown();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn signed_out_with_the_switch_on_moves_to_the_next_account_and_answers() {
    let dir = tempfile::tempdir().unwrap();
    let a = Fake::new(|_, _| End::failed(Stop::Auth, "Please log in."));
    let b = Fake::new(|_, _| End::ok("from b"));
    let (engine, mut rx) = engine(
        dir.path(),
        vec![
            ("a", ConnectorKind::AnthropicAccount, a),
            ("b", ConnectorKind::AnthropicApi, b),
        ],
    );
    engine.set_config(|c| {
        c.switch.enabled = true;
        // The user's order; keys let in, as the last resort.
        c.switch.strategy = alpaa_engine::Strategy::MyOrder;
        c.switch.order = vec!["a".into(), "b".into()];
        c.switch.paid = c.switch.order.clone();
        c.switch.return_to_preferred = false;
    });
    let meta = engine.create();
    engine.send(&meta.id, "hello".into());
    let evs = until(&mut rx, Duration::from_secs(20), |e| matches!(e, EngineEvent::Logged { roots, .. } if roots.iter().any(|r| r.kind == Kind::Agent))).await;
    assert!(
        evs.iter().any(
            |e| matches!(e, EngineEvent::Switched { from, to, .. } if from == "a" && to == "b")
        )
    );
    assert_eq!(logged(&evs, Kind::Agent), vec!["from b"]);
    assert_eq!(
        engine.conversations()[0].pick.as_ref().unwrap().connector,
        "b"
    );
    engine.shutdown();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn signed_out_without_the_switch_keeps_the_message_and_answers_after_reconnecting() {
    let dir = tempfile::tempdir().unwrap();
    let online = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let o = online.clone();
    let a = Fake::new(move |_, _| {
        if o.load(Ordering::SeqCst) {
            End::ok("back")
        } else {
            End::failed(Stop::Auth, "Please log in.")
        }
    });
    let (engine, mut rx) = engine(dir.path(), vec![("a", ConnectorKind::AnthropicAccount, a)]);
    let meta = engine.create();
    engine.send(&meta.id, "hello".into());
    let evs = until(&mut rx, Duration::from_secs(20), |e| {
        matches!(e, EngineEvent::Failure { .. })
    })
    .await;
    let failure = evs
        .iter()
        .find_map(|e| {
            if let EngineEvent::Failure { failure, .. } = e {
                Some(failure.clone())
            } else {
                None
            }
        })
        .unwrap();
    assert_eq!(failure.kind, FailureKind::Auth);
    until(&mut rx, Duration::from_secs(5), idle).await;
    online.store(true, Ordering::SeqCst);
    engine.reconnected("a");
    let evs = until(&mut rx, Duration::from_secs(20), |e| matches!(e, EngineEvent::Logged { roots, .. } if roots.iter().any(|r| r.kind == Kind::Agent))).await;
    assert_eq!(logged(&evs, Kind::Agent), vec!["back"]);
    engine.shutdown();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_turn_never_waits_out_a_compactor_outage() {
    let dir = tempfile::tempdir().unwrap();
    // `cheap` writes summaries but is down; the turn's own model takes over at once.
    let cheap = Fake::new(|_, _| End::failed(Stop::Down, "overloaded"));
    let main = Fake::new(|ask, _| {
        if ask.tools.is_none() {
            End::ok("user: a long question about the plan")
        } else {
            End::ok("answered")
        }
    });
    let (engine, mut rx) = engine(
        dir.path(),
        vec![
            ("main", ConnectorKind::AnthropicApi, main.clone()),
            ("cheap", ConnectorKind::AnthropicApi, cheap),
        ],
    );
    engine.set_config(|c| c.compactor = vec![pick("cheap")]);
    let meta = engine.create();
    let long = "a long question about the plan ".repeat(40);
    engine.send(&meta.id, long.clone());
    until(&mut rx, Duration::from_secs(20), idle).await;
    // A second message needs the first one summarized before its turn.
    engine.send(&meta.id, "and then?".into());
    let start = Instant::now();
    let evs = until(&mut rx, Duration::from_secs(15), |e| matches!(e, EngineEvent::Logged { roots, .. } if roots.iter().any(|r| r.kind == Kind::Agent))).await;
    assert!(start.elapsed() < Duration::from_secs(15));
    assert_eq!(logged(&evs, Kind::Agent), vec!["answered"]);
    // The turn's view holds the summary, never the long message whole.
    let ask = main
        .asks
        .lock()
        .iter()
        .rev()
        .find(|a| a.tools.is_some())
        .cloned()
        .unwrap();
    let view: String = ask.blocks.iter().map(|b| b.text.as_str()).collect();
    assert!(
        view.contains("0+1|user: a long question about the plan"),
        "{view}"
    );
    assert!(!view.contains(&long));
    engine.shutdown();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_edited_message_branches_and_the_original_stays() {
    let dir = tempfile::tempdir().unwrap();
    let fake = Fake::new(|ask, _| {
        End::ok(format!(
            "re: {}",
            ask.blocks.last().unwrap().text.lines().last().unwrap_or("")
        ))
    });
    let (engine, mut rx) = engine(dir.path(), vec![("a", ConnectorKind::AnthropicApi, fake)]);
    let meta = engine.create();
    engine.send(&meta.id, "first".into());
    until(&mut rx, Duration::from_secs(20), idle).await;
    engine.send(&meta.id, "second".into());
    until(&mut rx, Duration::from_secs(20), idle).await;
    // Edit "second" (message 2): a branch cut before it, with the new text.
    let branch = engine
        .branch(&meta.id, 2, Some("second, edited".into()))
        .unwrap();
    let evs = until(
        &mut rx,
        Duration::from_secs(20),
        |e| matches!(e, EngineEvent::Turn { id, state: TurnState::Idle, .. } if *id == branch.id),
    )
    .await;
    assert!(logged(&evs, Kind::Agent).contains(&"re: second, edited".to_string()));
    assert_eq!(
        engine
            .conversations()
            .iter()
            .find(|m| m.id == branch.id)
            .unwrap()
            .parent
            .as_ref()
            .unwrap()
            .at,
        2
    );
    engine.load(&meta.id, 0, 10);
    let evs = until(
        &mut rx,
        Duration::from_secs(5),
        |e| matches!(e, EngineEvent::Messages { id, .. } if *id == meta.id),
    )
    .await;
    if let Some(EngineEvent::Messages { roots, .. }) = evs.last() {
        let texts: Vec<&str> = roots.iter().map(|r| r.text.as_str()).collect();
        assert_eq!(texts, vec!["first", "re: first", "second", "re: second"]);
    }
    engine.shutdown();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn trash_is_restorable() {
    let dir = tempfile::tempdir().unwrap();
    let (engine, _rx) = engine(
        dir.path(),
        vec![(
            "a",
            ConnectorKind::AnthropicApi,
            Fake::new(|_, _| End::ok("x")),
        )],
    );
    let meta = engine.create();
    engine.trash(&meta.id);
    assert!(engine.conversations()[0].trashed.is_some());
    engine.restore(&meta.id);
    assert!(engine.conversations()[0].trashed.is_none());
    engine.shutdown();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_local_mcp_server_serves_zoom_and_date() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let dir = tempfile::tempdir().unwrap();
    // An account connector: its turns get the MCP URL.
    let fake = Fake::new(|_, _| End::ok("ok"));
    let (engine, mut rx) = engine(
        dir.path(),
        vec![("acct", ConnectorKind::AnthropicAccount, fake.clone())],
    );
    let meta = engine.create();
    engine.send(&meta.id, "remember this".into());
    until(&mut rx, Duration::from_secs(20), idle).await;
    let url = fake.asks.lock()[0]
        .tools
        .as_ref()
        .unwrap()
        .mcp_url()
        .expect("an MCP url for account connectors");
    let rest = url.strip_prefix("http://").unwrap();
    let (host, path) = rest.split_once('/').unwrap();
    let path = format!("/{path}");
    let post = |body: String| {
        let (host, path) = (host.to_string(), path.clone());
        async move {
            let mut s = tokio::net::TcpStream::connect(&host).await.unwrap();
            let req = format!(
                "POST {path} HTTP/1.1\r\nHost: {host}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            s.write_all(req.as_bytes()).await.unwrap();
            let mut out = String::new();
            let mut buf = vec![0u8; 65536];
            loop {
                let n = s.read(&mut buf).await.unwrap();
                if n == 0 {
                    break;
                }
                out.push_str(&String::from_utf8_lossy(&buf[..n]));
                if out.contains("\r\n\r\n") {
                    let (head, body) = out.split_once("\r\n\r\n").unwrap();
                    let len: usize = head
                        .lines()
                        .find_map(|l| l.strip_prefix("Content-Length: "))
                        .unwrap()
                        .parse()
                        .unwrap();
                    if body.len() >= len {
                        break;
                    }
                }
            }
            out
        }
    };
    let init = post(r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18"}}"#.into()).await;
    assert!(
        init.starts_with("HTTP/1.1 200") && init.contains("\"serverInfo\""),
        "{init}"
    );
    let note = post(r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#.into()).await;
    assert!(note.starts_with("HTTP/1.1 202"), "{note}");
    let list = post(r#"{"jsonrpc":"2.0","id":2,"method":"tools/list"}"#.into()).await;
    assert!(list.contains("\"zoom\"") && list.contains("\"date\""));
    let zoom = post(r#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"zoom","arguments":{"id":0,"n":1}}}"#.into()).await;
    assert!(zoom.contains("0+0|user: remember this"), "{zoom}");
    // The room's tools too: a conversation without a folder is in no room.
    assert!(list.contains("\"room_post\"") && list.contains("\"room_members\""));
    let members = post(r#"{"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"room_members","arguments":{}}}"#.into()).await;
    assert!(members.contains("This chat is in no room"), "{members}");
    engine.shutdown();
}

/// The hour-long cache setting reaches the connectors as they are built again, on then off: each
/// engine's own, nothing kept for the whole process.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_long_cache_setting_reaches_the_connectors_built() {
    let dir = tempfile::tempdir().expect("tempdir");
    let seen = Arc::new(Mutex::new(Vec::new()));
    let s = Arc::clone(&seen);
    let factory: alpaa_engine::Factory =
        Arc::new(move |_: &ConnectorConfig, b: &alpaa_engine::Build| {
            s.lock().push(b.long_cache);
            None
        });
    alpaa_engine::import::tests_home(&Paths::in_dir(dir.path()).data, None);
    alpaa_engine::tests_without_disk_flush();
    let (engine, _rx) = Engine::start_on(
        tokio::runtime::Handle::current(),
        Options {
            paths: Paths::in_dir(dir.path()),
            factory,
            pricer: Arc::new(|_, _| 0),
            features: Features::default(),
        },
    );
    engine.add_connector(conn("key", ConnectorKind::AnthropicApi));
    assert_eq!(seen.lock().last(), Some(&false), "off by default");
    engine.set_config(|c| c.long_cache = Some(true));
    assert_eq!(seen.lock().last(), Some(&true));
    engine.set_config(|c| c.long_cache = None);
    assert_eq!(seen.lock().last(), Some(&false));
}
