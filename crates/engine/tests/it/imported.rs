//! An imported conversation: opened and read without a call, its import summarized from the
//! first message written in it, never in the way of that message's turn (docs/MEMORY.md §9).

use crate::common;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use alpaa_core::{End, Kind, Stop};
use alpaa_engine::EngineEvent;
use alpaa_engine::config::ConnectorKind;
use alpaa_engine::import::What;
use common::*;
use futures::FutureExt;
use serde_json::json;

/// A Claude export holding one chat of long messages (each needs a summary call).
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
async fn an_imported_conversation_is_summarized_from_its_first_message_without_waiting() {
    let dir = tempfile::tempdir().unwrap();
    // Summaries never come: a turn that waited on the import would never be answered. The turn
    // answers once they are under way (or says it came first).
    let asked = Arc::new(AtomicUsize::new(0));
    let (a, t) = (asked.clone(), asked.clone());
    let main = Fake::compacting(
        move |c: Call| {
            let t = t.clone();
            async move {
                let start = Instant::now();
                while t.load(Ordering::SeqCst) == 0 && start.elapsed() < Duration::from_secs(20) {
                    tokio::time::sleep(Duration::from_millis(10)).await;
                }
                match t.load(Ordering::SeqCst) {
                    0 => reply(&c.events, "answered before any summary"),
                    _ => reply(&c.events, "answered"),
                }
            }
            .boxed()
        },
        move |c| {
            a.fetch_add(1, Ordering::SeqCst);
            async move {
                c.stop.cancelled().await;
                End::failed(Stop::Lost, "stopped")
            }
            .boxed()
        },
    );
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
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(main.compacted.load(Ordering::SeqCst), 0);
    assert_eq!(main.calls.load(Ordering::SeqCst), 0);
    assert_eq!(engine.snapshot(&id).unwrap().building, 0);

    // The first message: the import's summaries start, and the turn is answered meanwhile.
    engine.send(&id, "and now?".into());
    let evs = until(&mut rx, Duration::from_secs(15), replied).await;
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
    assert!(asked.load(Ordering::SeqCst) >= 1);
    assert_eq!(main.calls.load(Ordering::SeqCst), 1);
    assert!(engine.snapshot(&id).unwrap().building >= 1);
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
