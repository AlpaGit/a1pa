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

/// A reader that tells the account signed in, with model `model` or, its list not answered, none.
fn listing(model: Arc<std::sync::Mutex<Option<&'static str>>>) -> PlanReader {
    Arc::new(move |_: &ConnectorConfig, _: &Paths, _: Duration| {
        let listed = *model.lock().unwrap();
        Box::pin(async move {
            Some(Ok(PlanLimits {
                offer: Some(Offer {
                    identity: Some("one@example.com".into()),
                    models: listed
                        .map(|id| OfferedModel {
                            id: id.into(),
                            model: id.into(),
                            ..Default::default()
                        })
                        .into_iter()
                        .collect(),
                    ..Offer::default()
                }),
                ..PlanLimits::default()
            }))
        })
    })
}

/// An account at work tells its windows through its calls. A first read whose model list did not
/// answer must not leave the kind's catalog in its picker for the whole run, and a later one
/// that tells none must not forget the models told.
#[tokio::test(flavor = "multi_thread")]
async fn a_busy_accounts_models_are_read_again_until_told_and_then_kept() {
    crate::tests_without_disk_flush();
    let dir = tempfile::tempdir().unwrap();
    let engine = engine(dir.path());
    let inner = engine.inner.clone();
    let c = account();
    let model = Arc::new(std::sync::Mutex::new(None));
    inner.plans.set(listing(Arc::clone(&model))).ok();
    let models = || {
        engine
            .offer("acct")
            .map(|o| o.models.iter().map(|m| m.id.clone()).collect::<Vec<_>>())
            .unwrap_or_default()
    };
    // The floor since the last read has passed, and a call has just told the windows.
    let later = || {
        inner.cadence.tried(
            "acct",
            now_ms() - cadence::FLOOR_MS - 1,
            Some((0, cadence::FLOOR_MS)),
        );
        inner
            .usage
            .lock()
            .window_read("acct", "five_hour", 0.3, Some(3_600));
    };

    inner.read_plan(&c, cadence::FLOOR).await;
    assert!(models().is_empty(), "its list did not answer");

    *model.lock().unwrap() = Some("gpt-new");
    later();
    inner.read_plan(&c, cadence::FLOOR).await;
    assert_eq!(models(), ["gpt-new"]);

    *model.lock().unwrap() = None;
    inner.read_plan(&c, Duration::ZERO).await;
    assert_eq!(
        models(),
        ["gpt-new"],
        "a list that did not answer says nothing"
    );
    engine.shutdown();
}

/// The periodic pass, for an account at work whose first read told no models: its calls tell
/// fresh windows all the time, and its catalogue is read again all the same, at its pace.
#[tokio::test(flavor = "multi_thread")]
async fn the_pass_reads_a_busy_accounts_missing_catalogue() {
    crate::tests_without_disk_flush();
    let dir = tempfile::tempdir().unwrap();
    let engine = engine(dir.path());
    let inner = engine.inner.clone();
    let c = account();
    inner
        .plans
        .set(listing(Arc::new(std::sync::Mutex::new(None))))
        .ok();
    inner.read_plan(&c, cadence::FLOOR).await;
    assert!(engine.offer("acct").is_some_and(|o| o.models.is_empty()));
    // Its next read was due a while ago, and a call has just told the windows.
    inner.cadence.tried(
        "acct",
        now_ms() - cadence::FLOOR_MS - 1,
        Some((0, cadence::FLOOR_MS)),
    );
    inner
        .usage
        .lock()
        .window_read("acct", "five_hour", 0.3, Some(3_600));
    let due: Vec<String> = inner.due_accounts(None).into_iter().map(|c| c.id).collect();
    assert_eq!(due, ["acct"], "the catalogue is still missing");
    engine.shutdown();
}

/// A restart shows an account's models as the last run's read told them, before any read of
/// this run, and still reads its catalogue this run, even with windows its calls told lately; a
/// read whose list did not answer leaves them on show and asks again.
#[tokio::test(flavor = "multi_thread")]
async fn a_restart_shows_the_last_runs_models_and_reads_them_again() {
    crate::tests_without_disk_flush();
    let dir = tempfile::tempdir().unwrap();
    let c = account();
    let model = Arc::new(std::sync::Mutex::new(Some("gpt-old")));
    let first = engine(dir.path());
    first.inner.plans.set(listing(Arc::clone(&model))).ok();
    first.inner.read_plan(&c, Duration::ZERO).await;
    first.shutdown();

    let again = engine(dir.path());
    let inner = again.inner.clone();
    let models = || {
        again
            .offer("acct")
            .map(|o| o.models.iter().map(|m| m.id.clone()).collect::<Vec<_>>())
            .unwrap_or_default()
    };
    assert_eq!(models(), ["gpt-old"], "the last run's models, at once");
    inner.plans.set(listing(Arc::clone(&model))).ok();
    inner
        .usage
        .lock()
        .window_read("acct", "five_hour", 0.3, Some(3_600));

    *model.lock().unwrap() = None;
    inner.read_plan(&c, cadence::FLOOR).await;
    assert_eq!(models(), ["gpt-old"], "a list that did not answer");
    assert!(!inner.usage.lock().models_told("acct"));

    *model.lock().unwrap() = Some("gpt-new");
    inner.cadence.tried(
        "acct",
        now_ms() - cadence::FLOOR_MS - 1,
        Some((0, cadence::FLOOR_MS)),
    );
    inner.read_plan(&c, cadence::FLOOR).await;
    assert_eq!(models(), ["gpt-new"], "this run's catalogue");
    again.shutdown();
}

/// The models an earlier run kept show until this run's read tells them: a model they lack may be
/// newer, so a choice that names it stays as chosen.
#[tokio::test(flavor = "multi_thread")]
async fn a_restored_list_never_replaces_the_model_chosen() {
    crate::tests_without_disk_flush();
    let dir = tempfile::tempdir().unwrap();
    let first = engine(dir.path());
    let old = Arc::new(std::sync::Mutex::new(Some("gpt-old")));
    first.inner.plans.set(listing(old)).ok();
    first.inner.read_plan(&account(), Duration::ZERO).await;
    first.shutdown();

    let again = engine(dir.path());
    assert!(again.offer("acct").is_some_and(|o| o.models.len() == 1));
    let cfg = again.inner.config.read();
    let pick = alpaa_core::Pick {
        connector: "acct".into(),
        model: "gpt-new".into(),
        effort: None,
        speed: None,
    };
    assert_eq!(again.inner.offered_pick(&cfg, pick).model, "gpt-new");
    drop(cfg);
    again.shutdown();
}

/// A read still at work when its account is removed tells nothing of it after: neither the book
/// nor the list kept for the next start get its models back (the id may go to another account).
#[tokio::test(flavor = "multi_thread")]
async fn a_read_its_account_removed_meanwhile_keeps_nothing() {
    crate::tests_without_disk_flush();
    let dir = tempfile::tempdir().unwrap();
    let engine = engine(dir.path());
    let started = Arc::new(tokio::sync::Notify::new());
    let go = Arc::new(tokio::sync::Notify::new());
    let (s, g) = (Arc::clone(&started), Arc::clone(&go));
    let reader: PlanReader = Arc::new(move |_: &ConnectorConfig, _: &Paths, _: Duration| {
        let (s, g) = (Arc::clone(&s), Arc::clone(&g));
        Box::pin(async move {
            s.notify_one();
            g.notified().await;
            listing(Arc::new(std::sync::Mutex::new(Some("gpt-old"))))(
                &account(),
                &Paths::in_dir(std::path::Path::new(".")),
                Duration::ZERO,
            )
            .await
        })
    });
    engine.inner.plans.set(reader).ok();
    let inner = Arc::clone(&engine.inner);
    let read = tokio::spawn(async move { inner.read_plan(&account(), Duration::ZERO).await });
    tokio::time::timeout(Duration::from_secs(20), started.notified())
        .await
        .expect("the read starts");
    engine.remove_connector("acct");
    go.notify_one();
    read.await.unwrap();
    assert!(engine.offer("acct").is_none());
    assert!(engine.inner.account_lists.get("acct").is_none());
    engine.shutdown();
}

/// A removed account's identity, and who it was before, leave the disk with it: a quit right
/// after keeps nothing that a later account of its id would show.
#[tokio::test(flavor = "multi_thread")]
async fn a_removed_account_leaves_who_it_was_off_the_disk() {
    crate::tests_without_disk_flush();
    let dir = tempfile::tempdir().unwrap();
    let engine = engine(dir.path());
    let signed_in = |who: &str| Offer {
        identity: Some(who.into()),
        ..Default::default()
    };
    {
        let mut usage = engine.inner.usage.lock();
        usage.offer("acct", signed_in("perso@exemple.fr"));
        usage.offer("acct", signed_in("travail@exemple.fr"));
    }
    engine.inner.save_usage();
    engine.remove_connector("acct");
    engine.shutdown();
    let book = crate::usage::UsageBook::load(&Paths::in_dir(dir.path()).usage());
    let left = book.get("acct");
    assert!(
        left.is_none_or(|u| u.identity.is_none() && u.was.is_none()),
        "{left:?}"
    );
}
