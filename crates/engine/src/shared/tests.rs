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
    tev.wait(|e| {
        e.metas()?
            .iter()
            .any(|m| m.id == meta.id && m.queue.iter().any(|q| q.text == "from the terminal"))
            .then_some(())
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

/// Opening a burst of idle conversations (already-opened, brand-new, with unanswered questions,
/// with already-told questions, or with a paused non-checking goal) must complete cleanly under
/// `open_permits` and emit zero full-list `Conversations` snapshots.
#[test]
fn opening_idle_conversations_emits_no_conversations_snapshot() {
    let dir = tempfile::tempdir().unwrap();
    let rt = runtime();
    let (engine, mut ev) = engine(&rt, dir.path());
    let mut ids = Vec::new();
    for _ in 0..24 {
        ids.push(engine.create().id);
    }
    // Give one conversation an open question, one an already-told answered question, and one a
    // paused non-checking goal.
    engine.inner.ask(
        &ids[0],
        vec![alpaa_core::Question {
            head: String::new(),
            text: "Which port?".into(),
            context: String::new(),
            choices: Vec::new(),
            multi: false,
            secret: false,
            closed: false,
            blocks: false,
        }],
        None,
        false,
    );
    let (told_n, _) = engine
        .inner
        .ask(
            &ids[1],
            vec![alpaa_core::Question {
                head: String::new(),
                text: "Already told?".into(),
                context: String::new(),
                choices: Vec::new(),
                multi: false,
                secret: false,
                closed: false,
                blocks: false,
            }],
            None,
            false,
        )
        .unwrap();
    engine.inner.convs.lock().update(&ids[1], |m| {
        let q = &mut m
            .questions
            .iter_mut()
            .find(|s| s.n == told_n)
            .unwrap()
            .questions[0];
        q.answer = Some(crate::questions::Taken {
            answer: alpaa_core::Answer::Own("yes".into()),
            auto: false,
            told: true,
        });
    });
    engine.inner.convs.lock().update(&ids[2], |m| {
        m.goal = Some(crate::goal::Goal {
            id: 1,
            by: crate::goal::By::User,
            text: "Ship".into(),
            state: crate::goal::GoalState::Paused,
            round: 0,
            at: 1,
            checking: false,
            why: None,
            next: None,
            limit: None,
            from: None,
            limited: false,
        });
    });
    engine.inner.saver.flush();
    // Drain setup events before opening all 24 conversations concurrently.
    while ev.0.try_recv().is_ok() {}
    for id in &ids {
        engine.open(id);
    }
    // `ev.0` is FIFO and `Opened` is sent strictly after `chat()` finishes all synchronous
    // `emit_conversations()` calls, so once all 24 `Opened` events arrive no sleep is needed.
    let mut opened = HashSet::new();
    let mut conv_snapshots = 0usize;
    let start = Instant::now();
    while opened.len() < ids.len() {
        assert!(
            start.elapsed() < Duration::from_secs(20),
            "only {} of {} opened",
            opened.len(),
            ids.len()
        );
        match ev.0.try_recv() {
            Ok(EngineEvent::Opened { id, .. }) => {
                opened.insert(id);
            }
            Ok(ev) if ev.metas().is_some() => {
                conv_snapshots += 1;
            }
            Ok(_) => {}
            Err(_) => std::thread::sleep(Duration::from_millis(5)),
        }
    }
    assert_eq!(
        conv_snapshots, 0,
        "opening idle conversations must not broadcast full Conversations snapshots"
    );
}

/// `goal::edit` skips persistence and `Conversations` broadcasts when the closure makes no change,
/// and persists + emits when a field changes.
#[test]
fn goal_edit_emits_only_when_goal_changes() {
    let dir = tempfile::tempdir().unwrap();
    let rt = runtime();
    let (engine, mut ev) = engine(&rt, dir.path());
    let id = engine.create().id;
    let path = meta_file(dir.path(), &id);
    engine.inner.convs.lock().update(&id, |m| {
        m.goal = Some(crate::goal::Goal {
            id: 1,
            by: crate::goal::By::User,
            text: "Ship".into(),
            state: crate::goal::GoalState::Paused,
            round: 0,
            at: 1,
            checking: false,
            why: None,
            next: None,
            limit: None,
            from: None,
            limited: false,
        });
    });
    engine.inner.saver.flush();
    while ev.0.try_recv().is_ok() {}

    // Hold saver writes so `has_pending` deterministically observes whether a write was queued.
    {
        let _writes = engine.inner.saver.hold();
        crate::goal::edit(&engine.inner, &id, |g| g.checking = false);
        assert!(
            !engine.inner.saver.has_pending(&path),
            "no-op goal::edit must not queue a disk write"
        );
    }
    let mut conv_snapshots = 0usize;
    while let Ok(e) = ev.0.try_recv() {
        if e.metas().is_some() {
            conv_snapshots += 1;
        }
    }
    assert_eq!(
        conv_snapshots, 0,
        "no-op goal::edit must not emit Conversations or Metas"
    );

    {
        let _writes = engine.inner.saver.hold();
        crate::goal::edit(&engine.inner, &id, |g| g.checking = true);
        assert!(
            engine.inner.saver.has_pending(&path),
            "real goal::edit must queue a disk write"
        );
    }
    ev.wait(|e| e.metas().map(|_| ()));
    assert_eq!(engine.inner.goal_of(&id).map(|g| g.checking), Some(true));
}

/// Opening a conversation that actually holds a queued message, an answered question, or an
/// answered cross-conversation (`Set::from`) question still releases/settles it and broadcasts
/// the updated `Conversations` list.
#[test]
fn opening_conversation_with_pending_queue_or_answered_question_still_emits() {
    let dir = tempfile::tempdir().unwrap();
    let rt = runtime();
    let (engine, mut ev) = engine(&rt, dir.path());
    let queued_id = engine.create().id;
    let answered_id = engine.create().id;
    let asker_id = engine.create().id;
    let from_id = engine.create().id;
    engine.inner.convs.lock().update(&queued_id, |m| {
        m.queue.push(crate::conversations::Queued::sent_by(
            crate::conversations::Out::text("queued text".into()),
            None,
        ));
    });
    let (set_n, _) = engine
        .inner
        .ask(
            &answered_id,
            vec![alpaa_core::Question {
                head: String::new(),
                text: "Proceed?".into(),
                context: String::new(),
                choices: Vec::new(),
                multi: false,
                secret: false,
                closed: false,
                blocks: false,
            }],
            None,
            false,
        )
        .unwrap();
    engine.inner.convs.lock().update(&answered_id, |m| {
        let q = &mut m
            .questions
            .iter_mut()
            .find(|s| s.n == set_n)
            .unwrap()
            .questions[0];
        q.answer = Some(crate::questions::Taken {
            answer: alpaa_core::Answer::Own("yes".into()),
            auto: false,
            told: false,
        });
    });
    let (from_n, _) = engine
        .inner
        .ask_from(
            &from_id,
            vec![alpaa_core::Question {
                head: String::new(),
                text: "Which branch?".into(),
                context: String::new(),
                choices: Vec::new(),
                multi: false,
                secret: false,
                closed: false,
                blocks: false,
            }],
            Some(crate::questions::Asker {
                chat: asker_id.clone(),
                list: "work".into(),
                item: Some(1),
            }),
        )
        .unwrap();
    engine.inner.convs.lock().update(&from_id, |m| {
        let q = &mut m
            .questions
            .iter_mut()
            .find(|s| s.n == from_n)
            .unwrap()
            .questions[0];
        q.answer = Some(crate::questions::Taken {
            answer: alpaa_core::Answer::Own("main".into()),
            auto: false,
            told: false,
        });
    });
    engine.inner.saver.flush();
    while ev.0.try_recv().is_ok() {}

    engine.open(&queued_id);
    ev.wait(|e| {
        e.metas()?
            .iter()
            .any(|m| m.id == queued_id && m.queue.is_empty())
            .then_some(())
    });

    engine.open(&answered_id);
    ev.wait(|e| {
        e.metas()?
            .iter()
            .any(|m| {
                m.id == answered_id
                    && m.questions
                        .iter()
                        .flat_map(|s| &s.questions)
                        .all(|q| q.answer.as_ref().is_some_and(|t| t.told))
            })
            .then_some(())
    });

    engine.open(&from_id);
    ev.wait(|e| {
        e.metas()?
            .iter()
            .any(|m| {
                m.id == from_id
                    && m.questions
                        .iter()
                        .flat_map(|s| &s.questions)
                        .all(|q| q.answer.as_ref().is_some_and(|t| t.told))
            })
            .then_some(())
    });
}

/// `read_commands_of` avoids repeating reads for fresh connectors and still reads a second
/// account connector opened in the same folder while `scanned` is warm.
#[test]
fn read_commands_of_short_circuits_fresh_and_reads_second_connector_when_warm() {
    let dir = tempfile::tempdir().unwrap();
    let rt = runtime();
    let (engine, _ev) = engine(&rt, dir.path());
    for id in ["acct-a", "acct-b"] {
        engine.add_connector(crate::config::ConnectorConfig {
            id: id.into(),
            kind: crate::config::ConnectorKind::AnthropicAccount,
            name: id.into(),
            key: None,
            base_url: None,
            config_dir: None,
            server: None,
            agent: None,
            cli: None,
            own_models: None,
        });
    }
    let seen: Arc<parking_lot::Mutex<Vec<String>>> = Arc::default();
    let seen_reader = Arc::clone(&seen);
    engine.read_commands(Arc::new(
        move |c: &crate::config::ConnectorConfig,
              _: &crate::config::Paths,
              _: Vec<std::path::PathBuf>| {
            seen_reader.lock().push(c.id.clone());
            Box::pin(async { Some(Ok(Vec::new())) })
        },
    ));

    let project = dir.path().join("proj");
    let c1 = engine.create_in(vec![project.clone()]).id;
    engine.set_pick(
        &c1,
        Pick {
            connector: "acct-a".into(),
            model: "demo".into(),
            effort: None,
            speed: None,
        },
    );
    until("first connector read did not run", || {
        seen.lock().as_slice() == ["acct-a"]
    });

    // Opening again within AGAIN short-circuits without spawning another read.
    engine.inner.read_commands_of(&c1);
    assert_eq!(seen.lock().as_slice(), ["acct-a"]);

    // While `scanned` is warm for `project`, a second conversation on `acct-b` still triggers
    // `acct-b`'s read via the per-conversation path.
    let c2 = engine.create_in(vec![project]).id;
    engine.set_pick(
        &c2,
        Pick {
            connector: "acct-b".into(),
            model: "demo".into(),
            effort: None,
            speed: None,
        },
    );
    until(
        "second connector read did not run while scanned was warm",
        || seen.lock().as_slice() == ["acct-a", "acct-b"],
    );
}

#[test]
fn runtime_updates_emit_incremental_metas_delta_not_full_list() {
    let dir = tempfile::tempdir().unwrap();
    let rt = runtime();
    let (engine, mut rx) = engine(&rt, dir.path());

    // Startup delivers one full snapshot.
    rx.wait(|e| matches!(e, EngineEvent::Conversations(_)).then_some(()));

    let c1 = engine.create().id;
    let first = rx.wait(|e| match e {
        EngineEvent::Metas { set, gone } if set.iter().any(|m| m.id == c1) => {
            Some((set.clone(), gone.clone()))
        }
        EngineEvent::Conversations(_) => panic!("unexpected full Conversations after startup"),
        _ => None,
    });
    assert_eq!(first.0.len(), 1);
    assert!(first.1.is_empty());

    let c2 = engine.create().id;
    let second = rx.wait(|e| match e {
        EngineEvent::Metas { set, gone } if set.iter().any(|m| m.id == c2) => {
            Some((set.clone(), gone.clone()))
        }
        EngineEvent::Conversations(_) => panic!("unexpected full Conversations on second create"),
        _ => None,
    });
    assert_eq!(second.0.len(), 1);
    assert_eq!(second.0[0].id, c2);
    assert!(second.1.is_empty());

    // Renaming c1 emits only c1, not c2.
    engine.rename(&c1, "Renamed".into());
    let renamed = rx.wait(|e| match e {
        EngineEvent::Metas { set, gone }
            if set.iter().any(|m| m.id == c1 && m.title == "Renamed") =>
        {
            Some((set.clone(), gone.clone()))
        }
        EngineEvent::Conversations(_) => panic!("unexpected full Conversations on rename"),
        _ => None,
    });
    assert_eq!(renamed.0.len(), 1);
    assert_eq!(renamed.0[0].id, c1);
    assert!(renamed.1.is_empty());
}

#[test]
fn parallel_conversations_load_handles_legacy_and_recovered_and_tracks_deltas() {
    use crate::conversations::{Conversations, fresh};
    use crate::saver::Saver;

    let dir = tempfile::tempdir().unwrap();
    let rt = runtime();
    let root = dir.path().join("conversations");
    std::fs::create_dir_all(&root).unwrap();

    // 67 normal conversations (>= PARALLEL_LOAD_MIN = 64 triggers parallel load).
    for i in 0..67 {
        let id = format!("conv-{i:03}");
        let sub = root.join(&id);
        std::fs::create_dir_all(&sub).unwrap();
        let meta = fresh(id, None, None, format!("Title {i}"), Vec::new());
        std::fs::write(sub.join("meta.json"), serde_json::to_vec(&meta).unwrap()).unwrap();
    }

    // 1 legacy conversation whose mode needs normalization to Full.
    let legacy_id = "conv-legacy".to_string();
    let legacy_dir = root.join(&legacy_id);
    std::fs::create_dir_all(&legacy_dir).unwrap();
    let mut legacy = fresh(legacy_id.clone(), None, None, "Legacy".into(), Vec::new());
    legacy.mode = Some(alpaa_core::Mode::Supervised);
    std::fs::write(
        legacy_dir.join("meta.json"),
        serde_json::to_vec(&legacy).unwrap(),
    )
    .unwrap();

    // 1 recovered conversation with damaged meta.json + lock.
    let damaged_id = "conv-damaged".to_string();
    let damaged_dir = root.join(&damaged_id);
    std::fs::create_dir_all(&damaged_dir).unwrap();
    std::fs::write(damaged_dir.join("lock"), b"1").unwrap();
    std::fs::write(damaged_dir.join("meta.json"), b"\0\0\0\0").unwrap();

    // 1 recovered conversation with missing meta.json + lock.
    let missing_id = "conv-missing".to_string();
    let missing_dir = root.join(&missing_id);
    std::fs::create_dir_all(&missing_dir).unwrap();
    std::fs::write(missing_dir.join("lock"), b"1").unwrap();

    let saver = Saver::new(rt.handle().clone());
    let mut convs = Conversations::load(&root, saver);
    assert_eq!(convs.list().len(), 70);
    assert_eq!(
        convs.get(&legacy_id).unwrap().mode,
        Some(alpaa_core::Mode::Full)
    );
    assert!(convs.get(&damaged_id).is_some());
    assert!(convs.get(&missing_id).is_some());
    let (set, gone) = convs.take_delta();
    assert!(set.is_empty());
    assert!(gone.is_empty());

    // Updating one conversation marks only that conversation dirty.
    convs.update("conv-000", |m| m.title = "Updated".into());
    let (set, gone) = convs.take_delta();
    assert_eq!(set.len(), 1);
    assert!(gone.is_empty());
    assert_eq!(set[0].id, "conv-000");
    assert_eq!(set[0].title, "Updated");
    let (set, gone) = convs.take_delta();
    assert!(set.is_empty());
    assert!(gone.is_empty());
}

#[test]
fn set_config_quiet_emits_empty_delta_when_no_conversation_changed() {
    let dir = tempfile::tempdir().unwrap();
    let rt = runtime();
    let (engine, mut rx) = engine(&rt, dir.path());

    rx.wait(|e| matches!(e, EngineEvent::Conversations(_)).then_some(()));
    // Drain any remaining startup events.
    while rx.0.try_recv().is_ok() {}

    engine.inner.set_config_quiet(|c| {
        c.theme = crate::config::ThemeChoice::Light;
    });
    engine.inner.emit_conversations();

    let (set_len, gone_len) = rx.wait(|e| match e {
        EngineEvent::Metas { set, gone } => Some((set.len(), gone.len())),
        _ => None,
    });
    assert_eq!(set_len, 0);
    assert_eq!(gone_len, 0);

    // Calling emit_conversations again with nothing dirty emits nothing.
    engine.inner.emit_conversations();
    while let Ok(ev) = rx.0.try_recv() {
        assert!(
            !matches!(
                ev,
                EngineEvent::Metas { .. } | EngineEvent::Conversations(_)
            ),
            "unexpected conversation event when nothing changed: {ev:?}"
        );
    }
}

#[test]
fn local_open_bypasses_saturated_background_open_queue_without_gate_hol_blocking() {
    let dir = tempfile::tempdir().unwrap();
    let rt = runtime();
    let (engine, mut rx) = engine(&rt, dir.path());

    rx.wait(|e| matches!(e, EngineEvent::Conversations(_)).then_some(()));
    let id = engine.create().id;

    // Hold every background open permit (simulating a bridge flood of hundreds of remote opens).
    let held = rt.block_on(async {
        let mut permits = Vec::new();
        for _ in 0..crate::chat::OPEN_CONCURRENCY {
            permits.push(
                Arc::clone(&engine.inner.open_permits)
                    .acquire_owned()
                    .await
                    .unwrap(),
            );
        }
        permits
    });

    // Queue a background open for the SAME conversation `id` first: it must wait on `open_permits`
    // without taking the per-conversation gate.
    let bg_inner = Arc::clone(&engine.inner);
    let bg_id = id.clone();
    let bg = rt.spawn(async move { bg_inner.chat(&bg_id).await.is_some() });
    // Let the background task reach `open_permits.acquire_owned().await`.
    std::thread::sleep(Duration::from_millis(30));

    // Now the desktop window (`Writer::LOCAL`) opens `id`: it must succeed immediately via
    // `urgent_open_permits` while all background permits remain held.
    engine.open(&id);
    rx.wait(|e| matches!(e, EngineEvent::Opened { id: got, .. } if got == &id).then_some(()));

    // Releasing the background permits lets the queued background open observe the already-open
    // chat and finish cleanly.
    drop(held);
    assert!(rt.block_on(bg).unwrap());
}

#[test]
fn duplicate_background_fork_opens_never_deadlock_and_writer_priority_isolates_clients() {
    let dir = tempfile::tempdir().unwrap();
    let rt = runtime();
    let (engine, mut rx) = engine(&rt, dir.path());

    rx.wait(|e| matches!(e, EngineEvent::Conversations(_)).then_some(()));
    let parent = engine.create().id;
    // Create an unforked branch pointing at `parent`.
    let branch = engine
        .inner
        .convs
        .lock()
        .create(
            None,
            Some(crate::conversations::Parent {
                id: parent.clone(),
                at: 0,
            }),
            "Branch".into(),
            Vec::new(),
        )
        .id;

    // Launch 12 concurrent background opens for the same unforked branch (> OPEN_CONCURRENCY = 8):
    // without releasing permits before awaiting `gate`, this permanently deadlocks when the active
    // opener drops its permit to recursively open `parent`.
    let tasks: Vec<_> = (0..12)
        .map(|_| {
            let inner = Arc::clone(&engine.inner);
            let bid = branch.clone();
            rt.spawn(async move { inner.chat(&bid).await.is_some() })
        })
        .collect();
    rt.block_on(async {
        tokio::time::timeout(Duration::from_secs(10), async {
            for t in tasks {
                assert!(t.await.unwrap());
            }
        })
        .await
        .expect("duplicate background fork opens deadlocked");
    });

    // A bulk remote writer spills onto Background past its urgent cap while a second interactive
    // remote writer (`a1pa-tui`) still receives Urgent priority.
    let bridge: crate::drafts::Writer = 1;
    let tui: crate::drafts::Writer = 2;
    let (p1, _g1) = engine.inner.open_priority_for(bridge);
    let (p2, _g2) = engine.inner.open_priority_for(bridge);
    let (p3, _g3) = engine.inner.open_priority_for(bridge);
    let (ptui, _gtui) = engine.inner.open_priority_for(tui);
    assert_eq!(p1, crate::chat::OpenPriority::Urgent);
    assert_eq!(p2, crate::chat::OpenPriority::Urgent);
    assert_eq!(p3, crate::chat::OpenPriority::Background);
    assert_eq!(ptui, crate::chat::OpenPriority::Urgent);
}
