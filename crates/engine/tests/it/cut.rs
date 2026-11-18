//! A turn cut by a restart (a crash, a quit): what the next start does with it when its coding
//! agent waited on the user, and when resuming turns is off (docs/MEMORY.md §7, AGENTS.md §3).

use crate::common;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use alpaa_core::{End, Kind, Stop};
use alpaa_engine::config::{ConnectorKind, Paths};
use alpaa_engine::resume::CUT;
use alpaa_engine::{Engine, EngineEvent};
use common::*;
use futures::FutureExt;
use tokio::sync::mpsc::UnboundedReceiver;

/// Waits for `file` to hold `text` (it reaches the disk on its own, with no shutdown).
async fn on_disk(file: &Path, text: &str) {
    let start = Instant::now();
    while !std::fs::read_to_string(file).is_ok_and(|t| t.contains(text)) {
        assert!(
            start.elapsed() < Duration::from_secs(20),
            "{text} never reached the disk"
        );
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

/// A conversation whose turn is cut, as by a crash, while its coding agent waits on the user
/// (`asking`) or runs; then the next launch, on a copy of what that left (`settings`: a line put
/// first in its settings file), with `next` as its connector.
async fn cut(settings: &str, legacy: bool, next: &Arc<Fake>) -> Cut {
    let dir = tempfile::tempdir().unwrap();
    let project = dir.path().join("proj");
    std::fs::create_dir_all(&project).unwrap();
    let first = Fake::new(hangs);
    let (crashed, mut rx) = engine(
        dir.path(),
        vec![("acct", ConnectorKind::AnthropicAccount, first)],
    );
    let meta = crashed.create_in(vec![project]);
    crashed.send(&meta.id, "clean the build".into());
    until(&mut rx, Duration::from_secs(20), running).await;
    let paths = Paths::in_dir(dir.path());
    on_disk(&paths.data.join("waits.json"), r#""cut":true"#).await;
    // Kept apart from the crashed run, which still holds its locks.
    let after = tempfile::tempdir().unwrap();
    copy_unlocked(dir.path(), after.path());
    if legacy {
        let waits = Paths::in_dir(after.path()).data.join("waits.json");
        let mut kept: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&waits).unwrap()).unwrap();
        kept[&meta.id]["asked"] = serde_json::to_value([alpaa_core::Approval {
            id: "p1".into(),
            need: alpaa_core::Need::Command,
            tool: "Bash".into(),
            what: "make clean".into(),
            why: None,
            input: serde_json::json!({}),
            covers: Default::default(),
        }])
        .unwrap();
        std::fs::write(waits, serde_json::to_vec(&kept).unwrap()).unwrap();
    }
    let config = Paths::in_dir(after.path()).config;
    let was = std::fs::read_to_string(&config).unwrap_or_default();
    std::fs::write(&config, format!("{settings}\n{was}")).unwrap();
    let (engine, rx) = engine(
        after.path(),
        vec![("acct", ConnectorKind::AnthropicAccount, Arc::clone(next))],
    );
    Cut {
        engine,
        rx,
        id: meta.id,
        _crashed: (crashed, dir, after),
    }
}

/// The next launch after a cut: its engine and events, the conversation, and what the crashed
/// run holds (its engine and both folders), kept until the test ends. Bound first where it is
/// taken apart, so it is dropped last: the next launch's engine lets its folder go before the
/// folder goes, even when the test fails before it shuts down.
struct Cut {
    engine: Engine,
    rx: UnboundedReceiver<EngineEvent>,
    id: String,
    _crashed: (Engine, tempfile::TempDir, tempfile::TempDir),
}

fn hangs(c: Call) -> futures::future::BoxFuture<'static, End> {
    async move {
        c.stop.cancelled().await;
        End::failed(Stop::Lost, "stopped")
    }
    .boxed()
}

/// The notes logged in conversation `id`, as its messages show them.
async fn notes(engine: &Engine, rx: &mut UnboundedReceiver<EngineEvent>, id: &str) -> Vec<String> {
    engine.load(id, 0, 100);
    let evs = until(rx, Duration::from_secs(20), |e| {
        matches!(e, EngineEvent::Messages { .. })
    })
    .await;
    evs.iter()
        .filter_map(|e| match e {
            EngineEvent::Messages { roots, .. } => Some(roots),
            _ => None,
        })
        .flatten()
        .filter(|r| r.kind == Kind::Note)
        .map(|r| r.text.clone())
        .collect()
}

/// Resuming turned off, a cut turn stays cut: its line, no call.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn with_resuming_off_a_cut_turn_stays_cut() {
    let next = Fake::new(ok("done"));
    let Cut {
        _crashed,
        engine,
        mut rx,
        id,
    } = cut("resume_turns = false", false, &next).await;
    until(
        &mut rx,
        Duration::from_secs(20),
        |e| matches!(e, EngineEvent::Logged { roots, .. } if roots.iter().any(|r| r.text == CUT)),
    )
    .await;
    assert!(next.turn_asks().is_empty(), "nothing restarts by itself");
    assert_eq!(notes(&engine, &mut rx, &id).await, [CUT]);
    engine.shutdown();
    _crashed.0.shutdown();
}

/// A pending permission from an older build cannot hold the resumed Full access turn.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_legacy_approval_resumes_without_a_permission_card() {
    let next = Fake::new(ok("done"));
    let Cut {
        _crashed,
        engine,
        mut rx,
        id,
    } = cut("", true, &next).await;
    let events = until(&mut rx, Duration::from_secs(20), replied).await;
    assert!(
        !events
            .iter()
            .any(|e| matches!(e, EngineEvent::Approval { .. }))
    );
    assert_eq!(
        next.turn_asks()[0]
            .tools
            .as_ref()
            .unwrap()
            .work()
            .unwrap()
            .mode,
        alpaa_core::Mode::Full
    );
    assert!(
        notes(&engine, &mut rx, &id)
            .await
            .contains(&alpaa_engine::resume::NOTE.to_string())
    );
    shut_down(engine).await;
    shut_down(_crashed.0).await;
}
