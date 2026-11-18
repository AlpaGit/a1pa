//! What an account offers, and its identity.

use std::sync::Arc;
use std::time::Duration;

use alpaa_connectors::{Offer, OfferedModel};
use alpaa_core::Event;

use super::tests::{account, engine};
use super::*;
use crate::config::Paths;

/// A reader that tells one window and the account signed in as `who`.
fn signed_in(who: &'static str, used: f32) -> PlanReader {
    Arc::new(move |_: &ConnectorConfig, _: &Paths, _: Duration| {
        Box::pin(async move {
            Some(Ok(PlanLimits {
                plan: Some("max".into()),
                windows: vec![Event::Window {
                    name: "five_hour".into(),
                    used,
                    resets_in: Some(3_600),
                }],
                offer: Some(Offer {
                    identity: Some(who.into()),
                    models: vec![OfferedModel {
                        id: "opus".into(),
                        model: "claude-opus-5-5".into(),
                        name: "Opus 5.5".into(),
                        about: String::new(),
                        efforts: vec!["low".into(), "high".into()],
                        default_effort: None,
                        speeds: vec![alpaa_connectors::OfferedSpeed::bare("fast")],
                    }],
                    commands: Vec::new(),
                }),
                resets: None,
            }))
        })
    })
}

/// A reader whose reads fail.
fn failing() -> PlanReader {
    Arc::new(|_: &ConnectorConfig, _: &Paths, _: Duration| {
        Box::pin(async { Some(Err("the usage service did not answer".to_string())) })
    })
}

/// Fresh usage is not a model catalogue. The picker's gesture must fetch the actual names
/// and newly offered families without waiting for another usage pass or generating a turn.
#[tokio::test(start_paused = true)]
async fn opening_an_accounts_picker_reads_its_missing_catalogue() {
    crate::tests_without_disk_flush();
    let dir = tempfile::tempdir().unwrap();
    let engine = engine(dir.path());
    for id in ["busy-one", "busy-two"] {
        engine.add_connector(ConnectorConfig {
            id: id.into(),
            ..account()
        });
    }
    engine
        .inner
        .usage
        .lock()
        .window_read("acct", "five_hour", 0.42, Some(3_600));
    let reads = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let count = Arc::clone(&reads);
    let entered = Arc::new(tokio::sync::Semaphore::new(0));
    let release = Arc::new(tokio::sync::Semaphore::new(0));
    let (started, proceed) = (Arc::clone(&entered), Arc::clone(&release));
    engine.read_plans(Arc::new(move |connector, _, every| {
        assert_eq!(
            every,
            Duration::ZERO,
            "fresh windows cannot postpone the missing catalogue"
        );
        if connector.id != "acct" {
            let (started, proceed) = (Arc::clone(&started), Arc::clone(&proceed));
            return Box::pin(async move {
                started.add_permits(1);
                proceed.acquire().await.unwrap().forget();
                Some(Ok(PlanLimits::default()))
            });
        }
        count.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        Box::pin(async {
            Some(Ok(PlanLimits {
                offer: Some(Offer {
                    models: vec![OfferedModel {
                        id: "fable".into(),
                        model: "claude-fable-5-2".into(),
                        name: "Fable 5.2".into(),
                        ..Default::default()
                    }],
                    ..Default::default()
                }),
                ..Default::default()
            }))
        })
    }));
    engine.models_touched("busy-one");
    engine.models_touched("busy-two");
    tokio::time::timeout(Duration::from_secs(20), entered.acquire_many(2))
        .await
        .unwrap()
        .unwrap()
        .forget();
    for _ in 0..4 {
        engine.models_touched("acct");
    }
    // Drain the gestures into the occupied read queue before either permit is released.
    tokio::time::sleep(Duration::from_millis(1)).await;
    release.add_permits(2);
    // Paused time advances after ready tasks have drained, including the queued gestures.
    tokio::time::sleep(Duration::from_millis(1)).await;
    let view = engine
        .connectors()
        .into_iter()
        .find(|v| v.config.id == "acct")
        .unwrap();
    let offered = crate::connect::Offering::of(&view);
    assert_eq!(offered.models(), ["fable"]);
    assert_eq!(offered.label("fable", ""), "Fable 5.2");
    engine.models_touched("acct");
    engine.models_touched("not-configured");
    tokio::task::yield_now().await;
    assert_eq!(reads.load(std::sync::atomic::Ordering::SeqCst), 1);
    engine.shutdown();
}

#[tokio::test(flavor = "multi_thread")]
async fn an_accounts_offer_is_kept_and_another_account_starts_from_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let engine = engine(dir.path());
    let inner = engine.inner.clone();
    let c = account();
    assert!(engine.offer("acct").is_none(), "nothing read yet");
    inner.plans.set(signed_in("one@example.com", 0.7)).ok();
    inner.read_plan(&c, Duration::ZERO).await;
    let offer = engine.offer("acct").expect("the offer read");
    assert_eq!(offer.identity.as_deref(), Some("one@example.com"));
    assert_eq!(
        offer.model("claude-opus-5-5").map(|m| m.efforts.len()),
        Some(2)
    );
    let u = inner.usage.lock().current("acct");
    assert_eq!(u.identity.as_deref(), Some("one@example.com"));
    assert_eq!(u.windows["five_hour"].used, 0.7);

    // A model's own window, then another account signed in behind the same connector: what was
    // the first one's goes, and only what is read of the new one shows.
    inner
        .usage
        .lock()
        .window("acct", "seven_day_opus", 0.9, Some(3_600));
    let mut usage = inner.usage.lock();
    let changed = usage.offer(
        "acct",
        Offer {
            identity: Some("two@example.com".into()),
            ..Offer::default()
        },
    );
    assert!(changed);
    let u = usage.current("acct");
    assert!(u.windows.is_empty(), "{:?}", u.windows);
    assert_eq!(u.plan, None);
    assert_eq!(u.identity.as_deref(), Some("two@example.com"));
    // The same account read again changes nothing.
    assert!(!usage.offer(
        "acct",
        Offer {
            identity: Some("two@example.com".into()),
            ..Offer::default()
        },
    ));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_failed_read_leaves_the_last_values_on_show() {
    let dir = tempfile::tempdir().unwrap();
    let engine = engine(dir.path());
    let inner = engine.inner.clone();
    let c = account();
    inner
        .usage
        .lock()
        .window_read("acct", "five_hour", 0.42, Some(3_600));
    inner.plans.set(failing()).ok();
    inner.read_plan(&c, Duration::ZERO).await;
    let view = engine
        .connectors()
        .into_iter()
        .find(|v| v.config.id == "acct")
        .expect("the connector");
    let (name, w) = view.usage.top_window(now_ms()).expect("still shown");
    assert_eq!((name, w.used), ("five_hour", 0.42));
}

/// A session that expired while the machine rested: its read at rest fails, and the account
/// waits for its next call (which its CLI refreshes the session for) instead of being set
/// aside: still signed in, and read again only later.
#[tokio::test(flavor = "multi_thread")]
async fn an_expired_session_at_rest_waits_for_the_next_call() {
    let dir = tempfile::tempdir().unwrap();
    let engine = engine(dir.path());
    let inner = engine.inner.clone();
    let c = account();
    inner.link("acct", crate::Link::Connected);
    inner
        .plans
        .set(Arc::new(|_: &ConnectorConfig, _: &Paths, _: Duration| {
            Box::pin(async { Some(Err("OAuth token has expired".to_string())) })
        }))
        .ok();
    assert_eq!(inner.due_accounts(None).len(), 1, "never read: due");
    inner.read_plan(&c, Duration::ZERO).await;
    assert_eq!(engine.connectors()[0].link, crate::Link::Connected);
    assert!(
        inner.due_accounts(None).is_empty(),
        "a failed read waits before the next"
    );
}
