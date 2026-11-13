//! Where a conversation changed model or account, kept with it: the user's picks and the
//! automatic switch's moves (`alpaa_engine::marks`).

use crate::common;
use std::time::Duration;

use alpaa_core::{End, Stop};
use alpaa_engine::config::ConnectorKind;
use alpaa_engine::marks::Mark;
use common::*;
use futures::FutureExt;

fn marks(engine: &alpaa_engine::Engine, id: &str) -> Vec<Mark> {
    engine
        .conversations()
        .into_iter()
        .find(|m| m.id == id)
        .map(|m| m.marks)
        .unwrap_or_default()
}

/// Two picks between two messages make one mark, before the message sent next; it is still
/// there after a restart.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_change_of_model_is_kept_before_the_message_sent_on_it() {
    let dir = tempfile::tempdir().unwrap();
    let (engine, mut rx) = engine(
        dir.path(),
        vec![
            ("a", ConnectorKind::AnthropicApi, Fake::new(ok("from a"))),
            ("b", ConnectorKind::OpenaiApi, Fake::new(ok("from b"))),
        ],
    );
    let id = engine.create().id;
    engine.set_pick(&id, pick("a", "other"));
    assert!(marks(&engine, &id).is_empty(), "nothing said yet");
    engine.set_pick(&id, pick("a", "m"));
    engine.send(&id, "hello".into());
    until(&mut rx, Duration::from_secs(20), replied).await;
    until(&mut rx, Duration::from_secs(20), idle).await;

    engine.set_pick(&id, pick("a", "n"));
    engine.set_pick(&id, pick("b", "x"));
    let want = vec![Mark {
        at: 2,
        from: ("a".into(), "m".into()),
        to: ("b".into(), "x".into()),
        why: String::new(),
    }];
    assert_eq!(marks(&engine, &id), want);
    engine.send(&id, "next".into());
    until(&mut rx, Duration::from_secs(20), replied).await;
    assert_eq!(marks(&engine, &id), want, "the message sent was message 2");
    engine.shutdown();
    drop(engine);

    let (engine, _rx) = start(dir.path(), &[]);
    assert_eq!(marks(&engine, &id), want);
    engine.shutdown();
}

/// The automatic switch's moves are kept with their reasons, before the reply they moved.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_switch_keeps_where_it_moved_and_why() {
    let dir = tempfile::tempdir().unwrap();
    let signed_out = || |_c: Call| async { End::failed(Stop::Auth, "Please log in.") }.boxed();
    let (engine, mut rx) = engine(
        dir.path(),
        vec![
            (
                "acct",
                ConnectorKind::AnthropicAccount,
                Fake::new(signed_out()),
            ),
            ("gpt", ConnectorKind::OpenaiApi, Fake::new(ok("from gpt"))),
        ],
    );
    engine.set_config(|c| {
        c.switch.enabled = true;
        // The user's order; keys let in, as the last resort.
        c.switch.strategy = alpaa_engine::Strategy::MyOrder;
        c.switch.order = vec!["acct".into(), "gpt".into()];
        c.switch.paid = c.switch.order.clone();
    });
    let id = engine.create().id;
    engine.send(&id, "hello".into());
    until(&mut rx, Duration::from_secs(20), replied).await;
    let kept = marks(&engine, &id);
    assert_eq!(kept.len(), 1, "{kept:?}");
    assert_eq!(kept[0].at, 1, "after the message, before the reply");
    assert_eq!(kept[0].from.0, "acct");
    assert_eq!(kept[0].to.0, "gpt");
    assert!(!kept[0].by_user());
    engine.shutdown();
}
