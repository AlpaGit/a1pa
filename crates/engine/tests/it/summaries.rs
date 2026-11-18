//! Turns waiting on summaries: compactors signed out, retrying or silent (docs/MEMORY.md §4.4).

use crate::common;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use alpaa_core::{End, Event, Stop};
use alpaa_engine::config::ConnectorKind;
use alpaa_engine::{EngineEvent, FailureKind, Link, TurnState};
use common::*;
use futures::FutureExt;

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_compactor_signed_out_is_not_asked_again_until_it_reconnects() {
    let dir = tempfile::tempdir().unwrap();
    let cheap = Fake::compacting(ok("unused"), |_c| {
        async { End::failed(Stop::Auth, "Please log in.") }.boxed()
    });
    let main = Fake::new(ok("answered"));
    let (engine, mut rx) = engine(
        dir.path(),
        vec![
            ("main", ConnectorKind::AnthropicApi, main.clone()),
            ("cheap", ConnectorKind::AnthropicAccount, cheap.clone()),
        ],
    );
    engine.set_config(|c| c.compactor = vec![pick("cheap", "haiku")]);
    let meta = engine.create();
    let long = "a long question about the plan ".repeat(40);
    let signed_out = |engine: &alpaa_engine::Engine| {
        engine
            .connectors()
            .iter()
            .any(|c| c.config.id == "cheap" && c.link == Link::Disconnected)
    };
    engine.send(&meta.id, long.clone());
    until(&mut rx, Duration::from_secs(20), idle).await;
    // The first summary asked it (summaries run side by side: those asked before its answer
    // came may have too); once it is known signed out, it is asked no more.
    let start = Instant::now();
    while !signed_out(&engine) {
        assert!(
            start.elapsed() < Duration::from_secs(20),
            "never signed out"
        );
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    let asked = cheap.compacted.load(Ordering::SeqCst);
    assert!(asked >= 1);
    for _ in 0..2 {
        engine.send(&meta.id, long.clone());
        until(&mut rx, Duration::from_secs(20), idle).await;
    }
    // The turn's own model wrote the summaries from then on.
    assert_eq!(cheap.compacted.load(Ordering::SeqCst), asked);
    assert!(main.compacted.load(Ordering::SeqCst) >= 2);
    assert!(signed_out(&engine));
    engine.reconnected("cheap");
    engine.send(&meta.id, long.clone());
    let start = Instant::now();
    while cheap.compacted.load(Ordering::SeqCst) <= asked {
        assert!(start.elapsed() < Duration::from_secs(20), "not asked again");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    engine.shutdown();
}

// On a paused clock: how long the hand-over took is the engine's own time, never the machine's
// load.
#[tokio::test(start_paused = true)]
async fn a_turn_takes_the_fallback_compactor_at_the_first_retry() {
    let dir = tempfile::tempdir().unwrap();
    // `down` fails at once; `busy` says it will retry, then waits until stopped.
    let down = Fake::compacting(ok("unused"), |_c| {
        async { End::failed(Stop::Down, "unavailable") }.boxed()
    });
    let busy = Fake::compacting(ok("unused"), |c| {
        async move {
            let _ = c.events.send(Event::Retry {
                why: "overloaded".into(),
                wait_ms: 60_000,
            });
            c.stop.cancelled().await;
            End::failed(Stop::Lost, "stopped")
        }
        .boxed()
    });
    let main = Fake::new(ok("answered"));
    let (engine, mut rx) = engine(
        dir.path(),
        vec![
            ("main", ConnectorKind::AnthropicApi, main.clone()),
            ("down", ConnectorKind::AnthropicApi, down),
            ("busy", ConnectorKind::AnthropicApi, busy.clone()),
        ],
    );
    // The turn waits on a summary `down` failed: its next try, urgent, goes to `busy`, whose
    // first retry hands it to the turn's own model at once.
    engine.set_config(|c| c.compactor = vec![pick("down", "m"), pick("busy", "m")]);
    let meta = engine.create();
    engine.send(&meta.id, "a long question about the plan ".repeat(40));
    until(&mut rx, Duration::from_secs(20), idle).await;
    engine.send(&meta.id, "and then?".into());
    let start = tokio::time::Instant::now();
    until(&mut rx, Duration::from_secs(20), replied).await;
    // Well within the memory's own hedge (30 s): the first retry handed the node over.
    assert!(
        start.elapsed() < Duration::from_millis(1500),
        "{:?}",
        start.elapsed()
    );
    assert!(busy.compacted.load(Ordering::SeqCst) >= 1);
    engine.shutdown();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_stop_while_the_memory_settles_gives_the_message_back() {
    let dir = tempfile::tempdir().unwrap();
    // Summaries never come: the second turn settles until stopped.
    let a = Fake::compacting(ok("answered"), |c| {
        async move {
            c.stop.cancelled().await;
            End::failed(Stop::Lost, "stopped")
        }
        .boxed()
    });
    let (engine, mut rx) = engine(
        dir.path(),
        vec![("a", ConnectorKind::AnthropicApi, a.clone())],
    );
    let meta = engine.create();
    engine.send(&meta.id, "a long question about the plan ".repeat(40));
    until(&mut rx, Duration::from_secs(20), idle).await;
    engine.send(&meta.id, "and then?".into());
    until(&mut rx, Duration::from_secs(20), |e| {
        matches!(
            e,
            EngineEvent::Turn {
                state: TurnState::Settling,
                ..
            }
        )
    })
    .await;
    let state = engine.debug_state();
    let row = state
        .conversations
        .iter()
        .find(|c| c.id == meta.id)
        .unwrap();
    assert!(row.busy && !row.call_running);
    assert!(row.memory.waiting_before.is_some());
    assert!(row.memory.pending.leaves > 0);
    assert!(row.memory.pending.building_leaves > 0);
    engine.stop(&meta.id);
    let evs = until(
        &mut rx,
        Duration::from_secs(20),
        |e| matches!(e, EngineEvent::Draft { text, .. } if text == "and then?"),
    )
    .await;
    assert!(evs.iter().any(idle));
    assert_eq!(a.calls.load(Ordering::SeqCst), 1);
    engine.shutdown();
}

// On a paused clock: the summary awaited is tried again after a pause of seconds.
#[tokio::test(start_paused = true)]
async fn a_turn_whose_summaries_cannot_come_says_why_and_goes_once_repaired() {
    let dir = tempfile::tempdir().unwrap();
    let online = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let o = online.clone();
    // The account's summaries fail signed out until it is signed in again.
    let a = Fake::compacting(ok("answered"), move |_c| {
        let on = o.load(Ordering::SeqCst);
        async move {
            if on {
                End::ok("a short summary line")
            } else {
                End::failed(Stop::Auth, "Please log in.")
            }
        }
        .boxed()
    });
    let (engine, mut rx) = engine(dir.path(), vec![("a", ConnectorKind::AnthropicAccount, a)]);
    let meta = engine.create();
    engine.send(&meta.id, "a long question about the plan ".repeat(40));
    until(&mut rx, Duration::from_secs(20), idle).await;
    engine.send(&meta.id, "and then?".into());
    // Never stuck on "memory…": the reason shows, the message stays queued.
    let evs = until(&mut rx, Duration::from_secs(20), |e| {
        failure(e, FailureKind::Auth)
    })
    .await;
    assert!(!evs.iter().any(replied));
    until(&mut rx, Duration::from_secs(20), idle).await;
    online.store(true, Ordering::SeqCst);
    engine.reconnected("a");
    until(&mut rx, Duration::from_secs(20), replied).await;
    engine.shutdown();
}
