//! Compactions: one node's summary (docs/MEMORY.md §4), the job that runs it in a slot, and the
//! pump that starts jobs.
//!
//! A job holds its slot only while a call runs: a try that fails lets the slot go, and the node
//! is asked again after a delay (a timer pumps then), so an outage never starves the nodes behind
//! it. Every call races the job's token: a stop (or a paused side) cuts it at once, whatever the
//! host does with the token.

use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use alpaa_core::{Admission, Block, BoxFuture, End, Part, Stop};
// The runtime's clock, not the system's: a paused clock (tests) moves the retries with it.
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;

use super::state::{Retry, State};
use super::{Attempt, Shared, TRIES};
use crate::text::{NODE, cut, flat, over, task};
use crate::view::render;

/// Quick tries a node a turn waits on gets before waiting `URGENT` between tries.
const QUICK: u32 = 3;
/// The wait between tries of a node a turn waits on, after the quick ones.
const URGENT: Duration = Duration::from_secs(5);
/// How long a call a turn waits on runs before a fallback try races it. This starts recovery;
/// finishing still depends on a compactor answering.
const HEDGE: Duration = Duration::from_secs(30);
/// Initial patience of a rescue before another one races the original call. A stalled rescue's
/// successor gets twice as long; the original call stays patient so slow models can still finish.
const RESCUE_GRACE: Duration = Duration::from_secs(30);

/// How a job ended.
enum Outcome {
    Built,
    /// A try failed for a passing reason: asked again later.
    Again,
    /// Its token was cancelled: a stop, or its side paused.
    Stopped,
}

/// One try's answer.
enum Answer {
    Line(String),
    /// The model answered without a line: its input's doing.
    Refused,
    /// The provider, the network or our setup failed (or the host lost the call on its own).
    Failed(Option<Stop>, String),
    Stopped,
}

/// Runs node `part`'s job, then lets its slot go and pumps.
pub(super) async fn job(shared: Arc<Shared>, part: Part, source: String, token: CancellationToken) {
    let outcome = tokio::select! {
        o = build(&shared, part, &source, &token) => o,
        _ = token.cancelled() => Outcome::Stopped,
    };
    let again = shared.host.again();
    {
        let mut st = shared.state.lock();
        st.busy.remove(&part.slot());
        if let Outcome::Again = outcome {
            let urgent = st.urgent(part);
            let r = st.retry.entry(part.slot()).or_insert(Retry {
                at: Instant::now(),
                failures: 0,
                urgent,
            });
            r.failures += 1;
            r.urgent = urgent;
            let wait = if urgent && r.failures <= QUICK {
                Duration::ZERO
            } else if urgent {
                URGENT.min(again)
            } else {
                again
            };
            r.at = Instant::now() + wait;
        }
    }
    shared.pump();
    shared.state.lock().fit(false);
    // A completed leaf can leave the next one behind a different merge already in admission.
    // Wake running tries so that their priority follows the new blocker without another call.
    shared.urgent.notify_waiters();
}

/// Node `part`'s summary: its view up to the node and its task, asked until a line fits,
/// `TRIES` lines at most, the shortest kept. Each try sends the same blocks, never a try's words
/// or thoughts; one after a line too long adds only the note saying its size and where the limit
/// cuts it. No line at all (a refusal: its input's doing): its source flattened and cut.
async fn build(
    shared: &Arc<Shared>,
    part: Part,
    source: &str,
    token: &CancellationToken,
) -> Outcome {
    let slot = part.slot();
    let (blocks, failures) = {
        let mut st = shared.state.lock();
        let side = st.side(part);
        let upto = part.ctx().min(st.first(0, side));
        let mut blocks = render(&st.texts(), &st.seen.parts, upto);
        blocks.push(Block::new(task(part) + source + "\n</input>", false));
        (blocks, st.retry.get(&slot).map_or(0, |r| r.failures))
    };
    let mut empty = None;
    loop {
        let lines = shared
            .state
            .lock()
            .tries
            .get(&slot)
            .cloned()
            .unwrap_or_default();
        if lines.len() >= TRIES || lines.last().is_some_and(|l| l.len() <= NODE) {
            break;
        }
        let mut ask = blocks.clone();
        if let Some(last) = lines.last() {
            ask.push(Block::new(over(last), false));
        }
        match try_once(shared, part, ask, failures, token).await {
            Answer::Line(text) => {
                let line = text.trim();
                if line.is_empty() {
                    empty = Some("an empty line");
                    break;
                }
                shared
                    .state
                    .lock()
                    .tries
                    .entry(slot)
                    .or_default()
                    .push(line.to_string());
            }
            Answer::Refused => {
                empty = Some("a refusal");
                break;
            }
            Answer::Failed(stop, why) => {
                tracing::info!("compactor: node {part}: {stop:?}; asked again later");
                tracing::debug!("compactor: node {part}: {why}");
                return Outcome::Again;
            }
            Answer::Stopped => return Outcome::Stopped,
        }
    }
    let lines = shared.state.lock().tries.remove(&slot).unwrap_or_default();
    let line = match lines.into_iter().min_by_key(String::len) {
        Some(line) => line,
        None => {
            tracing::warn!(
                "compactor: node {part}: {}; its source clipped",
                empty.unwrap_or("no line")
            );
            cut(&flat(source)).to_string()
        }
    };
    let made = shared.state.lock().store_nodes(vec![(part, line)]);
    made.into_iter().for_each(|p| shared.host.made(p));
    Outcome::Built
}

async fn pending_or(f: &mut Option<BoxFuture<'static, End>>) -> End {
    match f {
        Some(f) => f.await,
        None => std::future::pending().await,
    }
}

/// One try. While it runs, if a turn waits on the node and the call has run `HEDGE`, a fallback
/// try (`urgent`) races it: the first line wins and the other call is cut (docs/MEMORY.md §4.4: a
/// turn never waits on an outage, nor on a call that hangs). While its call waits for room in its
/// connector's queue, it holds no place for a node a turn waits on: the memory looks again for
/// one to start.
async fn try_once(
    shared: &Arc<Shared>,
    part: Part,
    blocks: Vec<Block>,
    failures: u32,
    token: &CancellationToken,
) -> Answer {
    if token.is_cancelled() {
        return Answer::Stopped;
    }
    let (urgent, mut admission) = {
        let mut st = shared.state.lock();
        let urgent = st.urgent(part);
        let admission = if urgent {
            Admission::waited()
        } else {
            Admission::new()
        };
        st.track(part, &admission);
        (urgent, admission)
    };
    let mut main_token = token.child_token();
    // The provider owns its request and stop handle; keep the originals for rescue and cancellation.
    let mut main = Some(shared.host.compact_promotable(
        blocks.clone(),
        Attempt { urgent, failures },
        main_token.clone(),
        // Shared: this running try follows a later turn's wait without another call, and its
        // connector marks it while it waits for room.
        admission.clone(),
    ));
    let mut hedge_at = Instant::now() + HEDGE;
    let mut hedge_token = token.child_token();
    let mut hedge: Option<BoxFuture<'static, End>> = None;
    // The rescue's own admission, the one its connector marks: it becomes the try's when the
    // rescue becomes the primary. Replaced at each rescue; one small `Arc` per try, next to the
    // request's own bytes, rather than an `Option` whose emptiness a swap would have to assume.
    let mut hedge_admission = Admission::new();
    let mut hedged = false;
    let mut rescue_at = None;
    let mut rescue_grace = RESCUE_GRACE;
    let mut next_failure = failures.saturating_add(1);
    let mut failed: Option<End> = None;
    let mut was_queued = false;
    loop {
        let wake = shared.urgent.notified();
        tokio::pin!(wake);
        wake.as_mut().enable();
        // Shared: this turn of the loop's handle, so that the try's admission can be replaced
        // below while its change is awaited.
        let watched = admission.clone();
        let moved = watched.changed();
        tokio::pin!(moved);
        moved.as_mut().enable();
        // Queued, the call gives its place to a node a turn waits on: look for one to start.
        let queued = admission.queued();
        if queued && !was_queued {
            shared.pump();
        }
        was_queued = queued;
        let waited = main.is_some() && shared.state.lock().urgent(part);
        if waited && !admission.promoted() {
            admission.promote();
            tracing::debug!("compactor: node {part}: its queued call now has waiting priority");
        }
        let now = Instant::now();
        if waited
            && ((!hedged && now >= hedge_at) || (hedged && rescue_at.is_some_and(|at| now >= at)))
        {
            if hedged {
                hedge_token.cancel();
                if hedge.take().is_some() {
                    rescue_grace = rescue_grace.saturating_mul(2);
                }
                hedge_token = token.child_token();
            }
            hedged = true;
            // An unrepresentably distant retry keeps the rescue patient rather than wrapping time.
            rescue_at = now.checked_add(rescue_grace);
            tracing::debug!(
                "compactor: node {part}: a turn waits on it; a fallback try races the call in flight"
            );
            hedge_admission = Admission::waited();
            // The rescue owns the same request bytes and a cancellable handle, beside the primary.
            hedge = Some(shared.host.compact_promotable(
                blocks.clone(),
                Attempt {
                    urgent: true,
                    failures: next_failure,
                },
                hedge_token.clone(),
                // Shared: the connector marks this rescue while it waits for room, and the memory
                // reads that mark once the rescue is the primary.
                hedge_admission.clone(),
            ));
            next_failure = next_failure.saturating_add(1);
        }
        let end = tokio::select! {
            end = pending_or(&mut main), if main.is_some() => {
                main = None;
                end
            }
            end = pending_or(&mut hedge), if hedge.is_some() => {
                hedge = None;
                end
            }
            _ = &mut wake => continue,
            _ = &mut moved => continue,
            _ = tokio::time::sleep_until(hedge_at), if waited && !hedged => continue,
            _ = tokio::time::sleep_until(rescue_at.unwrap_or(hedge_at)), if waited && hedged && rescue_at.is_some() => continue,
            _ = token.cancelled() => return Answer::Stopped,
        };
        if end.ok {
            main_token.cancel();
            hedge_token.cancel();
            return Answer::Line(end.text);
        }
        // A refusal says more than an outage: it is kept over a later failure of the other try.
        if failed.as_ref().is_none_or(|f| f.stop != Some(Stop::Fail)) {
            failed = Some(end);
        }
        if main.is_none() && hedge.is_some() {
            // Preserve the pending rescue as the patient primary instead of restarting its work.
            main = hedge.take();
            // The rescue was already urgent: the count of places now reads the admission its
            // connector marks, so a rescue still waiting for room holds no place.
            // Taken: the next rescue makes its own.
            admission = std::mem::take(&mut hedge_admission);
            was_queued = false;
            shared.state.lock().track(part, &admission);
            main_token.cancel();
            main_token = hedge_token;
            hedge_token = token.child_token();
            hedged = false;
            hedge_at = Instant::now() + HEDGE;
            rescue_at = None;
        } else if main.is_some() && hedge.is_none() && hedged {
            // A failed rescue need not hold the turn for its full stall grace; avoid a hot loop.
            rescue_at = Some(Instant::now() + URGENT);
        }
        if main.is_none() && hedge.is_none() {
            break;
        }
    }
    let end = failed.unwrap_or_default();
    match end.stop {
        Some(Stop::Fail) => Answer::Refused,
        Some(Stop::Lost) if token.is_cancelled() => Answer::Stopped,
        // A call lost without our stop (the host gone, say) is an outage: asked again later.
        stop => Answer::Failed(stop, end.text),
    }
}

/// Counts a job as running until dropped.
struct Alive(Arc<Shared>);

impl Drop for Alive {
    fn drop(&mut self) {
        if self.0.alive.fetch_sub(1, Ordering::SeqCst) == 1 {
            self.0.quiet.notify_waiters();
        }
    }
}

impl Shared {
    /// Builds the nodes whose source fits at once, together; starts the others' summaries.
    pub(crate) fn pump(self: &Arc<Self>) {
        let jobs = self.host.jobs().max(1);
        let again = self.host.again();
        let mut built = false;
        loop {
            let mut st = self.state.lock();
            if st.done {
                return;
            }
            let (free, started) = st.starts(jobs, &self.stop, again);
            for (part, source, token) in started {
                self.alive.fetch_add(1, Ordering::SeqCst);
                let alive = Alive(self.clone());
                let shared = self.clone();
                self.rt.spawn(async move {
                    let _alive = alive;
                    job(shared, part, source, token).await;
                });
            }
            if free.is_empty() {
                if built {
                    st.fit(false);
                }
                self.arm(&mut st);
                return;
            }
            let made = st.store_nodes(free);
            drop(st);
            made.into_iter().for_each(|p| self.host.made(p));
            built = true;
        }
    }

    /// Sets a timer for the earliest node waiting after a failure, unless one fires before.
    fn arm(self: &Arc<Self>, st: &mut State) {
        let Some(at) = st.next_retry() else { return };
        if st.timer.is_some_and(|t| t <= at && t > Instant::now()) {
            return;
        }
        st.timer = Some(at);
        let weak = Arc::downgrade(self);
        let stop = self.stop.clone();
        self.rt.spawn(async move {
            tokio::select! {
                _ = tokio::time::sleep_until(at) => {}
                _ = stop.cancelled() => return,
            }
            let Some(shared) = weak.upgrade() else { return };
            {
                let mut st = shared.state.lock();
                if st.timer == Some(at) {
                    st.timer = None;
                }
            }
            shared.pump();
        });
    }
}
