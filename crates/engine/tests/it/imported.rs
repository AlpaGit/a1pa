//! Reading and continuing an imported chat, and discovering the folders a CLI worked in.

use crate::common;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use alpaa_core::Kind;
use alpaa_engine::EngineEvent;
use alpaa_engine::config::ConnectorKind;
use alpaa_engine::import::What;
use common::*;
use serde_json::json;

/// A Claude export holding one chat of long messages.
fn export(path: &std::path::Path) {
    let said = |sender: &str, k: u32| {
        json!({
            "sender": sender,
            "created_at": format!("2026-01-02T03:04:{k:02}Z"),
            "text": "",
            "content": [{ "type": "text", "text": format!("step {k}: {}", "the plan in detail ".repeat(80)) }],
        })
    };
    let chats = json!([{
        "uuid": "k-1", "name": "The plan", "created_at": "2026-01-02T03:04:00Z",
        "chat_messages": (0..4).map(|k| said(if k % 2 == 0 { "human" } else { "assistant" }, k)).collect::<Vec<_>>(),
    }]);
    std::fs::write(path, serde_json::to_vec(&chats).unwrap()).unwrap();
}

async fn until_true(within: Duration, what: &str, done: impl Fn() -> bool) {
    let start = Instant::now();
    while !done() {
        assert!(start.elapsed() < within, "{what}");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_imported_conversation_can_be_read_and_continued() {
    let dir = tempfile::tempdir().unwrap();
    let main = Fake::new(ok("answered"));
    let (engine, mut rx) = engine(
        dir.path(),
        vec![("main", ConnectorKind::AnthropicApi, main.clone())],
    );
    engine.set_import_home(dir.path().join("home"));
    let file = dir.path().join("conversations.json");
    export(&file);
    engine.import(What::File(file));
    until_true(Duration::from_secs(20), "imported", || {
        engine.conversations().iter().any(|m| m.src.is_some()) && {
            let v = engine.import_view();
            v.running.is_none() && v.queued.is_empty() && v.last.is_some()
        }
    })
    .await;
    let id = engine
        .conversations()
        .into_iter()
        .find(|m| m.src.is_some())
        .unwrap()
        .id;

    // Opened and read: no call.
    engine.open(&id);
    let evs = until(
        &mut rx,
        Duration::from_secs(20),
        |e| matches!(e, EngineEvent::Opened { id: i, .. } if *i == id),
    )
    .await;
    let count = evs
        .iter()
        .find_map(|e| match e {
            EngineEvent::Opened { count, .. } => Some(*count),
            _ => None,
        })
        .unwrap();
    assert_eq!(count, 5, "a note and four messages");
    engine.load(&id, 0, count);
    until(
        &mut rx,
        Duration::from_secs(20),
        |e| matches!(e, EngineEvent::Messages { roots, .. } if roots.len() == 5),
    )
    .await;
    assert_eq!(main.calls.load(Ordering::SeqCst), 0);
    engine.send(&id, "and now?".into());
    let evs = until(&mut rx, Duration::from_secs(20), replied).await;
    let said: Vec<&str> = evs
        .iter()
        .filter_map(|e| match e {
            EngineEvent::Logged { roots, .. } => Some(roots),
            _ => None,
        })
        .flatten()
        .filter(|r| r.kind == Kind::Agent)
        .map(|r| r.text.as_str())
        .collect();
    assert_eq!(said, ["answered"]);
    assert_eq!(main.calls.load(Ordering::SeqCst), 1);
    let turn = &main.turn_asks()[0];
    let past = turn.tools.as_ref().unwrap().past();
    assert!(past.iter().any(|m| !m.user && m.text.contains("step 3:")));
    engine.shutdown();
}

/// The folders a CLI worked in are told by the engine to every front end; a demo engine (a
/// capture) tells its own, never the user's sessions.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_demo_tells_its_own_folders_worked_in() {
    let dir = tempfile::tempdir().unwrap();
    let (engine, mut rx) = engine(dir.path(), vec![]);
    alpaa_engine::demo::seed(&engine, "empty");
    let told = until(
        &mut rx,
        Duration::from_secs(20),
        |e| matches!(e, EngineEvent::Worked(f) if !f.is_empty()),
    )
    .await;
    let Some(EngineEvent::Worked(folders)) = told.last() else {
        panic!("the folders told");
    };
    let names: Vec<_> = folders.iter().filter_map(|f| f.file_name()).collect();
    assert_eq!(names, ["shop", "scraper"], "{folders:?}");
    assert_eq!(engine.worked(), *folders);
    engine.shutdown();
}
