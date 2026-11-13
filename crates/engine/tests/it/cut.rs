//! A turn cut by a restart (a crash, a quit): what the next start does with it when its coding
//! agent waited on the user, and when resuming turns is off (docs/MEMORY.md §7, AGENTS.md §3).

use crate::common;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use alpaa_core::{Approval, Decision, End, Kind, Need, Stop};
use alpaa_engine::config::{ConnectorKind, Paths};
use alpaa_engine::resume::{CUT, NOTE};
use alpaa_engine::{Engine, EngineEvent};
use common::*;
use futures::FutureExt;
use tokio::sync::mpsc::UnboundedReceiver;

fn approval(id: &str) -> Approval {
    Approval {
        id: id.into(),
        need: Need::Command,
        tool: "Bash".into(),
        what: "make clean".into(),
        why: None,
        input: serde_json::json!({"command": "make clean"}),
        covers: Default::default(),
    }
}

/// A call that asks to run a command, waits on the user (or for its stop), and replies with
/// the answer.
fn asks() -> Arc<Fake> {
    Fake::new(|c: Call| {
        async move {
            let tools = c.ask.tools.clone().expect("our tools");
            let decision = tokio::select! {
                d = tools.approve(approval("p1")) => d,
                _ = c.stop.cancelled() => return End::failed(Stop::Lost, "stopped"),
            };
            reply(&c.events, &format!("{decision:?}"))
        }
        .boxed()
    })
}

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
async fn cut(asking: bool, settings: &str, next: &Arc<Fake>) -> Cut {
    let dir = tempfile::tempdir().unwrap();
    let project = dir.path().join("proj");
    std::fs::create_dir_all(&project).unwrap();
    let first = if asking { asks() } else { Fake::new(hangs) };
    let (crashed, mut rx) = engine(
        dir.path(),
        vec![("acct", ConnectorKind::AnthropicAccount, first)],
    );
    let meta = crashed.create_in(vec![project]);
    crashed.send(&meta.id, "clean the build".into());
    if asking {
        until(&mut rx, Duration::from_secs(20), |e| {
            matches!(e, EngineEvent::Approval { .. })
        })
        .await;
    } else {
        until(&mut rx, Duration::from_secs(20), running).await;
    }
    let paths = Paths::in_dir(dir.path());
    on_disk(
        &paths.data.join("waits.json"),
        if asking {
            r#""asked""#
        } else {
            r#""cut":true"#
        },
    )
    .await;
    // Kept apart from the crashed run, which still holds its locks.
    let after = tempfile::tempdir().unwrap();
    copy_unlocked(dir.path(), after.path());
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

/// Cut while the agent waited on the user, the turn does not go on by itself: the same
/// approval is asked again; allowed, the turn goes on, and the same request in it is not asked
/// twice.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_turn_cut_while_asking_asks_again_and_goes_on_once_allowed() {
    let next = asks();
    let Cut {
        _crashed,
        engine,
        mut rx,
        id,
    } = cut(true, "", &next).await;
    let seen = until(&mut rx, Duration::from_secs(20), |e| {
        matches!(e, EngineEvent::Approval { .. })
    })
    .await;
    let Some(EngineEvent::Approval { id: on, approval }) = seen.last() else {
        unreachable!()
    };
    assert_eq!((on, approval.what.as_str()), (&id, "make clean"));
    assert!(next.turn_asks().is_empty(), "nothing goes on by itself");
    engine.answer(&id, "p1", Decision::Allow);
    let mut seen = until(&mut rx, Duration::from_secs(20), replied).await;
    seen.extend(until(&mut rx, Duration::from_secs(20), idle).await);
    let asks = next.turn_asks();
    assert_eq!(asks.len(), 1, "resumed once");
    assert_eq!(turn_text(&asks[0]), format!("{HEAD}{NOTE}"));
    let asked: Vec<_> = seen
        .iter()
        .filter(|e| matches!(e, EngineEvent::Approval { .. }))
        .collect();
    assert!(asked.is_empty(), "asked twice: {asked:?}");
    engine.shutdown();
    _crashed.0.shutdown();
}

/// Refused, the turn stays cut, and says so.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_turn_cut_while_asking_stays_cut_once_refused() {
    let next = asks();
    let Cut {
        _crashed,
        engine,
        mut rx,
        id,
    } = cut(true, "", &next).await;
    until(&mut rx, Duration::from_secs(20), |e| {
        matches!(e, EngineEvent::Approval { .. })
    })
    .await;
    engine.answer(&id, "p1", Decision::Deny);
    until(
        &mut rx,
        Duration::from_secs(20),
        |e| matches!(e, EngineEvent::Logged { roots, .. } if roots.iter().any(|r| r.text == CUT)),
    )
    .await;
    assert!(next.turn_asks().is_empty());
    assert_eq!(notes(&engine, &mut rx, &id).await, [CUT]);
    engine.shutdown();
    _crashed.0.shutdown();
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
    } = cut(false, "resume_turns = false", &next).await;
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

/// A stop while the approval is asked again takes it back: the turn stays cut, nothing goes.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_stop_takes_back_an_approval_asked_again() {
    let next = asks();
    let Cut {
        _crashed,
        engine,
        mut rx,
        id,
    } = cut(true, "", &next).await;
    until(&mut rx, Duration::from_secs(20), |e| {
        matches!(e, EngineEvent::Approval { .. })
    })
    .await;
    engine.stop(&id);
    // Both told, in either order: the approval taken back, and the turn's cut note.
    let (mut taken, mut noted) = (false, false);
    until(&mut rx, Duration::from_secs(20), |e| {
        taken |= matches!(
            e,
            EngineEvent::Approved { approval, decision: None, .. } if approval == "p1"
        );
        noted |=
            matches!(e, EngineEvent::Logged { roots, .. } if roots.iter().any(|r| r.text == CUT));
        taken && noted
    })
    .await;
    engine.answer(&id, "p1", Decision::Allow);
    assert_eq!(notes(&engine, &mut rx, &id).await, [CUT]);
    assert!(next.turn_asks().is_empty(), "taken back, never resumed");
    engine.shutdown();
    _crashed.0.shutdown();
}
