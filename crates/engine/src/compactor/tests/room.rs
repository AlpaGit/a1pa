//! A summary a turn waits on never waits for room on a full account while another compactor
//! has some (docs/MEMORY.md §4.4).

use super::*;
use std::sync::atomic::{AtomicBool, Ordering};

use alpaa_core::{Admission, Ask, BoxFuture, Caps, End, Event, Input, Provider, Stop};
use alpaa_memory::{Attempt, CompactorHost};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender};
use tokio_util::sync::CancellationToken;

/// Connector `a`'s account is full while `full` holds; every other one has room.
struct Account {
    id: String,
    full: Arc<AtomicBool>,
}

impl Account {
    fn is_full(&self) -> bool {
        self.id == "a" && self.full.load(Ordering::SeqCst)
    }
}

impl Provider for Account {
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
        panic!("a summary goes through its admission");
    }

    fn call_promotable(
        &self,
        ask: Ask,
        _: UnboundedSender<Event>,
        _: UnboundedReceiver<Input>,
        stop: CancellationToken,
        admission: Admission,
    ) -> BoxFuture<'static, End> {
        if !self.is_full() {
            return Box::pin(async move { End::ok(ask.pick.connector) });
        }
        Box::pin(async move {
            let _queued = alpaa_core::Queued::new(&admission);
            stop.cancelled().await;
            End::failed(Stop::Lost, "stopped")
        })
    }

    fn room(&self) -> bool {
        !self.is_full()
    }
}

#[tokio::test(start_paused = true)]
async fn a_summary_a_turn_waits_on_goes_to_a_compactor_with_room() {
    let full = Arc::new(AtomicBool::new(true));
    let accounts = Arc::clone(&full);
    let dir = tempfile::tempdir().unwrap();
    let (e, _rx) = Engine::start_on(
        tokio::runtime::Handle::current(),
        Options {
            paths: Paths::in_dir(dir.path()),
            factory: Arc::new(move |c, _| {
                Some(Arc::new(Account {
                    id: c.id.clone(),
                    full: Arc::clone(&accounts),
                }))
            }),
            pricer: Arc::new(|_, _| 0),
            features: Default::default(),
        },
    );
    e.tests_without_search_index();
    e.add_connector(connector("a", ConnectorKind::OpenaiApi));
    e.add_connector(connector("b", ConnectorKind::OpenaiApi));
    e.set_config(|c| c.compactor = vec![pick("a", "gpt-6-luna"), pick("b", "gpt-6-luna")]);
    let id = e.create().id;
    e.set_pick(&id, pick("a", "gpt-6-luna"));
    let compactor = crate::compactor::Compactor {
        inner: Arc::downgrade(&e.inner),
        id,
    };
    let urgent = Attempt {
        urgent: true,
        failures: 0,
    };
    // A call on a full account never ends here: the bound turns that into a failure.
    let ask = || {
        tokio::time::timeout(
            Duration::from_secs(1),
            compactor.compact(Vec::new(), urgent, CancellationToken::new()),
        )
    };
    let end = ask().await.expect("it waited for room on a's full account");
    assert_eq!(end.text, "b", "a's account is full");
    full.store(false, Ordering::SeqCst);
    let end = ask().await.unwrap();
    assert_eq!(end.text, "a", "the order holds while it has room");

    // A call queued on a's full account, which a turn comes to wait on, is handed over at once.
    full.store(true, Ordering::SeqCst);
    let admission = Admission::new();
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
        assert!(call.as_mut().poll(cx).is_pending());
        std::task::Poll::Ready(())
    })
    .await;
    assert!(admission.queued());
    admission.promote();
    let end = tokio::time::timeout(Duration::from_secs(1), call)
        .await
        .expect("handed over without waiting for room nor for the thirty-second rescue");
    assert_eq!(
        end.stop,
        Some(Stop::Down),
        "the memory asks the next one at once"
    );
    assert!(
        e.inner.compactor_outages.lock().is_empty(),
        "a full account is no outage: other conversations keep using it"
    );
    tokio::task::spawn_blocking(move || e.shutdown())
        .await
        .unwrap();
}
