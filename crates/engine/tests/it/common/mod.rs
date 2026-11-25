//! Scripted providers and helpers for the tests of the turns (each test file uses its share).
#![allow(dead_code)]

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::time::Duration;

use alpaa_core::{
    Ask, BoxFuture, CacheCaps, Caps, End, Event, Kind, Mode, Pick, Provider, Say, Stop, Usage,
};
use alpaa_engine::config::{ConnectorConfig, ConnectorKind, Paths};
use alpaa_engine::{Engine, EngineEvent, FailureKind, Options, TurnState};
use alpaa_memory::prompt::Features;
use futures::FutureExt;
use parking_lot::Mutex;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender};
use tokio_util::sync::CancellationToken;

/// One call: its number (from 1), its input, its channels.
pub struct Call {
    pub n: usize,
    pub ask: Ask,
    pub events: UnboundedSender<Event>,
    pub inbox: Inbox,
    pub stop: CancellationToken,
}

/// The messages handed to a call while it runs. What its script never takes goes back to the
/// engine with the call's end (`End::left`), as a real connector gives it back: the engine sends
/// it again with the next call, never counts it answered.
pub struct Inbox(Arc<Mutex<UnboundedReceiver<alpaa_core::Input>>>);

impl Inbox {
    pub async fn recv(&mut self) -> Option<Say> {
        loop {
            let input = std::future::poll_fn(|cx| self.0.lock().poll_recv(cx)).await?;
            if let Some(say) = input.claim().await {
                return Some(say);
            }
        }
    }

    pub async fn try_recv(&mut self) -> Result<Say, tokio::sync::mpsc::error::TryRecvError> {
        loop {
            let input = self.0.lock().try_recv()?;
            if let Some(say) = input.claim().await {
                return Ok(say);
            }
        }
    }

    /// The call takes no message: the engine keeps them for the next call.
    pub fn close(&self) {
        self.0.lock().close();
    }
}

/// `script`'s end, with what it left in `inbox` given back.
async fn giving_back(
    script: BoxFuture<'static, End>,
    inbox: Arc<Mutex<UnboundedReceiver<alpaa_core::Input>>>,
) -> End {
    let mut end = script.await;
    let mut rx = inbox.lock();
    rx.close();
    while let Ok(say) = rx.try_recv() {
        end.left.extend(say.returned());
    }
    end
}

pub type Script = Box<dyn Fn(Call) -> BoxFuture<'static, End> + Send + Sync>;

/// A provider that answers turns as its script says and compactions with a short line (unless
/// told to fail them), and records every call.
pub struct Fake {
    turns: Script,
    compactions: Option<Script>,
    pub calls: AtomicUsize,
    pub compacted: AtomicUsize,
    pub asks: Mutex<Vec<Ask>>,
    /// Works in folders with its own tools, like a CLI's coding agent (`Provider::modes`).
    pub works: AtomicBool,
    /// Working, offers no Auto mode (as an agent with no review of its own).
    pub no_auto: AtomicBool,
    /// Reads images (`Caps::vision`).
    pub sees: AtomicBool,
    /// Reads PDFs whole (`Caps::pdf_bytes`).
    pub pdfs: AtomicBool,
    /// Its context window, in tokens (`Caps::context`).
    pub context: AtomicU64,
}

impl Fake {
    pub fn new(
        turns: impl Fn(Call) -> BoxFuture<'static, End> + Send + Sync + 'static,
    ) -> Arc<Fake> {
        Arc::new(Fake {
            turns: Box::new(turns),
            compactions: None,
            calls: AtomicUsize::new(0),
            compacted: AtomicUsize::new(0),
            asks: Mutex::new(Vec::new()),
            works: AtomicBool::new(false),
            no_auto: AtomicBool::new(false),
            sees: AtomicBool::new(false),
            pdfs: AtomicBool::new(false),
            context: AtomicU64::new(200_000),
        })
    }

    pub fn compacting(
        turns: impl Fn(Call) -> BoxFuture<'static, End> + Send + Sync + 'static,
        compactions: impl Fn(Call) -> BoxFuture<'static, End> + Send + Sync + 'static,
    ) -> Arc<Fake> {
        Arc::new(Fake {
            turns: Box::new(turns),
            compactions: Some(Box::new(compactions)),
            calls: AtomicUsize::new(0),
            compacted: AtomicUsize::new(0),
            asks: Mutex::new(Vec::new()),
            works: AtomicBool::new(false),
            no_auto: AtomicBool::new(false),
            sees: AtomicBool::new(false),
            pdfs: AtomicBool::new(false),
            context: AtomicU64::new(200_000),
        })
    }

    pub fn turn_asks(&self) -> Vec<Ask> {
        self.asks
            .lock()
            .iter()
            .filter(|a| a.tools.is_some())
            .cloned()
            .collect()
    }
}

impl Provider for Fake {
    fn caps(&self, _model: &str) -> Caps {
        Caps {
            vision: self.sees.load(Ordering::SeqCst),
            tools: true,
            reasoning: false,
            context: self.context.load(Ordering::SeqCst),
            cache: CacheCaps {
                explicit: true,
                marks: 4,
                lookback: 20,
                ttl_ms: 300_000,
            },
            concurrency: 8,
            images: alpaa_core::ImageCaps::ANY,
            pdf_bytes: if self.pdfs.load(Ordering::SeqCst) {
                1 << 20
            } else {
                0
            },
        }
    }

    fn modes(&self, _model: &str) -> &'static [Mode] {
        if self.no_auto.load(Ordering::SeqCst) {
            &[Mode::Supervised, Mode::Edits, Mode::Full]
        } else if self.works.load(Ordering::SeqCst) {
            &Mode::ALL
        } else {
            &[]
        }
    }

    fn call(
        &self,
        ask: Ask,
        events: UnboundedSender<Event>,
        inbox: UnboundedReceiver<alpaa_core::Input>,
        stop: CancellationToken,
    ) -> BoxFuture<'static, End> {
        self.asks.lock().push(ask.clone());
        if ask.tools.is_none() {
            let n = self.compacted.fetch_add(1, Ordering::SeqCst) + 1;
            return match &self.compactions {
                Some(script) => script(Call {
                    n,
                    ask,
                    events,
                    inbox: Inbox(Arc::new(Mutex::new(inbox))),
                    stop,
                }),
                None => async { End::ok("a short summary line") }.boxed(),
            };
        }
        let n = self.calls.fetch_add(1, Ordering::SeqCst) + 1;
        let inbox = Arc::new(Mutex::new(inbox));
        let script = (self.turns)(Call {
            n,
            ask,
            events,
            inbox: Inbox(Arc::clone(&inbox)),
            stop,
        });
        giving_back(script, inbox).boxed()
    }
}

/// A reply: streamed, logged, counted.
pub fn reply(events: &UnboundedSender<Event>, text: &str) -> End {
    let _ = events.send(Event::Text(text.to_string()));
    let _ = events.send(Event::Entry {
        kind: Kind::Agent,
        text: text.to_string(),
    });
    let _ = events.send(Event::Usage(Usage {
        input: 100,
        output: 10,
        ..Default::default()
    }));
    End::ok(text)
}

pub fn ok(text: &'static str) -> impl Fn(Call) -> BoxFuture<'static, End> + Send + Sync {
    move |c: Call| async move { reply(&c.events, text) }.boxed()
}

pub const HEAD: &str = "Turn: the user's new message:\n\n";

/// The turn's messages, as the call got them.
pub fn turn_text(ask: &Ask) -> String {
    ask.blocks
        .last()
        .map(|b| b.text.clone())
        .unwrap_or_default()
}

/// Usage seeded as an earlier run left it, before the engine starts: each connector's windows
/// (`five_hour`, `seven_day`), told a moment ago, resetting in three hours and in 90.
pub fn seed_usage(dir: &std::path::Path, windows: &[(&str, f32, f32)]) {
    let now = chrono::Utc::now().timestamp_millis();
    let book: serde_json::Map<String, serde_json::Value> = windows
        .iter()
        .map(|(id, short, week)| {
            let w = |used: f32, hours: i64| {
                serde_json::json!({"used": used, "resets_at": now + hours * 3_600_000, "seen_at": now})
            };
            (
                id.to_string(),
                serde_json::json!({"windows": {"five_hour": w(*short, 3), "seven_day": w(*week, 90)}}),
            )
        })
        .collect();
    std::fs::create_dir_all(dir.join("data")).unwrap();
    std::fs::write(
        dir.join("data").join("usage.json"),
        serde_json::to_vec(&book).unwrap(),
    )
    .unwrap();
}

pub fn conn(id: &str, kind: ConnectorKind) -> ConnectorConfig {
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

pub fn pick(connector: &str, model: &str) -> Pick {
    Pick {
        connector: connector.into(),
        model: model.into(),
        effort: None,
        speed: None,
    }
}

pub fn start(
    dir: &std::path::Path,
    fakes: &[(&str, Arc<Fake>)],
) -> (Engine, UnboundedReceiver<EngineEvent>) {
    let map: Vec<(String, Arc<Fake>)> = fakes
        .iter()
        .map(|(id, f)| (id.to_string(), f.clone()))
        .collect();
    let factory: alpaa_engine::Factory =
        Arc::new(move |c: &ConnectorConfig, _: &alpaa_engine::Build| {
            map.iter()
                .find(|(id, _)| *id == c.id)
                .map(|(_, f)| f.clone() as Arc<dyn Provider>)
        });
    // Never the machine's home: nothing of the user's is scanned or imported.
    alpaa_engine::import::tests_home(&Paths::in_dir(dir).data, None);
    // No machine stops in a test: a flush to the disk itself only costs time.
    alpaa_engine::tests_without_disk_flush();
    // No test waits for real: a card takes a message as soon as it shows.
    alpaa_engine::tests_without_card_guard();
    // A test's folder sits in the system's temporary folder: git looks in it alone.
    alpaa_engine::unfinished::tests_with_own_repos_only();
    let (engine, rx) = Engine::start_on(
        tokio::runtime::Handle::current(),
        Options {
            paths: Paths::in_dir(dir),
            factory,
            pricer: Arc::new(|_, u| u.output * 15),
            features: Features::default(),
        },
    );
    // a1pa's summaries, which these tests check, are off by default (docs/MEMORY.md §9 bis).
    engine.set_smart_compact(true);
    (engine, rx)
}

/// An engine whose connectors are the given fakes, by id, the first one picked (if any).
pub fn engine(
    dir: &std::path::Path,
    fakes: Vec<(&str, ConnectorKind, Arc<Fake>)>,
) -> (Engine, UnboundedReceiver<EngineEvent>) {
    let named: Vec<(&str, Arc<Fake>)> = fakes.iter().map(|(id, _, f)| (*id, f.clone())).collect();
    let (engine, rx) = start(dir, &named);
    for (id, kind, fake) in &fakes {
        // An account's fake works in folders, as its CLI does.
        fake.works.store(kind.is_account(), Ordering::SeqCst);
        engine.add_connector(conn(id, *kind));
    }
    // The first connector is picked; none given, nothing is (an engine for files alone).
    if let Some((first, _, _)) = fakes.first() {
        engine.set_config(|c| c.default_pick = Some(pick(first, "m")));
    }
    (engine, rx)
}

/// Shuts `engine` down off the runtime's thread: on a paused clock (one thread), the turns it
/// stops must run while it waits for them.
pub async fn shut_down(engine: Engine) {
    tokio::task::spawn_blocking(move || engine.shutdown())
        .await
        .unwrap();
}

/// Events until one matches, or the deadline.
pub async fn until(
    rx: &mut UnboundedReceiver<EngineEvent>,
    within: Duration,
    mut pred: impl FnMut(&EngineEvent) -> bool,
) -> Vec<EngineEvent> {
    // The runtime's clock: a paused one (`start_paused`) bounds it in its own time.
    let start = tokio::time::Instant::now();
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

/// Every event for `within`.
pub async fn during(rx: &mut UnboundedReceiver<EngineEvent>, within: Duration) -> Vec<EngineEvent> {
    let start = tokio::time::Instant::now();
    let mut seen = Vec::new();
    while let Some(left) = within.checked_sub(start.elapsed()) {
        match tokio::time::timeout(left, rx.recv()).await {
            Ok(Some(ev)) => seen.push(ev),
            _ => break,
        }
    }
    seen
}

pub fn idle(e: &EngineEvent) -> bool {
    matches!(
        e,
        EngineEvent::Turn {
            state: TurnState::Idle,
            ..
        }
    )
}

pub fn replied(e: &EngineEvent) -> bool {
    matches!(e, EngineEvent::Logged { roots, .. } if roots.iter().any(|r| r.kind == Kind::Agent))
}

pub fn failure(e: &EngineEvent, kind: FailureKind) -> bool {
    matches!(e, EngineEvent::Failure { failure, .. } if failure.kind == kind)
}

pub fn running(e: &EngineEvent) -> bool {
    matches!(
        e,
        EngineEvent::Turn {
            state: TurnState::Running,
            ..
        }
    )
}

/// A connector at its limit, reporting a full window that resets in `secs`.
pub fn at_limit(secs: u64) -> impl Fn(Call) -> BoxFuture<'static, End> + Send + Sync {
    move |c: Call| {
        async move {
            let _ = c.events.send(Event::Window {
                name: "five_hour".into(),
                used: 1.0,
                resets_in: Some(secs),
            });
            End::failed(Stop::Limit, "usage limit reached")
        }
        .boxed()
    }
}

/// A data folder's files, but its lock files: what a process that died leaves to the next.
pub fn copy_unlocked(from: &std::path::Path, to: &std::path::Path) {
    for entry in std::fs::read_dir(from).unwrap().flatten() {
        let (src, dst) = (entry.path(), to.join(entry.file_name()));
        if src.is_dir() {
            std::fs::create_dir_all(&dst).unwrap();
            copy_unlocked(&src, &dst);
        } else if !entry.file_name().to_string_lossy().ends_with("lock") {
            // A file written atomically (beside, then moved in place) can vanish between the
            // listing and the copy: it was never one the next run would find. One being moved in
            // place right then is held for a moment (Windows): copied once it is.
            let mut tries = 0;
            loop {
                match std::fs::copy(&src, &dst) {
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => break,
                    Err(_) if tries < 50 => {
                        tries += 1;
                        std::thread::sleep(std::time::Duration::from_millis(5));
                    }
                    other => {
                        other.unwrap();
                        break;
                    }
                }
            }
        }
    }
}
