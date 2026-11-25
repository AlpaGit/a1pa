//! Connectors as the turns meet them: the automatic switch, usage limits and thresholds, keys
//! and connectors added, requests rejected (docs/CONNECTORS.md §4 and §5).

use crate::common;
use std::sync::atomic::Ordering;
use std::time::Duration;

use alpaa_core::{End, Pick, Stop};
use alpaa_engine::config::ConnectorKind;
use alpaa_engine::{EngineEvent, FailureKind, Link, TurnState};
use common::*;
use futures::FutureExt;

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_switch_moves_to_the_same_model_of_the_next_account_never_to_none() {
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
            ("api", ConnectorKind::AnthropicApi, Fake::new(signed_out())),
            ("gpt", ConnectorKind::OpenaiApi, Fake::new(ok("from gpt"))),
        ],
    );
    engine.set_config(|c| {
        c.default_pick = Some(Pick {
            connector: "acct".into(),
            model: "opus".into(),
            effort: Some("high".into()),
            speed: Some("ultrafast".into()),
        });
        c.switch.enabled = true;
        // The user's order; keys let in, as the last resort.
        c.switch.strategy = alpaa_engine::Strategy::MyOrder;
        c.switch.order = vec!["acct".into(), "api".into(), "gpt".into()];
        c.switch.paid = c.switch.order.clone();
    });
    let meta = engine.create();
    engine.send(&meta.id, "hello".into());
    let evs = until(&mut rx, Duration::from_secs(20), replied).await;
    let switched: Vec<(String, String)> = evs
        .iter()
        .filter_map(|e| match e {
            EngineEvent::Switched { from, to, .. } => Some((from.clone(), to.clone())),
            _ => None,
        })
        .collect();
    assert_eq!(
        switched,
        vec![("acct".into(), "api".into()), ("api".into(), "gpt".into())]
    );
    // Across families: the target's default model (never none), the effort it takes, no speed
    // it lacks.
    let now = engine
        .conversations()
        .into_iter()
        .find(|m| m.id == meta.id)
        .and_then(|m| m.pick)
        .unwrap();
    assert_eq!(now.connector, "gpt");
    let gpt = engine.config().connector("gpt").cloned().unwrap();
    assert_eq!(now.model, alpaa_engine::connect::default_model(&gpt));
    assert_eq!(now.effort.as_deref(), Some("high"));
    assert_eq!(now.speed, None);
    engine.shutdown();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_account_alias_maps_to_the_api_model_of_its_range() {
    let dir = tempfile::tempdir().unwrap();
    let api = Fake::new(ok("from the api"));
    let (engine, mut rx) = engine(
        dir.path(),
        vec![
            (
                "acct",
                ConnectorKind::AnthropicAccount,
                Fake::new(|_c| async { End::failed(Stop::Auth, "Please log in.") }.boxed()),
            ),
            ("api", ConnectorKind::AnthropicApi, api.clone()),
        ],
    );
    engine.set_config(|c| {
        c.default_pick = Some(Pick {
            connector: "acct".into(),
            model: "sonnet".into(),
            effort: Some("high".into()),
            speed: Some("fast".into()),
        });
        c.switch.enabled = true;
        // The user's order; keys let in, as the last resort.
        c.switch.strategy = alpaa_engine::Strategy::MyOrder;
        c.switch.order = vec!["acct".into(), "api".into()];
        c.switch.paid = c.switch.order.clone();
    });
    let meta = engine.create();
    engine.send(&meta.id, "hello".into());
    until(&mut rx, Duration::from_secs(20), replied).await;
    let p = api.turn_asks()[0].pick.clone();
    // Sonnet runs at one speed only: "fast" is dropped, the effort kept.
    assert_eq!(p.model, "claude-sonnet-5-5");
    assert_eq!(p.effort.as_deref(), Some("high"));
    assert_eq!(p.speed, None);
    engine.shutdown();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn two_connectors_at_their_limit_never_hand_a_turn_back_and_forth() {
    let dir = tempfile::tempdir().unwrap();
    // Both told with room (an account whose windows say nothing is never a target).
    seed_usage(dir.path(), &[("a", 0.5, 0.5), ("b", 0.5, 0.5)]);
    let a = Fake::new(at_limit(3600));
    let b = Fake::new(at_limit(3600));
    let (engine, mut rx) = engine(
        dir.path(),
        vec![
            ("a", ConnectorKind::AnthropicAccount, a.clone()),
            ("b", ConnectorKind::AnthropicAccount, b.clone()),
        ],
    );
    engine.set_config(|c| {
        c.switch.enabled = true;
        // The user's order; keys let in, as the last resort.
        c.switch.strategy = alpaa_engine::Strategy::MyOrder;
        c.switch.order = vec!["a".into(), "b".into()];
        c.switch.paid = c.switch.order.clone();
    });
    let meta = engine.create();
    engine.send(&meta.id, "hello".into());
    let evs = until(&mut rx, Duration::from_secs(20), |e| {
        matches!(
            e,
            EngineEvent::Turn {
                state: TurnState::Waiting { limit: true, .. },
                ..
            }
        )
    })
    .await;
    assert!(evs.iter().any(|e| failure(e, FailureKind::Limit)));
    during(&mut rx, Duration::from_millis(500)).await;
    assert_eq!(
        (
            a.calls.load(Ordering::SeqCst),
            b.calls.load(Ordering::SeqCst)
        ),
        (1, 1)
    );
    // The picker shows both at their limit.
    assert!(engine.connectors().iter().all(|c| c.limited.is_some()));
    engine.shutdown();
}

// On the paused clock, which the limits' clock follows in a test: the reset a second away comes
// as the test's time reaches it.
#[tokio::test(start_paused = true)]
async fn without_the_switch_the_queue_goes_on_its_own_once_the_limit_resets() {
    let dir = tempfile::tempdir().unwrap();
    let a = Fake::new(|c: Call| {
        async move {
            if c.n == 1 {
                at_limit(1)(c).await
            } else {
                reply(&c.events, "after the reset")
            }
        }
        .boxed()
    });
    let (engine, mut rx) = engine(dir.path(), vec![("a", ConnectorKind::AnthropicAccount, a)]);
    let meta = engine.create();
    engine.send(&meta.id, "hello".into());
    let evs = until(&mut rx, Duration::from_secs(20), |e| {
        matches!(
            e,
            EngineEvent::Turn {
                state: TurnState::Waiting {
                    limit: true,
                    until: Some(_),
                    ..
                },
                ..
            }
        )
    })
    .await;
    assert!(evs.iter().any(|e| failure(e, FailureKind::Limit)));
    let start = tokio::time::Instant::now();
    until(&mut rx, Duration::from_secs(20), replied).await;
    assert!(
        start.elapsed() >= Duration::from_millis(900),
        "asked before the reset"
    );
    shut_down(engine).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn yesterdays_spending_never_passes_todays_threshold() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join("data")).unwrap();
    std::fs::write(
        dir.path().join("data").join("usage.json"),
        r#"{"a":{"day":"2000-01-01","today_micros":99000000,"total_micros":99000000}}"#,
    )
    .unwrap();
    let a = Fake::new(ok("from a"));
    let b = Fake::new(ok("from b"));
    let (engine, mut rx) = engine(
        dir.path(),
        vec![
            ("a", ConnectorKind::AnthropicApi, a.clone()),
            ("b", ConnectorKind::AnthropicApi, b),
        ],
    );
    engine.set_config(|c| {
        c.switch.enabled = true;
        // The user's order; keys let in, as the last resort.
        c.switch.strategy = alpaa_engine::Strategy::MyOrder;
        c.switch.order = vec!["a".into(), "b".into()];
        c.switch.paid = c.switch.order.clone();
        c.switch.daily_micros.insert("a".into(), 1_000_000);
    });
    assert_eq!(engine.connectors()[0].usage.today_micros, 0);
    assert_eq!(engine.connectors()[0].usage.total_micros, 99_000_000);
    let meta = engine.create();
    engine.send(&meta.id, "hello".into());
    let evs = until(&mut rx, Duration::from_secs(20), replied).await;
    assert!(
        !evs.iter()
            .any(|e| matches!(e, EngineEvent::Switched { .. }))
    );
    assert_eq!(a.calls.load(Ordering::SeqCst), 1);
    engine.shutdown();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_connector_added_answers_what_waited() {
    let dir = tempfile::tempdir().unwrap();
    let a = Fake::new(ok("at last"));
    let (engine, mut rx) = start(dir.path(), &[("a", a)]);
    let meta = engine.create();
    engine.send(&meta.id, "hello".into());
    until(&mut rx, Duration::from_secs(20), |e| {
        failure(e, FailureKind::NoConnector)
    })
    .await;
    engine.add_connector(conn("a", ConnectorKind::AnthropicApi));
    until(&mut rx, Duration::from_secs(20), replied).await;
    engine.shutdown();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_new_key_answers_what_waited_on_the_old_one() {
    let dir = tempfile::tempdir().unwrap();
    let a = Fake::new(|c: Call| {
        async move {
            if c.n == 1 {
                End::failed(Stop::Auth, "invalid x-api-key")
            } else {
                reply(&c.events, "with the new key")
            }
        }
        .boxed()
    });
    let (engine, mut rx) = engine(dir.path(), vec![("a", ConnectorKind::AnthropicApi, a)]);
    let meta = engine.create();
    engine.send(&meta.id, "hello".into());
    until(&mut rx, Duration::from_secs(20), |e| {
        failure(e, FailureKind::Auth)
    })
    .await;
    assert_eq!(engine.connectors()[0].link, Link::Disconnected);
    engine.set_config(|c| c.connectors[0].key = Some("k2".into()));
    // What was known of the old key is void.
    assert_eq!(engine.connectors()[0].link, Link::Unknown);
    until(&mut rx, Duration::from_secs(20), replied).await;
    until(&mut rx, Duration::from_secs(20), idle).await;
    assert_eq!(engine.connectors()[0].link, Link::Connected);
    engine.shutdown();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_rejected_request_is_shown_once_and_asked_again_on_another_model() {
    let dir = tempfile::tempdir().unwrap();
    let a =
        Fake::new(|_c| async { End::failed(Stop::Fail, "HTTP 404: model: m not found") }.boxed());
    let b = Fake::new(ok("from b"));
    let (engine, mut rx) = engine(
        dir.path(),
        vec![
            ("a", ConnectorKind::AnthropicApi, a.clone()),
            ("b", ConnectorKind::AnthropicApi, b.clone()),
        ],
    );
    let meta = engine.create();
    engine.send(&meta.id, "hello".into());
    let evs = until(&mut rx, Duration::from_secs(20), idle).await;
    let shown: Vec<String> = evs
        .iter()
        .filter_map(|e| match e {
            EngineEvent::Failure { failure, .. } if failure.kind == FailureKind::Refused => {
                Some(failure.text.clone())
            }
            _ => None,
        })
        .collect();
    assert_eq!(shown, vec!["HTTP 404: model: m not found"]);
    during(&mut rx, Duration::from_millis(500)).await;
    assert_eq!(a.calls.load(Ordering::SeqCst), 1, "asked again in a loop");
    engine.set_pick(&meta.id, pick("b", "m2"));
    until(&mut rx, Duration::from_secs(20), replied).await;
    assert!(turn_text(&b.turn_asks()[0]).ends_with("hello"));
    engine.shutdown();
}

/// An account the user picks by hand stays, the switch on and the preferred one free, until it
/// reaches its own line: the switch never moves back to the preferred one over that choice. Then
/// it moves on as usual.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_pick_made_by_hand_stays_until_its_own_line() {
    let dir = tempfile::tempdir().unwrap();
    let a = Fake::new(ok("from a"));
    let b = Fake::new(ok("from b"));
    let (engine, mut rx) = engine(
        dir.path(),
        vec![
            ("a", ConnectorKind::AnthropicApi, a.clone()),
            ("b", ConnectorKind::AnthropicApi, b.clone()),
        ],
    );
    engine.set_config(|c| {
        c.switch.enabled = true;
        // The user's order; keys let in, as the last resort.
        c.switch.strategy = alpaa_engine::Strategy::MyOrder;
        c.switch.order = vec!["a".into(), "b".into()];
        c.switch.paid = c.switch.order.clone();
    });
    let meta = engine.create();
    engine.set_pick(&meta.id, pick("b", "claude-sonnet-5-5"));
    engine.send(&meta.id, "hello".into());
    let evs = until(&mut rx, Duration::from_secs(20), replied).await;
    assert!(
        !evs.iter()
            .any(|e| matches!(e, EngineEvent::Switched { .. })),
        "moved back to the preferred one over the user's choice"
    );
    assert_eq!((a.turn_asks().len(), b.turn_asks().len()), (0, 1));
    // Its own line reached (anything spent today): the switch moves on.
    engine.set_config(|c| {
        c.switch.daily_micros.insert("b".into(), 0);
    });
    engine.send(&meta.id, "again".into());
    let evs = until(&mut rx, Duration::from_secs(20), replied).await;
    assert!(
        evs.iter().any(
            |e| matches!(e, EngineEvent::Switched { from, to, .. } if from == "b" && to == "a")
        )
    );
    assert_eq!(a.turn_asks().len(), 1);
    engine.shutdown();
}

/// A reply the output limit stopped time and again: what it wrote stands, the turn says so,
/// never as a refusal, and the account answered (it stays connected).
#[tokio::test(start_paused = true)]
async fn a_reply_stopped_by_its_output_limit_stands_and_is_no_refusal() {
    let dir = tempfile::tempdir().unwrap();
    let long = Fake::new(|c: Call| {
        async move {
            let _ = c.events.send(alpaa_core::Event::Entry {
                kind: alpaa_core::Kind::Agent,
                text: "A reply that filled the output limit.".into(),
            });
            End::failed(Stop::Cut, "stopped: max_tokens")
        }
        .boxed()
    });
    let (engine, mut rx) = engine(dir.path(), vec![("api", ConnectorKind::AnthropicApi, long)]);
    let meta = engine.create();
    engine.send(&meta.id, "Write it all.".into());
    let evs = until(&mut rx, Duration::from_secs(20), |e| {
        matches!(e, EngineEvent::Failure { .. })
    })
    .await;
    let Some(EngineEvent::Failure { failure, .. }) = evs.last() else {
        panic!("no failure: {evs:?}");
    };
    assert_eq!(failure.kind, FailureKind::Cut);
    assert!(evs.iter().any(replied), "what it wrote is logged");
    until(&mut rx, Duration::from_secs(20), idle).await;
    let links: Vec<Link> = engine.connectors().iter().map(|c| c.link).collect();
    assert_eq!(links, [Link::Connected]);
    engine.shutdown();
}

/// A failure nothing tells apart is said as unknown, and asked again on its own, as an outage.
#[tokio::test(start_paused = true)]
async fn a_failure_nothing_tells_apart_is_said_unknown_and_asked_again() {
    let dir = tempfile::tempdir().unwrap();
    let odd = Fake::new(|c: Call| {
        async move {
            if c.n == 1 {
                End::failed(Stop::Unknown, "exit status 7")
            } else {
                reply(&c.events, "answered")
            }
        }
        .boxed()
    });
    let (engine, mut rx) = engine(dir.path(), vec![("api", ConnectorKind::AnthropicApi, odd)]);
    let meta = engine.create();
    engine.send(&meta.id, "Hello.".into());
    let evs = until(&mut rx, Duration::from_secs(20), |e| {
        failure(e, FailureKind::Unknown)
    })
    .await;
    assert!(!evs.iter().any(|e| failure(e, FailureKind::Down)));
    until(&mut rx, Duration::from_secs(600), replied).await;
    engine.shutdown();
}

/// A conversation that chose no effort level follows the default of the model it is moved to:
/// the call there gets that model's level by its name, and nothing is written in its stead.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_switch_keeps_no_effort_chosen() {
    let dir = tempfile::tempdir().unwrap();
    let signed_out = || |_c: Call| async { End::failed(Stop::Auth, "Please log in.") }.boxed();
    let gpt = Fake::new(ok("from gpt"));
    let (engine, mut rx) = engine(
        dir.path(),
        vec![
            ("api", ConnectorKind::AnthropicApi, Fake::new(signed_out())),
            ("gpt", ConnectorKind::OpenaiApi, gpt.clone()),
        ],
    );
    engine.set_config(|c| {
        c.default_pick = Some(Pick {
            connector: "api".into(),
            model: "claude-opus-5-5".into(),
            effort: None,
            speed: None,
        });
        c.switch.enabled = true;
        // The user's order; keys let in, as the last resort.
        c.switch.strategy = alpaa_engine::Strategy::MyOrder;
        c.switch.order = vec!["api".into(), "gpt".into()];
        c.switch.paid = c.switch.order.clone();
    });
    let meta = engine.create();
    engine.send(&meta.id, "hello".into());
    until(&mut rx, Duration::from_secs(20), replied).await;
    let now = engine
        .conversations()
        .into_iter()
        .find(|m| m.id == meta.id)
        .and_then(|m| m.pick)
        .unwrap();
    assert_eq!(now.connector, "gpt");
    assert_eq!(now.effort, None, "the conversation still chose none");
    let sent = gpt.turn_asks()[0].pick.effort.clone();
    assert!(sent.is_some(), "a real level went with the call");
    engine.shutdown();
}

/// Two accounts signed in as one identity are one account: the switch never goes from one to
/// the other, whose windows are the same, however their figures were last told.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_switch_never_moves_to_the_same_account_behind_another_connector() {
    let dir = tempfile::tempdir().unwrap();
    let now = chrono::Utc::now().timestamp_millis();
    let told = |id: &str, used: f32| {
        let w = |hours: i64| serde_json::json!({"used": used, "resets_at": now + hours * 3_600_000, "seen_at": now});
        (
            id.to_string(),
            serde_json::json!({
                "identity": "moi@exemple.fr",
                "windows": {"five_hour": w(3), "seven_day": w(90)},
            }),
        )
    };
    let book: serde_json::Map<String, serde_json::Value> =
        [told("a", 0.95), told("b", 0.1)].into_iter().collect();
    std::fs::create_dir_all(dir.path().join("data")).unwrap();
    std::fs::write(
        dir.path().join("data").join("usage.json"),
        serde_json::to_vec(&book).unwrap(),
    )
    .unwrap();
    let a = Fake::new(ok("from a"));
    let b = Fake::new(ok("from b"));
    let (engine, mut rx) = engine(
        dir.path(),
        vec![
            ("a", ConnectorKind::AnthropicAccount, a.clone()),
            ("b", ConnectorKind::AnthropicAccount, b.clone()),
        ],
    );
    engine.set_config(|c| c.switch.enabled = true);
    let meta = engine.create();
    engine.send(&meta.id, "hello".into());
    let evs = until(&mut rx, Duration::from_secs(20), replied).await;
    assert!(
        !evs.iter()
            .any(|e| matches!(e, EngineEvent::Switched { .. }))
    );
    assert_eq!(
        (
            a.calls.load(Ordering::SeqCst),
            b.calls.load(Ordering::SeqCst)
        ),
        (1, 0)
    );
    engine.shutdown();
}
