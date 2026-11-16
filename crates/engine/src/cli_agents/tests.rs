use std::sync::Arc;
use std::time::Duration;

use alpaa_core::{Kind, Subagent};

use crate::config::Paths;
use crate::{Engine, EngineEvent, Options};

/// A completion immediately followed by resumption and late output preserves request order,
/// every counter and exactly one thread, both in the inspector and on disk.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn native_traffic_survives_late_completion_and_resumption() {
    let dir = tempfile::tempdir().unwrap();
    let (engine, _rx) = Engine::start_on(
        tokio::runtime::Handle::current(),
        Options {
            paths: Paths::in_dir(dir.path()),
            factory: Arc::new(|_, _| None),
            pricer: Arc::new(|_, _| 0),
            features: Default::default(),
        },
    );
    let id = engine.create().id;
    let told = |s| engine.inner.cli_agent_told(&id, s);
    told(Subagent::Started {
        call: "child".into(),
        what: "Find parser".into(),
        kind: String::new(),
        task: String::new(),
        parent: None,
        background: false,
        cli: "Claude Code",
    });
    let usage = |input, output, request, completed| Subagent::Usage {
        call: "child".into(),
        model: "sonnet".into(),
        usage: alpaa_core::Usage {
            input,
            output,
            ..Default::default()
        },
        request,
        completed,
    };
    told(usage(1000, 0, true, false));
    told(Subagent::Ended {
        call: "child".into(),
        ok: true,
    });
    told(usage(0, 80, false, true));
    told(Subagent::Resumed {
        call: "child".into(),
        task: "Continue".into(),
        background: true,
    });
    told(usage(1200, 20, true, true));
    told(Subagent::Ended {
        call: "child".into(),
        ok: true,
    });
    let file = dir
        .path()
        .join("data/conversations")
        .join(&id)
        .join("agents/child.zst");
    let started = std::time::Instant::now();
    loop {
        if let Some((head, _)) = std::fs::read(&file)
            .ok()
            .and_then(|b| alpaa_memory::store::agents::decode(&b))
            && let Some(model) = head.traffic.first()
            && model.traffic.usage.output == 100
        {
            let t = model.traffic;
            assert_eq!(
                (t.requests, t.first, t.last, t.incomplete),
                (2, 1000, 1200, 0)
            );
            assert_eq!(t.usage.input, 2200);
            break;
        }
        assert!(
            started.elapsed() < Duration::from_secs(20),
            "late counters were not persisted"
        );
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    let rows = engine.cli_agents(&id).await;
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].traffic[0].traffic.usage.output, 100);
}

/// A subagent's thread is told as it grows, held while it runs, then kept beside its
/// conversation once it ends, read back whole; the conversation's journal never holds it.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_subagents_thread_is_told_then_kept_beside_its_conversation() {
    let dir = tempfile::tempdir().unwrap();
    let (engine, mut rx) = Engine::start_on(
        tokio::runtime::Handle::current(),
        Options {
            paths: Paths::in_dir(dir.path()),
            factory: Arc::new(|_, _| None),
            pricer: Arc::new(|_, _| 0),
            features: Default::default(),
        },
    );
    let id = engine.create().id;
    let told = |s| engine.inner.cli_agent_told(&id, s);
    told(Subagent::Started {
        call: "toolu_01".into(),
        what: "Find the parser".into(),
        kind: "Explore".into(),
        task: "Where is the parser?".into(),
        parent: None,
        background: false,
        cli: "Claude Code",
    });
    told(Subagent::Entry {
        call: "toolu_01".into(),
        kind: Kind::Agent,
        text: "In src/parser.rs.".into(),
    });
    // Running: its row and its thread as it stands.
    let rows = engine.cli_agents(&id).await;
    assert_eq!(rows.len(), 1);
    assert_eq!(
        (rows[0].what.as_str(), rows[0].ended),
        ("Find the parser", None)
    );
    let thread = engine.cli_agent(&id, "toolu_01").await.unwrap();
    let texts: Vec<_> = thread
        .entries
        .iter()
        .map(|e| (e.kind, e.text.as_str()))
        .collect();
    assert_eq!(
        texts,
        [
            (Kind::User, "Where is the parser?"),
            (Kind::Agent, "In src/parser.rs.")
        ]
    );
    told(Subagent::Ended {
        call: "toolu_01".into(),
        ok: true,
    });
    // Ended: readable at once (still held until its file is written), then read back from it.
    let ended = engine.cli_agent(&id, "toolu_01").await.unwrap();
    assert!(ended.agent.ok && ended.agent.ended.is_some());
    let file = dir
        .path()
        .join("data/conversations")
        .join(&id)
        .join("agents/toolu_01.zst");
    let start = std::time::Instant::now();
    while !file.exists() && start.elapsed() < Duration::from_secs(20) {
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    let kept = engine.cli_agent(&id, "toolu_01").await.unwrap();
    assert_eq!(kept.entries, thread.entries);
    assert!(kept.agent.ok && kept.agent.ended.is_some());
    assert_eq!(
        engine.cli_agents(&id).await,
        std::slice::from_ref(&kept.agent)
    );
    assert!(engine.cli_agent(&id, "../meta").await.is_none());
    // Told to the interfaces: its row as it started and as it ended, and its entry.
    let mut seen = Vec::new();
    while let Ok(ev) = rx.try_recv() {
        match ev {
            EngineEvent::CliAgent { agent, .. } => seen.push(format!("row {}", agent.ok)),
            EngineEvent::CliAgentEntry { entry, n, .. } => {
                seen.push(format!("entry {n} {}", entry.text))
            }
            _ => {}
        }
    }
    assert_eq!(seen, ["row false", "entry 1 In src/parser.rs.", "row true"]);
    // Given more to do: read back from its file, it runs again in the background, its thread
    // going on, then kept anew.
    told(Subagent::Resumed {
        call: "toolu_01".into(),
        task: "And the lexer?".into(),
        background: true,
    });
    let again = engine.cli_agent(&id, "toolu_01").await.unwrap();
    assert!(again.agent.background && again.agent.ended.is_none());
    assert_eq!(again.entries.len(), 3);
    assert_eq!(again.entries[2].text, "And the lexer?");
    told(Subagent::Ended {
        call: "toolu_01".into(),
        ok: true,
    });
    let start = std::time::Instant::now();
    loop {
        let rows = engine.cli_agents(&id).await;
        let kept = alpaa_memory::store::agents::decode(&std::fs::read(&file).unwrap()).unwrap();
        if kept.1.len() == 3 && rows.iter().all(|r| r.ended.is_some()) {
            break;
        }
        assert!(start.elapsed() < Duration::from_secs(20), "never kept anew");
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
}

/// A subagent still running when the engine lets the folder go is kept all the same, as failed.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_running_subagent_is_kept_when_the_engine_leaves() {
    let dir = tempfile::tempdir().unwrap();
    let (engine, _rx) = Engine::start_on(
        tokio::runtime::Handle::current(),
        Options {
            paths: Paths::in_dir(dir.path()),
            factory: Arc::new(|_, _| None),
            pricer: Arc::new(|_, _| 0),
            features: Default::default(),
        },
    );
    let id = engine.create().id;
    engine.inner.cli_agent_told(
        &id,
        Subagent::Started {
            call: "toolu_02".into(),
            what: "Run the tests".into(),
            kind: String::new(),
            task: "Run cargo test.".into(),
            parent: None,
            background: true,
            cli: "Claude Code",
        },
    );
    engine.shutdown();
    let file = dir
        .path()
        .join("data/conversations")
        .join(&id)
        .join("agents/toolu_02.zst");
    let (head, entries) =
        alpaa_memory::store::agents::decode(&std::fs::read(file).unwrap()).unwrap();
    assert_eq!(head.ending, alpaa_memory::store::agents::Ending::Failed);
    assert_eq!(entries[0].text, "Run cargo test.");
}
