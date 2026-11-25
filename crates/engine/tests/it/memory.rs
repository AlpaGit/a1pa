//! The engine and the memory together: a small-context model's view, maintenance at rest
//! (docs/MEMORY.md §7, §12.11; docs/STORAGE.md §5).

use std::sync::Arc;
use std::time::{Duration, Instant};

use alpaa_core::{Ask, BoxFuture, CacheCaps, Caps, End, Event, Kind, Pick, Provider};
use alpaa_engine::config::{ConnectorConfig, ConnectorKind, Paths};
use alpaa_engine::{Engine, EngineEvent, Options, TurnState};
use alpaa_memory::NewMsg;
use alpaa_memory::prompt::Features;
use parking_lot::Mutex;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender};
use tokio_util::sync::CancellationToken;

/// A model with a window of `context` tokens: compactions get a 300-byte line, turns "ok".
struct Small {
    context: u64,
    turns: Mutex<Vec<Ask>>,
}

impl Provider for Small {
    fn caps(&self, _model: &str) -> Caps {
        Caps {
            vision: false,
            tools: true,
            reasoning: false,
            context: self.context,
            cache: CacheCaps {
                explicit: false,
                marks: 0,
                lookback: 0,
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
        let compaction = ask.tools.is_none();
        if !compaction {
            self.turns.lock().push(ask);
        }
        Box::pin(async move {
            if compaction {
                return End::ok("x".repeat(300));
            }
            let _ = events.send(Event::Entry {
                kind: Kind::Agent,
                text: "ok".into(),
            });
            End::ok("ok")
        })
    }
}

fn start(dir: &std::path::Path, provider: Arc<Small>) -> (Engine, UnboundedReceiver<EngineEvent>) {
    let p = provider.clone();
    let factory: alpaa_engine::Factory =
        Arc::new(move |_: &ConnectorConfig, _: &alpaa_engine::Build| {
            Some(p.clone() as Arc<dyn Provider>)
        });
    // Never the machine's home: nothing of the user's is scanned or imported.
    alpaa_engine::import::tests_home(&Paths::in_dir(dir).data, None);
    alpaa_engine::tests_without_disk_flush();
    let (engine, rx) = Engine::start_on(
        tokio::runtime::Handle::current(),
        Options {
            paths: Paths::in_dir(dir),
            factory,
            pricer: Arc::new(|_, _| 0),
            features: Features::default(),
        },
    );
    engine.add_connector(ConnectorConfig {
        id: "a".into(),
        kind: ConnectorKind::AnthropicApi,
        name: "a".into(),
        key: Some("k".into()),
        base_url: None,
        config_dir: None,
        server: None,
        agent: None,
        cli: None,
        own_models: None,
    });
    engine.set_config(|c| {
        c.default_pick = Some(Pick {
            connector: "a".into(),
            model: "m".into(),
            effort: None,
            speed: None,
        });
        // The memory's summaries and view, which these tests check, are off by default
        // (docs/MEMORY.md §9 bis).
        c.smart_compact = Some(true);
    });
    (engine, rx)
}

async fn until_idle(rx: &mut UnboundedReceiver<EngineEvent>, within: Duration) {
    let start = Instant::now();
    loop {
        let left = within
            .checked_sub(start.elapsed())
            .expect("no idle turn in time");
        match tokio::time::timeout(left, rx.recv()).await {
            Ok(Some(EngineEvent::Turn {
                state: TurnState::Idle,
                ..
            })) => return,
            Ok(Some(_)) => {}
            other => panic!("no idle turn: {other:?}"),
        }
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_model_with_a_small_context_gets_a_view_that_fits_its_window() {
    let dir = tempfile::tempdir().unwrap();
    let small = Arc::new(Small {
        context: 4_000,
        turns: Mutex::new(Vec::new()),
    });
    let (engine, mut rx) = start(dir.path(), small.clone());
    let meta = engine.create();
    let msgs: Vec<NewMsg> = (0..200)
        .map(|k| {
            NewMsg::new(
                Kind::User,
                format!("note {k}: {}", "a fact worth keeping ".repeat(30)),
            )
        })
        .collect();
    engine.seed(&meta.id, msgs);
    // Every summary built: the whole tree is there to merge from.
    let start = Instant::now();
    loop {
        if let Some(s) = engine.snapshot(&meta.id)
            && s.count == 200
            && s.building == 0
            && s.waiting == 0
        {
            assert!(
                s.view_bytes > 20_000,
                "the view itself is bigger than the window: {}",
                s.view_bytes
            );
            break;
        }
        assert!(
            start.elapsed() < Duration::from_secs(20),
            "summaries never finished"
        );
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    engine.send(&meta.id, "and now?".into());
    until_idle(&mut rx, Duration::from_secs(20)).await;
    let ask = small.turns.lock().last().cloned().expect("a turn");
    let input = ask.system.len() + ask.blocks.iter().map(|b| b.text.len()).sum::<usize>();
    // 4,000 tokens of at least 3 bytes, a quarter kept for the reply.
    assert!(input <= 9_000, "{input} bytes sent to a 4,000-token model");
    let view: String = ask.blocks.iter().map(|b| b.text.as_str()).collect();
    assert!(
        view.contains("<chat>\n0+") && view.contains("and now?"),
        "{view}"
    );
    engine.shutdown();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_resting_conversation_seals_its_full_segments() {
    let dir = tempfile::tempdir().unwrap();
    let small = Arc::new(Small {
        context: 200_000,
        turns: Mutex::new(Vec::new()),
    });
    let (engine, mut rx) = start(dir.path(), small);
    engine.set_maintenance(Duration::from_millis(50), 1);
    let meta = engine.create();
    engine.send(&meta.id, "hello".into());
    until_idle(&mut rx, Duration::from_secs(20)).await;
    let main = dir
        .path()
        .join("data")
        .join("conversations")
        .join(&meta.id)
        .join("main");
    let start = Instant::now();
    loop {
        let sealed = std::fs::read_dir(&main)
            .unwrap()
            .flatten()
            .any(|e| e.path().extension().is_some_and(|x| x == "zst"));
        if sealed {
            break;
        }
        assert!(
            start.elapsed() < Duration::from_secs(20),
            "nothing sealed at rest"
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    engine.shutdown();
}
