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
