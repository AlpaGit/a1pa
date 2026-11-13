//! The speed of a conversation's model as the turns meet it (docs/CONNECTORS.md §7): sent only
//! where the model declares it, priced at the speed the provider says it served, and said when
//! that was slower than asked.

use crate::common;
use std::sync::Arc;
use std::time::Duration;

use alpaa_core::{End, Event, FAST, Kind, Pick, Provider, Usage};
use alpaa_engine::config::{ConnectorConfig, ConnectorKind, Paths};
use alpaa_engine::{Engine, EngineEvent, Options};
use common::*;
use futures::FutureExt;

/// A reply that says the speed it ran at (`ran`), and why when slower (`why`), before its
/// usage.
fn served(
    ran: Option<&'static str>,
    why: Option<&'static str>,
) -> impl Fn(Call) -> futures::future::BoxFuture<'static, End> + Send + Sync {
    move |c: Call| {
        async move {
            let _ = c.events.send(Event::Speed {
                ran: ran.map(str::to_string),
                why: why.map(str::to_string),
            });
            let _ = c.events.send(Event::Entry {
                kind: Kind::Agent,
                text: "done".into(),
            });
            let _ = c.events.send(Event::Usage(Usage {
                output: 10,
                ..Usage::default()
            }));
            End::ok("done")
        }
        .boxed()
    }
}

/// An engine on one API connector answered by `fake`, priced 100 times more at any speed.
fn priced(
    dir: &std::path::Path,
    fake: Arc<Fake>,
) -> (Engine, tokio::sync::mpsc::UnboundedReceiver<EngineEvent>) {
    alpaa_engine::import::tests_home(&Paths::in_dir(dir).data, None);
    alpaa_engine::tests_without_disk_flush();
    let factory: alpaa_engine::Factory =
        Arc::new(move |_: &ConnectorConfig, _: &alpaa_engine::Build| {
            Some(fake.clone() as Arc<dyn Provider>)
        });
    let (engine, rx) = Engine::start_on(
        tokio::runtime::Handle::current(),
        Options {
            paths: Paths::in_dir(dir),
            factory,
            pricer: Arc::new(|p: &Pick, u: &Usage| {
                u.output * if p.speed.is_some() { 100 } else { 1 }
            }),
            features: Default::default(),
        },
    );
    engine.add_connector(conn("api", ConnectorKind::AnthropicApi));
    (engine, rx)
}

fn fast(model: &str) -> Pick {
    Pick {
        speed: Some(FAST.into()),
        ..pick("api", model)
    }
}

/// Asked fast and served at the normal speed: the call got the speed, the usage is priced
/// normal, and the interfaces are told why; served fast, priced fast and counted in its share.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_speed_is_priced_as_served_and_a_slower_turn_says_why() {
    let dir = tempfile::tempdir().unwrap();
    let fake = Fake::new(served(None, Some("cooldown")));
    let (engine, mut rx) = priced(dir.path(), fake.clone());
    let meta = engine.create();
    engine.set_pick(&meta.id, fast("claude-opus-5-5"));
    engine.send(&meta.id, "hello".into());
    // The turn's end: its usage, told after its reply, is counted by then.
    let seen = until(&mut rx, Duration::from_secs(20), idle).await;
    let told = seen.iter().find_map(|e| match e {
        EngineEvent::SpeedRan {
            asked, ran, why, ..
        } => Some((asked.clone(), ran.clone(), why.clone())),
        _ => None,
    });
    assert_eq!(
        told,
        Some((Some(FAST.to_string()), None, Some("cooldown".to_string())))
    );
    assert_eq!(fake.turn_asks()[0].pick.speed.as_deref(), Some(FAST));
    let usage = |e: &Engine| {
        e.connectors()
            .into_iter()
            .find(|v| v.config.id == "api")
            .map(|v| v.usage)
            .unwrap_or_default()
    };
    assert_eq!(
        usage(&engine).today_micros,
        10,
        "priced at the speed served"
    );
    assert!(usage(&engine).today_speed_micros.is_empty());
    shut_down(engine).await;

    let dir = tempfile::tempdir().unwrap();
    let fake = Fake::new(served(Some(FAST), None));
    let (engine, mut rx) = priced(dir.path(), fake.clone());
    let meta = engine.create();
    engine.set_pick(&meta.id, fast("claude-opus-5-5"));
    engine.send(&meta.id, "hello".into());
    until(&mut rx, Duration::from_secs(20), idle).await;
    let u = usage(&engine);
    assert_eq!(u.today_micros, 1000);
    assert_eq!(u.today_speed_micros.get(FAST), Some(&1000));
    shut_down(engine).await;
}

/// A speed the model does not declare (one written for another model) is not sent; a model
/// nothing here speaks of (an account's, before its offer is read again) keeps it.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_speed_the_model_lacks_is_not_sent() {
    let dir = tempfile::tempdir().unwrap();
    let fake = Fake::new(served(None, None));
    let (engine, mut rx) = priced(dir.path(), fake.clone());
    let meta = engine.create();
    engine.set_pick(&meta.id, fast("claude-sonnet-5-5"));
    engine.send(&meta.id, "hello".into());
    let seen = until(&mut rx, Duration::from_secs(20), replied).await;
    assert_eq!(fake.turn_asks()[0].pick.speed, None);
    assert!(
        !seen
            .iter()
            .any(|e| matches!(e, EngineEvent::SpeedRan { .. })),
        "nothing asked, nothing to say"
    );
    let other = engine.create();
    engine.set_pick(&other.id, fast("claude-opus-9-9"));
    engine.send(&other.id, "hello".into());
    until(&mut rx, Duration::from_secs(20), replied).await;
    assert_eq!(
        fake.turn_asks()[1].pick.speed.as_deref(),
        Some(FAST),
        "a model nothing speaks of keeps its speed"
    );
    shut_down(engine).await;
}

/// A turn always sends a real effort level, by its name: the one chosen where the model takes
/// it, else the model's default level (Opus 5.5 runs at medium, Sonnet 5.5 at high, as
/// Anthropic documents them); a model nothing here speaks of keeps what was chosen.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_turn_always_sends_a_real_effort_level() {
    let dir = tempfile::tempdir().unwrap();
    let fake = Fake::new(served(None, None));
    let (engine, mut rx) = priced(dir.path(), fake.clone());
    let asked = [
        ("claude-opus-5-5", None, Some("medium")),
        ("claude-sonnet-5-5", None, Some("high")),
        ("claude-opus-5-5", Some("turbo"), Some("medium")),
        ("claude-opus-5-5", Some("max"), Some("max")),
        ("claude-opus-9-9", None, None),
    ];
    for (k, (model, chosen, _)) in asked.iter().enumerate() {
        let meta = engine.create();
        engine.set_pick(
            &meta.id,
            Pick {
                effort: chosen.map(str::to_string),
                ..pick("api", model)
            },
        );
        engine.send(&meta.id, "hello".into());
        until(&mut rx, Duration::from_secs(20), replied).await;
        assert_eq!(fake.turn_asks().len(), k + 1);
    }
    let sent: Vec<Option<String>> = fake
        .turn_asks()
        .iter()
        .map(|a| a.pick.effort.clone())
        .collect();
    let want: Vec<Option<String>> = asked
        .iter()
        .map(|(_, _, w)| w.map(str::to_string))
        .collect();
    assert_eq!(sent, want);
    shut_down(engine).await;
}
