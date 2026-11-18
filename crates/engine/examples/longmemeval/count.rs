//! A provider that counts what goes through it, by phase of the bench and by model: each try, the
//! requests it made (one `Usage` each), their tokens, its time and how it ended. Every call goes
//! on to the real connector unchanged, its events in the same order.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use alpaa_core::{Ask, BoxFuture, Caps, End, Event, Mode, Provider, Usage};
use serde::Serialize;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};
use tokio_util::sync::CancellationToken;

/// What one model did in one phase.
// Clone: a phase's figures are copied out to be written, the ledger keeps counting.
#[derive(Clone, Debug, Default, Serialize)]
pub struct Figures {
    /// Tries started.
    pub calls: u64,
    pub ok: u64,
    /// Tries that failed, by how (`Stop`'s name).
    pub failed: BTreeMap<String, u64>,
    /// Requests to the model (a tool step is one), as the provider counted them.
    pub requests: u64,
    pub usage: Usage,
    /// Time of the tries that ended, summed (they overlap when several run at once).
    pub ms: u64,
}

/// The figures of every phase, and the phase calls start in now.
#[derive(Default)]
pub struct Ledger {
    phase: Mutex<String>,
    phases: Mutex<BTreeMap<String, BTreeMap<String, Figures>>>,
}

impl Ledger {
    pub fn set_phase(&self, phase: &str) {
        // Owned: the ledger keeps the phase's name past the caller's borrow.
        *self.phase.lock().unwrap_or_else(|p| p.into_inner()) = phase.to_string();
    }

    fn phase(&self) -> String {
        // Copied: each call keeps the phase it started in.
        self.phase.lock().unwrap_or_else(|p| p.into_inner()).clone()
    }

    /// The figures of `model` in `phase`, changed by `f`.
    fn with(&self, phase: &str, model: &str, f: impl FnOnce(&mut Figures)) {
        let mut phases = self.phases.lock().unwrap_or_else(|p| p.into_inner());
        // Owned keys: the ledger outlives the call that names them (a handful of entries, each
        // made once; a lookup by borrow first would only spare a short string per request).
        f(phases
            .entry(phase.to_string())
            .or_default()
            .entry(model.to_string())
            .or_default());
    }

    /// The figures of `phase`, by model (none yet: empty).
    pub fn of(&self, phase: &str) -> BTreeMap<String, Figures> {
        let phases = self.phases.lock().unwrap_or_else(|p| p.into_inner());
        // Copied out: written to the results while calls go on counting.
        phases.get(phase).cloned().unwrap_or_default()
    }
}

/// The real connector, counted.
pub struct Counted {
    pub inner: Arc<dyn Provider>,
    pub ledger: Arc<Ledger>,
}

/// How long a call's events may still be on their way once it ended.
const DRAIN: Duration = Duration::from_secs(5);

impl Provider for Counted {
    fn caps(&self, model: &str) -> Caps {
        self.inner.caps(model)
    }

    fn modes(&self, model: &str) -> &'static [Mode] {
        self.inner.modes(model)
    }

    fn sessions(&self) -> bool {
        self.inner.sessions()
    }

    fn call(
        &self,
        ask: Ask,
        events: UnboundedSender<Event>,
        inbox: UnboundedReceiver<alpaa_core::Input>,
        stop: CancellationToken,
    ) -> BoxFuture<'static, End> {
        // Owned: the counts outlive the ask, which the connector takes.
        let model = ask.pick.model.clone();
        let phase = self.ledger.phase();
        // Counted when it starts: a call the engine drops still counts as tried.
        self.ledger.with(&phase, &model, |f| f.calls += 1);
        let (tx, mut rx) = unbounded_channel();
        let call = self.inner.call(ask, tx, inbox, stop);
        // Shared with the call's future and its forwarder, which outlive this borrow.
        let ledger = Arc::clone(&self.ledger);
        let counting = Arc::clone(&self.ledger);
        // Copied for the forwarder, which counts as the requests come.
        let (fwd_phase, fwd_model) = (phase.clone(), model.clone());
        Box::pin(async move {
            let start = Instant::now();
            // Every event handed on as it comes, each request's tokens added as it ends: a call
            // dropped midway keeps what it used.
            let forward = tokio::spawn(async move {
                while let Some(e) = rx.recv().await {
                    if let Event::Usage(u) = &e {
                        let u = *u;
                        counting.with(&fwd_phase, &fwd_model, |f| {
                            f.usage.add(u);
                            f.requests += 1;
                        });
                    }
                    let _ = events.send(e);
                }
            });
            let end = call.await;
            // The connector's sender goes with its call: what it sent reaches the engine before
            // the end does, as without the count.
            if tokio::time::timeout(DRAIN, forward).await.is_err() {
                println!("  count: a call on {model} still sends events after its end");
            }
            let took = start.elapsed();
            ledger.with(&phase, &model, |f| {
                if end.ok {
                    f.ok += 1;
                } else {
                    // Owned: the failure's name, a key of the figures.
                    let how = end
                        .stop
                        .map_or_else(|| "None".to_string(), |s| format!("{s:?}"));
                    *f.failed.entry(how).or_default() += 1;
                }
                f.ms += took.as_millis() as u64;
            });
            end
        })
    }
}
