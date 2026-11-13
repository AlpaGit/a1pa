//! When a turn began, as the engine says it on each of its states (`EngineEvent::Turn`): the
//! waiting line counts from there in every interface (`waiting::at_work`).

use crate::common;
use std::time::Duration;

use alpaa_engine::config::ConnectorKind;
use alpaa_engine::{Began, EngineEvent, TurnState};
use common::*;

/// What each state of conversation `id` said of its turn's start, in order.
fn starts(events: &[EngineEvent], id: &str) -> Vec<(TurnState, Option<Began>)> {
    events
        .iter()
        .filter_map(|e| match e {
            EngineEvent::Turn {
                id: i,
                state,
                began,
            } if i == id => Some((state.clone(), *began)),
            _ => None,
        })
        .collect()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn each_turn_says_when_it_began_and_its_end_says_which_turn_ended() {
    let dir = tempfile::tempdir().unwrap();
    let (engine, mut rx) = engine(
        dir.path(),
        vec![("a", ConnectorKind::AnthropicApi, Fake::new(ok("hi")))],
    );
    let meta = engine.create();
    engine.send(&meta.id, "hello".into());
    let first = starts(
        &until(&mut rx, Duration::from_secs(20), idle).await,
        &meta.id,
    );
    // Every state of the turn says the same start, opened by the message sent; its end too.
    let began = first.first().and_then(|(_, b)| *b).expect("a start");
    assert_eq!(began.opener, Some(0));
    assert!(first.iter().all(|(_, b)| *b == Some(began)), "{first:?}");
    assert_eq!(first.last().map(|(s, _)| s.clone()), Some(TurnState::Idle));
    // The next message begins another turn, opened by it.
    engine.send(&meta.id, "again".into());
    let second = starts(
        &until(&mut rx, Duration::from_secs(20), idle).await,
        &meta.id,
    );
    let next = second.first().and_then(|(_, b)| *b).expect("a start");
    assert!(
        next.opener > began.opener && next.at >= began.at,
        "{next:?}"
    );
    assert!(second.iter().all(|(_, b)| *b == Some(next)), "{second:?}");
    engine.shutdown();
}
