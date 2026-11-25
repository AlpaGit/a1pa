use std::sync::Arc;
use std::time::Duration;

use alpaa_core::Pick;

use crate::config::{ConnectorConfig, ConnectorKind, Paths};
use crate::demo::DemoProvider;
use crate::{Engine, Options};

mod recovery;
mod room;

fn connector(id: &str, kind: ConnectorKind) -> ConnectorConfig {
    ConnectorConfig {
        id: id.into(),
        kind,
        name: id.into(),
        key: Some("k".into()),
        base_url: None,
        config_dir: None,
        server: None,
        agent: None,
        cli: None,
        own_models: None,
    }
}

fn pick(connector: &str, model: &str) -> Pick {
    Pick {
        connector: connector.into(),
        model: model.into(),
        effort: None,
        speed: None,
    }
}

/// A light model writing summaries, at the high effort.
fn light(connector: &str, model: &str) -> Pick {
    Pick {
        effort: Some("high".into()),
        ..pick(connector, model)
    }
}

/// With no compactor set, the light model of the conversation's connector writes its
/// summaries, then each other connector's light model, its own model last; a compactor the user
/// set comes before its own model alone.
#[test]
fn an_unset_compactor_takes_the_light_models_first() {
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .enable_all()
        .build()
        .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let (e, _rx) = Engine::start_on(
        rt.handle().clone(),
        Options {
            paths: Paths::in_dir(dir.path()),
            factory: Arc::new(|_, _| {
                Some(Arc::new(DemoProvider {
                    pace: Duration::from_millis(5),
                }) as Arc<dyn alpaa_core::Provider>)
            }),
            pricer: Arc::new(|_, _| 0),
            features: Default::default(),
        },
    );
    e.add_connector(connector("api", ConnectorKind::OpenaiApi));
    e.add_connector(connector("claude", ConnectorKind::AnthropicAccount));
    e.add_connector(connector("local", ConnectorKind::Server));
    let id = e.create().id;
    e.set_pick(&id, pick("claude", "opus"));
    assert_eq!(
        e.inner.compactor_picks(&id),
        [
            light("claude", "haiku"),
            light("api", "gpt-6-luna"),
            // The conversation's own model last, at the high effort it takes too.
            light("claude", "opus"),
        ]
    );
    // A server's models declare no tier: the others' light models (in the connectors' order, by
    // provider), its own model last.
    e.set_pick(&id, pick("local", "m"));
    assert_eq!(
        e.inner.compactor_picks(&id),
        [
            light("claude", "haiku"),
            light("api", "gpt-6-luna"),
            pick("local", "m"),
        ]
    );
    // On this machine: its own model alone for what reads it on the side, its summaries, its
    // title and its goal's reviews; nothing of it leaves the machine.
    e.set_config(|c| {
        if let Some(s) = c.connectors.iter_mut().find(|c| c.id == "local") {
            s.base_url = Some("http://localhost:11434/v1".into());
        }
    });
    assert_eq!(e.inner.compactor_picks(&id), [pick("local", "m")]);
    assert_eq!(e.inner.writer_picks(Some(&id), None), [pick("local", "m")]);
    assert_eq!(e.inner.judge_picks(&id), [pick("local", "m")]);
    // What the user set comes first all the same.
    e.set_config(|c| c.compactor = vec![pick("api", "gpt-6.1-sol")]);
    assert_eq!(
        e.inner.compactor_picks(&id),
        [pick("api", "gpt-6.1-sol"), pick("local", "m")]
    );
    // The same for its title: what is set, then its own model, nothing chosen elsewhere.
    assert_eq!(
        e.inner.writer_picks(Some(&id), None),
        [pick("api", "gpt-6.1-sol"), pick("local", "m")]
    );
}

/// Recovery revisits the preferred compactor instead of sticking to the final one forever.
#[tokio::test]
async fn urgent_compactions_cycle_through_the_available_compactors() {
    use alpaa_core::{Ask, BoxFuture, Caps, End, Event, Input, Provider};
    use alpaa_memory::{Attempt, CompactorHost};
    use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender};
    use tokio_util::sync::CancellationToken;

    struct EchoConnector;
    impl Provider for EchoConnector {
        fn caps(&self, model: &str) -> Caps {
            DemoProvider {
                pace: Duration::ZERO,
            }
            .caps(model)
        }

        fn call(
            &self,
            _: Ask,
            _: UnboundedSender<Event>,
            _: UnboundedReceiver<Input>,
            _: CancellationToken,
        ) -> BoxFuture<'static, End> {
            panic!("a summary blocking a turn must use waiting admission");
        }

        fn call_waited(
            &self,
            ask: Ask,
            _: UnboundedSender<Event>,
            _: UnboundedReceiver<Input>,
            _: CancellationToken,
        ) -> BoxFuture<'static, End> {
            assert!(!ask.foreground, "summary rejection must remain retryable");
            Box::pin(async move { End::ok(ask.pick.connector) })
        }
    }

    let dir = tempfile::tempdir().unwrap();
    let (e, _rx) = Engine::start_on(
        tokio::runtime::Handle::current(),
        Options {
            paths: Paths::in_dir(dir.path()),
            factory: Arc::new(|_, _| Some(Arc::new(EchoConnector))),
            pricer: Arc::new(|_, _| 0),
            features: Default::default(),
        },
    );
    e.tests_without_search_index();
    e.add_connector(connector("a", ConnectorKind::OpenaiApi));
    e.add_connector(connector("b", ConnectorKind::OpenaiApi));
    let id = e.create().id;
    e.set_pick(&id, pick("a", "gpt-6-luna"));
    e.set_config(|c| c.compactor = vec![pick("a", "gpt-6-luna"), pick("b", "gpt-6-luna")]);
    let compactor = super::Compactor {
        inner: Arc::downgrade(&e.inner),
        id,
    };
    for (failures, expected) in ["a", "b", "a", "b"].into_iter().enumerate() {
        let end = compactor
            .compact(
                Vec::new(),
                Attempt {
                    urgent: true,
                    failures: failures as u32,
                },
                CancellationToken::new(),
            )
            .await;
        assert_eq!(end.text, expected);
    }
    tokio::task::spawn_blocking(move || e.shutdown())
        .await
        .unwrap();
}
