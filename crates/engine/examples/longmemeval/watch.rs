//! The engine's events, kept by conversation for the bench to wait on: what each logged, the
//! states its turns went through, and its failures.

use std::collections::HashMap;
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use alpaa_engine::{EngineEvent, Failure, Root, TurnState};
use tokio::sync::mpsc::UnboundedReceiver;

/// What one conversation did, as its events told it.
#[derive(Default)]
pub struct Conv {
    pub logged: Vec<Root>,
    /// Each state its turns went through, and when (ms since the start of the watch).
    pub states: Vec<(u64, TurnState)>,
    pub failures: Vec<Failure>,
    /// A turn ran (or waited), then went idle.
    pub ended: bool,
    busy: bool,
}

#[derive(Default)]
pub struct Watch {
    convs: Mutex<HashMap<String, Conv>>,
    changed: Condvar,
    start: Mutex<Option<Instant>>,
}

impl Watch {
    /// Takes the engine's events on a thread of its own until the engine goes.
    pub fn start(mut rx: UnboundedReceiver<EngineEvent>) -> Arc<Watch> {
        // Shared: the bench reads it, the thread below fills it.
        let watch = Arc::new(Watch::default());
        *watch.start.lock().unwrap_or_else(|p| p.into_inner()) = Some(Instant::now());
        // Shared with the thread that fills it.
        let filling = Arc::clone(&watch);
        std::thread::spawn(move || {
            while let Some(e) = rx.blocking_recv() {
                filling.take(e);
            }
        });
        watch
    }

    fn ms(&self) -> u64 {
        self.start
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .map_or(0, |s| s.elapsed().as_millis() as u64)
    }

    fn take(&self, e: EngineEvent) {
        let at = self.ms();
        let mut convs = self.convs.lock().unwrap_or_else(|p| p.into_inner());
        match e {
            // Kept: what the turn logged is the answer and its tool steps (a few pages).
            EngineEvent::Logged { id, roots } => convs.entry(id).or_default().logged.extend(roots),
            EngineEvent::Turn { id, state, .. } => {
                let c = convs.entry(id).or_default();
                match state {
                    TurnState::Idle if c.busy => {
                        c.ended = true;
                        c.busy = false;
                    }
                    TurnState::Idle => {}
                    _ => c.busy = true,
                }
                c.states.push((at, state));
            }
            EngineEvent::Failure { id, failure } => {
                convs.entry(id).or_default().failures.push(failure)
            }
            _ => return,
        }
        self.changed.notify_all();
    }

    /// Waits until conversation `id`'s turn ended, `limit` at most; false: still at it.
    pub fn wait_turn(&self, id: &str, limit: Duration) -> bool {
        let until = Instant::now() + limit;
        let mut convs = self.convs.lock().unwrap_or_else(|p| p.into_inner());
        loop {
            // A failure the engine tries again on its own (a limit, an outage) leaves the turn
            // waiting: only its end counts.
            if convs.get(id).is_some_and(|c| c.ended) {
                return true;
            }
            let now = Instant::now();
            if now >= until {
                return false;
            }
            let wait = (until - now).min(Duration::from_secs(1));
            convs = match self.changed.wait_timeout(convs, wait) {
                Ok((g, _)) => g,
                Err(p) => p.into_inner().0,
            };
        }
    }

    /// What conversation `id` did so far.
    pub fn read<T>(&self, id: &str, read: impl FnOnce(Option<&Conv>) -> T) -> T {
        let convs = self.convs.lock().unwrap_or_else(|p| p.into_inner());
        read(convs.get(id))
    }
}
