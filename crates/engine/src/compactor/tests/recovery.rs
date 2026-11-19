//! A summary outage is shared across nodes and conversations, without disconnecting a user.

use super::*;
use std::sync::atomic::{AtomicUsize, Ordering};

use alpaa_core::{Ask, BoxFuture, Caps, End, Event, Input, Provider, Stop};
use alpaa_memory::{Attempt, CompactorHost};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender};
use tokio_util::sync::CancellationToken;

struct Recovers(Arc<AtomicUsize>);

#[tokio::test(start_paused = true)]
async fn promotion_releases_a_retry_already_reported_in_the_background() {
    for finish in [Stop::Lost, Stop::Fail, Stop::Auth, Stop::Limit] {
        struct Backoff(Stop);
        impl Provider for Backoff {
            fn caps(&self, model: &str) -> Caps {
                DemoProvider {
                    pace: Duration::ZERO,
                }
                .caps(model)
            }
            fn call(
                &self,
                _: Ask,
                events: UnboundedSender<Event>,
                _: UnboundedReceiver<Input>,
                stop: CancellationToken,
            ) -> BoxFuture<'static, End> {
                let finish = self.0;
                Box::pin(async move {
                    let _ = events.send(Event::Retry {
                        why: "transport lost".into(),
                        wait_ms: 60_000,
                    });
                    stop.cancelled().await;
                    End::failed(finish, "stopped")
                })
            }
        }
        let dir = tempfile::tempdir().unwrap();
        let (e, _rx) = Engine::start_on(
            tokio::runtime::Handle::current(),
            Options {
                paths: Paths::in_dir(dir.path()),
                factory: Arc::new(move |_, _| Some(Arc::new(Backoff(finish)))),
                pricer: Arc::new(|_, _| 0),
                features: Default::default(),
            },
        );
        e.tests_without_search_index();
        e.add_connector(connector("a", ConnectorKind::OpenaiApi));
        e.add_connector(connector("b", ConnectorKind::OpenaiApi));
        e.set_config(|c| c.compactor = vec![pick("a", "gpt-6-luna")]);
        let id = e.create().id;
        e.set_pick(&id, pick("b", "gpt-6-luna"));
        let compactor = crate::compactor::Compactor {
            inner: Arc::downgrade(&e.inner),
            id,
        };
        let admission = alpaa_core::Admission::new();
        let call = compactor.compact_promotable(
            Vec::new(),
            Attempt {
                urgent: false,
                failures: 0,
            },
            CancellationToken::new(),
            admission.clone(),
        );
        tokio::pin!(call);
        std::future::poll_fn(|cx| {
            // One poll emits Retry; the next consumes it even if the receiver was polled first.
            for _ in 0..2 {
                assert!(call.as_mut().poll(cx).is_pending());
            }
            std::task::Poll::Ready(())
        })
        .await;
        assert!(
            !e.inner.compactor_outages.lock().is_empty(),
            "the retry was consumed before promotion"
        );
        admission.promote();
        let end = tokio::time::timeout(Duration::from_secs(1), call)
            .await
            .expect("known outage hands over without a second Retry or the thirty-second hedge");
        assert_eq!(
            end.stop,
            Some(if finish == Stop::Lost {
                Stop::Down
            } else {
                finish
            })
        );
        assert_eq!(
            end.text,
            if finish == Stop::Lost {
                "transport lost"
            } else {
                "stopped"
            }
        );
        tokio::task::spawn_blocking(move || e.shutdown())
            .await
            .unwrap();
    }
}

impl Provider for Recovers {
    fn caps(&self, model: &str) -> Caps {
        DemoProvider {
            pace: Duration::ZERO,
        }
        .caps(model)
    }

    fn call(
        &self,
        ask: Ask,
        events: UnboundedSender<Event>,
        _: UnboundedReceiver<Input>,
        _: CancellationToken,
    ) -> BoxFuture<'static, End> {
        let fails = ask.pick.connector == "a" && self.0.fetch_add(1, Ordering::SeqCst) == 0;
        Box::pin(async move {
            if fails {
                let _ = events.send(Event::Retry {
                    why: "Reconnecting... 2/5".into(),
                    wait_ms: 0,
                });
                End::failed(Stop::Down, "transport lost")
            } else {
                End::ok(ask.pick.connector)
            }
        })
    }
}

#[tokio::test(start_paused = true)]
async fn an_outage_is_shared_and_recovers_with_or_without_another_connector() {
    for alternative in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let calls = Arc::new(AtomicUsize::new(0));
        let observed = Arc::clone(&calls);
        let (e, _rx) = Engine::start_on(
            tokio::runtime::Handle::current(),
            Options {
                paths: Paths::in_dir(dir.path()),
                factory: Arc::new(move |_, _| Some(Arc::new(Recovers(Arc::clone(&observed))))),
                pricer: Arc::new(|_, _| 0),
                features: Default::default(),
            },
        );
        e.tests_without_search_index();
        e.add_connector(connector("a", ConnectorKind::OpenaiApi));
        if alternative {
            e.add_connector(connector("b", ConnectorKind::OpenaiApi));
        }
        e.set_config(|c| c.compactor = vec![pick("a", "gpt-6-luna")]);
        let id = e.create().id;
        e.set_pick(&id, pick(if alternative { "b" } else { "a" }, "gpt-6-luna"));
        let compactor = crate::compactor::Compactor {
            inner: Arc::downgrade(&e.inner),
            id,
        };
        let attempt = Attempt {
            urgent: true,
            failures: 0,
        };
        let first = compactor
            .compact(Vec::new(), attempt, CancellationToken::new())
            .await;
        assert_eq!(first.stop, Some(Stop::Down));
        // A different conversation observes the same transport failure immediately.
        let other = e.create().id;
        e.set_pick(
            &other,
            pick(if alternative { "b" } else { "a" }, "gpt-6-luna"),
        );
        let other = crate::compactor::Compactor {
            inner: Arc::downgrade(&e.inner),
            id: other,
        };
        for _ in 0..20 {
            let end = other
                .compact(Vec::new(), attempt, CancellationToken::new())
                .await;
            assert_eq!(end.ok, alternative);
            if alternative {
                assert_eq!(end.text, "b");
            }
        }
        assert_eq!(
            calls.load(Ordering::SeqCst),
            1,
            "new nodes must not restart the failing transport"
        );
        assert!(
            e.inner.reachable("a"),
            "a summary outage must not disconnect the account"
        );
        // Explicit turns can still use the account; this cooldown only routes compactions.
        assert!(e.inner.usable_for(&pick("a", "gpt-6-luna")));
        let another_model = e.create().id;
        e.set_pick(&another_model, pick("a", "gpt-6.1-sol"));
        let another_model = crate::compactor::Compactor {
            inner: Arc::downgrade(&e.inner),
            id: another_model,
        };
        assert_eq!(
            another_model
                .compact(Vec::new(), attempt, CancellationToken::new())
                .await
                .text,
            "a",
            "one failed model must not hold other models of the same account"
        );
        assert_eq!(calls.load(Ordering::SeqCst), 2);
        let still_waiting = compactor
            .compact(Vec::new(), attempt, CancellationToken::new())
            .await;
        assert_eq!(
            still_waiting.ok, alternative,
            "a success on another model must not clear the failing model's wait"
        );
        assert_eq!(calls.load(Ordering::SeqCst), 2);
        tokio::time::advance(crate::compactor::RECOVER).await;
        let recovered = compactor
            .compact(Vec::new(), attempt, CancellationToken::new())
            .await;
        assert_eq!(recovered.text, "a");
        assert_eq!(calls.load(Ordering::SeqCst), 3);
        tokio::task::spawn_blocking(move || e.shutdown())
            .await
            .unwrap();
    }
}
