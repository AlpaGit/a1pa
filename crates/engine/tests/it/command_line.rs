//! The command line's waits (`alpaa_engine::command_line`): a conversation rests once nothing it
//! holds leads to another turn, not at the first end of a turn, and the reply said is its last
//! turn's, never the one of the turn a message was queued behind.

use crate::common;
use std::sync::Arc;
use std::time::{Duration, Instant};

use alpaa_engine::config::ConnectorKind;
use common::*;
use futures::FutureExt;
use tokio::sync::Notify;

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_message_queued_behind_a_turn_is_waited_on_until_its_own_reply() {
    let dir = tempfile::tempdir().unwrap();
    // The first turn works until let go; the one the queued message opens answers at once.
    let go = Arc::new(Notify::new());
    let held = Arc::clone(&go);
    let fake = Fake::new(move |c: Call| {
        let held = Arc::clone(&held);
        async move {
            if turn_text(&c.ask).contains("two") {
                return reply(&c.events, "second");
            }
            held.notified().await;
            reply(&c.events, "first")
        }
        .boxed()
    });
    let (engine, _rx) = engine(dir.path(), vec![("a", ConnectorKind::AnthropicApi, fake)]);
    let id = engine.create().id;
    engine.send(&id, "one".into());
    let before = engine.cli_reply(&id, None).await.unwrap().count;
    engine.send(&id, "two".into());
    let read = engine.cli_reply(&id, Some(before)).await.unwrap();
    assert!(!read.rest, "a turn at work and a message queued");
    // The first turn ends: the queued message's turn follows, and only then does it rest.
    go.notify_one();
    let end = Instant::now() + Duration::from_secs(20);
    let read = loop {
        let read = engine.cli_reply(&id, Some(before)).await.unwrap();
        if read.rest {
            break read;
        }
        assert!(Instant::now() < end, "at rest in time");
        tokio::time::sleep(Duration::from_millis(5)).await;
    };
    assert_eq!(read.text, "second");
    assert!(read.opened, "its last turn began at the queued message");
    assert!(!read.asks && !read.waiting && !read.jobs);
    engine.shutdown();
}
