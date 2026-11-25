//! Two engines on one data folder, as after a crash or during a handover (one engine runs per
//! folder, `host`): a conversation one holds is said calmly in the other, and nothing one writes
//! is lost by the other.

use std::sync::Arc;
use std::time::{Duration, Instant};

use alpaa_core::Pick;
use tokio::sync::mpsc::UnboundedReceiver;

use super::*;
use crate::config::Paths;
use crate::saver::Merge;
use crate::sync::UsageMap;
use crate::{Engine, EngineEvent, Options, demo};

fn options(dir: &std::path::Path) -> Options {
    Options {
        paths: Paths::in_dir(dir),
        factory: demo::factory(Duration::ZERO, None),
        pricer: Arc::new(|_: &Pick, _: &alpaa_core::Usage| 0),
        features: Default::default(),
    }
}

fn engine(rt: &Rt, dir: &std::path::Path) -> (Up, Events) {
    let (engine, rx) = Engine::start_on(rt.handle().clone(), options(dir));
    (Up(engine), Events(rx))
}

/// An engine shut down when it goes, a failed test's too: left running, its tasks would outlive
/// the test.
struct Up(Engine);

impl std::ops::Deref for Up {
    type Target = Engine;
    fn deref(&self) -> &Engine {
        &self.0
    }
}

impl Drop for Up {
    fn drop(&mut self) {
        self.0.shutdown();
    }
}

/// A test's runtime, let go within a bound: dropped as it is, a runtime waits for its blocking
/// tasks without end, and a failed test would hang its whole binary instead of failing.
struct Rt(Option<tokio::runtime::Runtime>);

impl std::ops::Deref for Rt {
    type Target = tokio::runtime::Runtime;
    fn deref(&self) -> &tokio::runtime::Runtime {
        // INVARIANT: only `drop` takes it.
        self.0.as_ref().expect("the runtime")
    }
}

impl Drop for Rt {
    fn drop(&mut self) {
        if let Some(rt) = self.0.take() {
            rt.shutdown_timeout(Duration::from_secs(5));
        }
    }
}

struct Events(UnboundedReceiver<EngineEvent>);

impl Events {
    /// Waits for an event `f` picks (bounded for a machine under load); past the bound, fails
    /// with the events that came.
    fn wait<T>(&mut self, mut f: impl FnMut(&EngineEvent) -> Option<T>) -> T {
        let start = Instant::now();
        let mut seen = Vec::new();
        loop {
            // Each round, events or not: 20 s in all.
            assert!(
                start.elapsed() < Duration::from_secs(20),
                "event never came; saw {seen:#?}"
            );
            match self.0.try_recv() {
                Ok(ev) => {
                    if let Some(t) = f(&ev) {
                        return t;
                    }
                    seen.push(format!("{ev:?}").chars().take(120).collect::<String>());
                }
                Err(_) => std::thread::sleep(Duration::from_millis(5)),
            }
        }
    }

    fn opened(&mut self, id: &str) {
        self.wait(|e| matches!(e, EngineEvent::Opened { id: i, .. } if i == id).then_some(()));
    }
}

/// Polls until `ok` (at once on a quiet machine; the bound is for one running hundreds of tests).
fn until(what: &str, mut ok: impl FnMut() -> bool) {
    let start = Instant::now();
    while !ok() {
        assert!(start.elapsed() < Duration::from_secs(20), "{what}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn runtime() -> Rt {
    Rt(Some(
        tokio::runtime::Builder::new_multi_thread()
            .worker_threads(3)
            .enable_all()
            .build()
            .unwrap(),
    ))
}

fn read(path: &std::path::Path) -> String {
    std::fs::read_to_string(path).unwrap_or_default()
}

fn meta_file(dir: &std::path::Path, id: &str) -> std::path::PathBuf {
    dir.join("data/conversations").join(id).join("meta.json")
}

/// A conversation another engine holds is said calmly ("elsewhere"), never as a failure.
#[test]
fn a_conversation_held_by_another_engine_is_said_calmly() {
    let dir = tempfile::tempdir().unwrap();
    let rt = runtime();
    let (window, mut wev) = engine(&rt, dir.path());
    let meta = window.create();
    window.open(&meta.id);
    wev.opened(&meta.id);

    let (terminal, mut tev) = engine(&rt, dir.path());
    terminal.open(&meta.id);
    let failure = tev.wait(|e| match e {
        EngineEvent::Failure { id, failure } if *id == meta.id => Some(failure.clone()),
        _ => None,
    });
    assert!(failure.elsewhere(), "{failure:?}");
    assert!(terminal.inner.shared.is_elsewhere(&meta.id));
    assert!(
        !Failure {
            kind: FailureKind::Disk,
            text: "disk full".into(),
            connector: None,
            folder: None,
        }
        .elsewhere()
    );
}

/// A message sent in the terminal to a conversation the window holds waits in its queue, on
/// disk; the window's next write of that meta merges it in (never over it), and the window,
/// holding the conversation and idle, sends it. Its own draft is kept.
#[test]
fn a_message_queued_in_one_process_is_sent_by_the_one_holding_the_conversation() {
    let dir = tempfile::tempdir().unwrap();
    let rt = runtime();
    let (window, mut wev) = engine(&rt, dir.path());
    window.add_connector(demo::connector());
    let meta = window.create();
    window.open(&meta.id);
    wev.opened(&meta.id);
    until("the window never wrote its files", || {
        read(&dir.path().join("config.toml")).contains("demo")
            && meta_file(dir.path(), &meta.id).exists()
    });

    let (terminal, mut tev) = engine(&rt, dir.path());
    terminal.send(&meta.id, "from the terminal".into());
    tev.wait(|e| match e {
        EngineEvent::Conversations(list) => list
            .iter()
            .any(|m| m.id == meta.id && m.queue.iter().any(|q| q.text == "from the terminal"))
            .then_some(()),
        _ => None,
    });
    // In its queue on disk: its text shows there earlier, while it is on its way (`sending`),
    // and the window's write must come after the queue's to merge it in.
    let file = meta_file(dir.path(), &meta.id);
    let start = Instant::now();
    while !serde_json::from_str::<crate::conversations::Meta>(&read(&file))
        .is_ok_and(|m| m.queue.iter().any(|q| q.text == "from the terminal"))
    {
        assert!(
            start.elapsed() < Duration::from_secs(20),
            "the queue never reached the disk: {}",
            read(&file)
        );
        std::thread::sleep(Duration::from_millis(10));
    }

    // The window, from its copy without that queue, writes its draft: merged, not over it.
    window.set_draft(&meta.id, "window draft".into());
    let sent = wev.wait(|e| match e {
        EngineEvent::Logged { id, roots } if *id == meta.id => roots
            .iter()
            .find(|r| r.kind == alpaa_core::Kind::User)
            .map(|r| r.text.clone()),
        _ => None,
    });
    assert_eq!(sent, "from the terminal");
    // The message named the conversation; it left the queue, the draft stayed.
    until("the meta never settled", || {
        let t = read(&meta_file(dir.path(), &meta.id));
        serde_json::from_str::<crate::conversations::Meta>(&t)
            .is_ok_and(|m| m.draft == "window draft" && m.queue.is_empty())
    });
}

/// Opening a conversation reads its meta again: what another process wrote meanwhile (a draft)
/// comes in, back to the composer, before this process writes anything there.
#[test]
fn opening_reads_the_previous_owners_last_word() {
    let dir = tempfile::tempdir().unwrap();
    let rt = runtime();
    let (window, _wev) = engine(&rt, dir.path());
    let meta = window.create();
    until("the meta never reached the disk", || {
        meta_file(dir.path(), &meta.id).exists()
    });
    let (terminal, mut tev) = engine(&rt, dir.path());
    assert!(terminal.conversations().iter().any(|m| m.id == meta.id));
    window.set_draft(&meta.id, "typed in the window".into());
    until("the draft never reached the disk", || {
        read(&meta_file(dir.path(), &meta.id)).contains("typed in the window")
    });
    terminal.open(&meta.id);
    let back = tev.wait(|e| match e {
        EngineEvent::Draft { id, text } if *id == meta.id => Some(text.clone()),
        _ => None,
    });
    assert_eq!(back, "typed in the window");
    let draft = terminal
        .conversations()
        .into_iter()
        .find(|m| m.id == meta.id)
        .map(|m| m.draft);
    assert_eq!(draft.as_deref(), Some("typed in the window"));
}

/// The terminal picks a model from settings read before the window added a connector with its
/// key: the file keeps the connector, and the terminal takes it in.
#[test]
fn a_connector_added_in_one_process_survives_a_write_from_the_other() {
    let dir = tempfile::tempdir().unwrap();
    let rt = runtime();
    let (window, _wev) = engine(&rt, dir.path());
    let (terminal, _tev) = engine(&rt, dir.path());
    let mut key = demo::connector();
    key.id = "perso".into();
    key.key = Some("sk-secret".into());
    window.add_connector(key);
    until("the window never wrote its settings", || {
        read(&dir.path().join("config.toml")).contains("sk-secret")
    });
    let meta = terminal.create();
    terminal.set_pick(
        &meta.id,
        Pick {
            connector: "perso".into(),
            model: "demo".into(),
            effort: None,
            speed: None,
        },
    );
    until("the pick never reached the disk", || {
        let t = read(&dir.path().join("config.toml"));
        t.contains("[default_pick]") && t.contains("sk-secret")
    });
    until("the terminal never took the connector in", || {
        terminal.connectors().iter().any(|c| c.config.id == "perso")
    });
}

/// A conversation is made, then named; opening it reads its meta again. A read of the file taken
/// before the name's write landed must not be merged after it: its empty title would stand for
/// another process's change, and the list would show the conversation unnamed for a moment.
#[test]
fn a_meta_read_back_never_undoes_a_write_that_landed_meanwhile() {
    let dir = tempfile::tempdir().unwrap();
    let rt = runtime();
    let (engine, _ev) = engine(&rt, dir.path());
    let meta = engine.create();
    engine.inner.saver.flush();
    engine.rename(&meta.id, "Plan de migration vers Postgres".into());
    let inner = engine.inner.clone();
    let id = meta.id.clone();
    rt.block_on(engine.inner.reread_meta_then(&meta.id, move || {
        // The name's write, between the read and its merge.
        let writer = std::thread::spawn(move || inner.saver.flush());
        std::thread::sleep(Duration::from_millis(300));
        drop(writer);
    }));
    let title = |e: &Up| {
        e.conversations()
            .into_iter()
            .find(|m| m.id == id)
            .map(|m| m.title)
    };
    assert_eq!(
        title(&engine).as_deref(),
        Some("Plan de migration vers Postgres")
    );
    engine.inner.saver.flush();
    assert!(read(&meta_file(dir.path(), &meta.id)).contains("Postgres"));
}

/// A draft saved again and again while its earlier writes land: each write merges against what
/// this process knows is on disk as it writes, so one of its own earlier writes is never taken
/// for another process's text (which would grow the draft with copies of itself).
#[test]
fn quick_saves_never_merge_with_their_own_earlier_writes() {
    let dir = tempfile::tempdir().unwrap();
    let rt = runtime();
    let (engine, _ev) = engine(&rt, dir.path());
    let meta = engine.create();
    let mut last = String::new();
    for k in 0..60 {
        last = format!("{} {k}", "typed".repeat(4_000));
        engine.set_draft(&meta.id, last.clone());
    }
    engine.inner.saver.flush();
    let draft = |e: &Up| e.conversations().into_iter().find(|m| m.id == meta.id);
    assert_eq!(draft(&engine).map(|m| m.draft), Some(last.clone()));
    let on_disk: Meta =
        serde_json::from_slice(&std::fs::read(meta_file(dir.path(), &meta.id)).unwrap()).unwrap();
    assert_eq!(on_disk.draft, last);
}

/// What another process counted, taken in by a write of the usage on its way while this
/// process's next count waited to be written (queued from its RAM before that came in): both
/// reach the disk, each once.
#[test]
fn a_count_from_another_process_survives_a_write_queued_before_it_came_in() {
    let dir = tempfile::tempdir().unwrap();
    let rt = runtime();
    let (engine, _ev) = engine(&rt, dir.path());
    let inner = &engine.inner;
    let path = inner.paths.usage();
    let input = |n: u64| -> UsageMap {
        let u = crate::usage::ConnectorUsage {
            total: alpaa_core::Usage {
                input: n,
                ..Default::default()
            },
            ..Default::default()
        };
        [("k".to_string(), u)].into()
    };
    let bytes = |m: &UsageMap| serde_json::to_vec(m).unwrap();
    inner.usage.lock().by = input(10);
    inner.save_usage();
    inner.saver.flush();
    {
        // The write of 10 on its way takes in 5 another process counted (the disk now 15),
        // while this process counts 3 more, queued from its RAM (13).
        let _writes = inner.saver.hold();
        inner.usage.lock().by.get_mut("k").unwrap().total.input += 3;
        inner.save_usage();
        std::fs::write(&path, bytes(&input(15))).unwrap();
        inner.saver.knew(path.clone(), bytes(&input(15)));
        let writer = crate::sync::UsageWrite {
            inner: Arc::downgrade(inner),
        };
        writer.written(&bytes(&input(10)), &bytes(&input(15)));
    }
    inner.saver.flush();
    let disk: UsageMap = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    assert_eq!(disk["k"].total.input, 18);
}

/// What another process wrote in a meta, taken in by a write of it on its way while this
/// process's next change waited to be written (queued from its RAM before that came in): both
/// reach the disk.
#[test]
fn a_meta_change_from_another_process_survives_a_write_queued_before_it_came_in() {
    let dir = tempfile::tempdir().unwrap();
    let rt = runtime();
    let (engine, _ev) = engine(&rt, dir.path());
    let meta = engine.create();
    engine.inner.saver.flush();
    let path = meta_file(dir.path(), &meta.id);
    let before = std::fs::read(&path).unwrap();
    {
        let _writes = engine.inner.saver.hold();
        engine.set_draft(&meta.id, "mine".into());
        let mut theirs: serde_json::Value = serde_json::from_slice(&before).unwrap();
        theirs["title"] = "Theirs".into();
        let theirs = serde_json::to_vec(&theirs).unwrap();
        std::fs::write(&path, &theirs).unwrap();
        engine.inner.saver.knew(path.clone(), theirs.clone());
        let writer = crate::sync::MetaWrite {
            inner: Arc::downgrade(&engine.inner),
        };
        writer.written(&before, &theirs);
    }
    engine.inner.saver.flush();
    let disk: Meta = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    assert_eq!(disk.title, "Theirs", "the other process's change");
    assert_eq!(disk.draft, "mine");
}
