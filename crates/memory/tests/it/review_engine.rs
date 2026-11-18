//! Adversarial review (2026-11-08): engine-level findings. Each test asserts what the specs
//! require (docs/MEMORY.md), and failed on the code the review found.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use alpaa_core::{Block, BoxFuture, End, Kind, Part, Stop};
use alpaa_memory::store::StoreError;
use alpaa_memory::{Attempt, CompactorHost, Limits, Memory, NewMsg};
use tokio_util::sync::CancellationToken;

mod rescue;

type Behave =
    Arc<dyn Fn(Vec<Block>, Attempt, CancellationToken) -> BoxFuture<'static, End> + Send + Sync>;

struct Host {
    calls: AtomicUsize,
    behave: Behave,
    jobs: usize,
    again: Duration,
}

impl Host {
    fn new(
        jobs: usize,
        again: Duration,
        behave: impl Fn(Vec<Block>, Attempt, CancellationToken) -> BoxFuture<'static, End>
        + Send
        + Sync
        + 'static,
    ) -> Arc<Host> {
        Arc::new(Host {
            calls: AtomicUsize::new(0),
            behave: Arc::new(behave),
            jobs,
            again,
        })
    }

    fn calls(&self) -> usize {
        self.calls.load(Ordering::SeqCst)
    }
}

impl CompactorHost for Host {
    fn compact(
        &self,
        blocks: Vec<Block>,
        attempt: Attempt,
        stop: CancellationToken,
    ) -> BoxFuture<'static, End> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        (self.behave)(blocks, attempt, stop)
    }

    fn jobs(&self) -> usize {
        self.jobs
    }

    fn again(&self) -> Duration {
        self.again
    }
}

fn task(blocks: &[Block]) -> String {
    blocks.last().map(|b| b.text.clone()).unwrap_or_default()
}

/// A 300-byte line naming its task: two of them merged (601 bytes) need a compaction call.
fn line300(blocks: &[Block]) -> String {
    let t = task(blocks);
    let head: String = t.lines().next().unwrap_or("").chars().take(60).collect();
    format!("{head:.<300}")
}

fn ready(end: End) -> BoxFuture<'static, End> {
    Box::pin(async move { end })
}

fn long(k: usize) -> NewMsg {
    NewMsg::new(
        if k.is_multiple_of(2) {
            Kind::User
        } else {
            Kind::Agent
        },
        format!("message {k} {}", "lorem ipsum dolor sit amet ".repeat(30)),
    )
}

async fn until(what: &str, within: Duration, mut ok: impl FnMut() -> bool) {
    let start = Instant::now();
    while !ok() {
        assert!(start.elapsed() < within, "timed out waiting for {what}");
        // A timer would round each look up to the system tick (about 16 ms on Windows).
        tokio::task::yield_now().await;
    }
}

fn built(mem: &Memory, part: Part) -> bool {
    mem.level(part.l, part.i, 1)
        .first()
        .is_some_and(|(p, _)| *p == part)
}

/// MEMORY §5.3, §12.6 (a check that PASSES: hypothesis refuted). Suspected: a batch step at a new
/// message that merges one pair while `reach` appends one line keeps the count, so `fit` would not
/// save. Not so: `fit` measures the count after `reach`, so any merge applied saves; appended
/// leaves are re-derived by `down` on reload. Kept as a regression test.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn review_ok_reload_after_a_batch_step_at_a_message_is_identical() {
    let dir = tempfile::tempdir().unwrap();
    let allow = Arc::new(AtomicBool::new(false));
    let block7 = Arc::new(AtomicBool::new(false));
    let host = {
        let (allow, block7) = (allow.clone(), block7.clone());
        Host::new(64, Duration::from_millis(20), move |blocks, _, _| {
            let t = task(&blocks);
            if t.starts_with("Compaction: merge lines ") {
                let open = allow.load(Ordering::SeqCst)
                    && t.starts_with("Compaction: merge lines 0+1 and 1+1,");
                return ready(if open {
                    End::ok(line300(&blocks))
                } else {
                    End::failed(Stop::Down, "down")
                });
            }
            if block7.load(Ordering::SeqCst) && t.starts_with("Compaction: compress message 7 ") {
                return ready(End::failed(Stop::Down, "down"));
            }
            ready(End::ok(line300(&blocks)))
        })
    };
    let limits = Limits {
        high: 2000,
        seen: 1_000_000,
    };
    let mem = Memory::open_with(dir.path(), host.clone(), limits).unwrap();
    for k in 0..7u64 {
        mem.push(vec![long(k as usize)]).unwrap();
        until("a leaf", Duration::from_secs(5), || {
            built(&mem, Part::leaf(k))
        })
        .await;
    }
    // 7 lines of 300 bytes: over `high`, a batch is under way, no parent built yet.
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(mem.snapshot().view.len(), 7);
    allow.store(true, Ordering::SeqCst);
    until("parent 0+2", Duration::from_secs(5), || {
        built(&mem, Part::new(1, 0))
    })
    .await;
    tokio::time::sleep(Duration::from_millis(100)).await;
    // Built, but merging it alone can't reach half: between messages the view does not change.
    assert_eq!(mem.snapshot().view.len(), 7);
    block7.store(true, Ordering::SeqCst);
    mem.push(vec![long(7)]).unwrap();
    let before: String = mem.view(7).iter().map(|b| b.text.as_str()).collect();
    assert!(
        before.contains("0+2|"),
        "the batch went on at the new message"
    );
    mem.stop();
    drop(mem);
    let start = Instant::now();
    let mem = loop {
        match Memory::open_with(dir.path(), host.clone(), limits) {
            Ok(m) => break m,
            Err(StoreError::Locked) if start.elapsed() < Duration::from_secs(5) => {
                tokio::time::sleep(Duration::from_millis(20)).await
            }
            Err(e) => panic!("{e}"),
        }
    };
    let after: String = mem.view(7).iter().map(|b| b.text.as_str()).collect();
    mem.stop();
    assert_eq!(
        after, before,
        "the reloaded view differs from the one rendered before the stop"
    );
}

/// MEMORY §4.4: "si un tour attend des nœuds et que le compacteur est en panne ... ces nœuds passent
/// tout de suite au modèle suivant ... Un tour n'attend donc jamais une panne." `urgent` is only
/// looked at between tries: a call already in flight to a compactor that hangs (an outage seen as
/// a timeout) is never raced, so the turn waits for the hang. Simulated time: the hedge's thirty
/// seconds pass at once.
#[tokio::test(start_paused = true)]
async fn review_a_turn_waits_out_a_hanging_compactor_call() {
    let dir = tempfile::tempdir().unwrap();
    let host = Host::new(64, Duration::from_secs(60), |blocks, attempt, stop| {
        if attempt.urgent {
            return ready(End::ok(line300(&blocks)));
        }
        Box::pin(async move {
            tokio::select! {
                _ = tokio::time::sleep(Duration::from_secs(60)) => End::failed(Stop::Down, "timed out"),
                _ = stop.cancelled() => End::failed(Stop::Lost, "stopped"),
            }
        })
    });
    let mem = Memory::open(dir.path(), host.clone()).unwrap();
    mem.push(vec![long(0)]).unwrap();
    tokio::time::sleep(Duration::from_millis(100)).await;
    let settled = tokio::time::timeout(Duration::from_secs(31), mem.settle(1)).await;
    mem.stop();
    assert!(
        settled.is_ok(),
        "the turn is still waiting on a hanging compactor call after 31 s"
    );
}

/// MEMORY §4.4: a turn never waits on an outage. Merges are never `urgent`, so while the usual
/// compactor is down they retry it forever and keep their job slots; with a compactor that runs
/// few calls at once (§4.1: JOBS capped by the provider, 1 to 4 for a local model), the leaf the
/// next turn needs never starts, and `settle` waits for the whole outage.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn review_merges_stuck_on_an_outage_starve_the_leaves_a_turn_needs() {
    let dir = tempfile::tempdir().unwrap();
    let host = Host::new(1, Duration::from_secs(60), |blocks, attempt, _| {
        ready(if attempt.urgent {
            End::ok(line300(&blocks))
        } else {
            End::failed(Stop::Down, "down")
        })
    });
    let mem = Memory::open(dir.path(), host.clone()).unwrap();
    mem.push(vec![long(0), long(1)]).unwrap();
    tokio::time::timeout(Duration::from_secs(5), mem.settle(2))
        .await
        .expect("first turn uses the fallback")
        .unwrap();
    tokio::time::sleep(Duration::from_millis(100)).await;
    // The merge 0+2 (601 bytes of source) now holds the only slot, retrying the down compactor.
    mem.push(vec![long(2)]).unwrap();
    let settled = tokio::time::timeout(Duration::from_secs(5), mem.settle(3)).await;
    mem.stop();
    assert!(
        settled.is_ok(),
        "the second turn waits on the outage: its leaf never started"
    );
}

/// MEMORY §8: "La coupe tombe à une frontière de message, après sa dernière page, jamais au
/// milieu" (a cut inside a message is refused). `fork` accepts a cut inside a paged message;
/// opening the branch then "closes" the open pages, so the branch holds a truncated message
/// presented as whole (§11.5: a model must never act on half a message).
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn review_a_fork_inside_a_paged_message_keeps_half_of_it_as_whole() {
    let parent_dir = tempfile::tempdir().unwrap();
    let branch_dir = tempfile::tempdir().unwrap();
    let host = Host::new(64, Duration::from_millis(50), |blocks, _, _| {
        ready(End::ok(line300(&blocks)))
    });
    let parent = Memory::open(parent_dir.path(), host.clone()).unwrap();
    let text = "abcdefghij".repeat(7_000);
    parent
        .push(vec![
            NewMsg::new(Kind::User, text.clone()),
            NewMsg::new(Kind::User, "next"),
        ])
        .unwrap();
    assert_eq!(parent.count(), 4);
    let branch = parent.fork(2, branch_dir.path(), host.clone());
    match branch {
        Err(e) => println!("fork refused: {e}"),
        Ok(branch) => {
            let n = branch.count();
            let (got, _) = branch.say(0, n);
            println!(
                "branch: {n} pages, {} of {} characters",
                got.len(),
                text.len()
            );
            branch.stop();
            parent.stop();
            assert!(
                got.is_empty() || got == text,
                "the branch holds {} of {} characters of a message, closed as whole",
                got.len(),
                text.len()
            );
        }
    }
}

/// MEMORY §2.4: "il n'y a jamais d'erreur « conversation verrouillée »". A `Memory` dropped without
/// `stop()` leaves its summaries' tasks running (patient: forever during an outage); they hold the
/// store, hence the lock, and the conversation can't be opened again in this process.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn review_a_dropped_memory_keeps_its_conversation_locked() {
    let dir = tempfile::tempdir().unwrap();
    let host = Host::new(64, Duration::from_secs(60), |_, _, _| {
        ready(End::failed(Stop::Down, "down"))
    });
    let mem = Memory::open(dir.path(), host.clone()).unwrap();
    mem.push(vec![long(0)]).unwrap();
    tokio::time::sleep(Duration::from_millis(100)).await;
    drop(mem);
    tokio::time::sleep(Duration::from_millis(500)).await;
    let again = Memory::open(dir.path(), host.clone());
    let locked = matches!(again, Err(StoreError::Locked));
    if let Ok(m) = again {
        m.stop();
    }
    assert!(!locked, "reopening a dropped conversation: Locked");
}

/// MEMORY §4.4 "Fermeture : les appels en cours sont annulés" and §2.4 (never "locked"): `stop()`
/// only cancels a token the host may ignore; `ask` does not race the call against it. A call still
/// running keeps the store and its lock: an immediate reopen fails.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn review_stop_does_not_cut_a_call_in_progress() {
    let dir = tempfile::tempdir().unwrap();
    let host = Host::new(64, Duration::from_secs(60), |blocks, _, _| {
        Box::pin(async move {
            tokio::time::sleep(Duration::from_secs(2)).await;
            End::ok(line300(&blocks))
        })
    });
    let mem = Memory::open(dir.path(), host.clone()).unwrap();
    mem.push(vec![long(0)]).unwrap();
    tokio::time::sleep(Duration::from_millis(100)).await;
    mem.stop();
    drop(mem);
    tokio::time::sleep(Duration::from_millis(200)).await;
    let again = Memory::open(dir.path(), host.clone());
    let locked = matches!(again, Err(StoreError::Locked));
    if let Ok(m) = again {
        m.stop();
    }
    assert!(
        !locked,
        "200 ms after stop(), the conversation is still locked by a call stop() did not cut"
    );
}

/// A host answering `Lost` (its own cancel, not ours) makes `build` fail; the task then pumps and
/// starts the same node again at once: a hot loop with no delay.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn review_a_lost_answer_respawns_the_job_in_a_hot_loop() {
    let dir = tempfile::tempdir().unwrap();
    let host = Host::new(64, Duration::from_secs(60), |_, _, _| {
        ready(End::failed(Stop::Lost, "cancelled by the connector"))
    });
    let mem = Memory::open(dir.path(), host.clone()).unwrap();
    mem.push(vec![long(0)]).unwrap();
    tokio::time::sleep(Duration::from_millis(300)).await;
    mem.stop();
    let calls = host.calls();
    println!("compactor calls in 300 ms for one node: {calls}");
    assert!(calls < 50, "{calls} calls in 300 ms");
}

/// `jobs() == 0` (a provider declaring no concurrency) stalls everything, even nodes that need no
/// call: `starts` breaks before storing free nodes; a turn waits forever.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn review_zero_jobs_stalls_even_free_nodes() {
    let dir = tempfile::tempdir().unwrap();
    let host = Host::new(0, Duration::from_secs(60), |blocks, _, _| {
        ready(End::ok(line300(&blocks)))
    });
    let mem = Memory::open(dir.path(), host).unwrap();
    mem.push(vec![NewMsg::new(Kind::User, "hi")]).unwrap();
    let settled = tokio::time::timeout(Duration::from_secs(2), mem.settle(1)).await;
    mem.stop();
    assert!(
        settled.is_ok(),
        "a 2-byte message never becomes its own node"
    );
}

/// AGENTS §9: no panics in library code. `Memory::open` outside a tokio runtime panics
/// (`Handle::current()`) instead of answering an error.
#[test]
fn review_open_outside_a_runtime_panics() {
    let dir = tempfile::tempdir().unwrap();
    let host = Host::new(64, Duration::from_secs(60), |blocks, _, _| {
        ready(End::ok(line300(&blocks)))
    });
    let path = dir.path().to_path_buf();
    let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || {
        Memory::open(&path, host).map(|_| ())
    }));
    assert!(outcome.is_ok(), "Memory::open panicked");
}

/// MEMORY §2.4 ("un enregistrement illisible est ignoré et signalé"), §14 (never blocked). A ready
/// node whose source can't be read is skipped by `starts` (`continue`) and stays ready forever. The
/// start window is "up to the JOBS-th unbuilt leaf", so 64 unreadable leaves (one damaged zstd
/// frame of a sealed segment holds hundreds of messages) freeze every compaction of the chat, and
/// every turn's `settle` waits forever.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn review_unreadable_messages_freeze_the_compactor_and_every_turn() {
    use alpaa_memory::store::{KeptView, MsgRecord, Store};
    let dir = tempfile::tempdir().unwrap();
    // Frames of about 480 messages (two whole, a short third): the first, damaged, holds far
    // more than JOBS leaves.
    let n = 1000u64;
    {
        let (mut s, _, _) = Store::open(dir.path()).unwrap();
        let recs: Vec<MsgRecord> = (0..n)
            .map(|k| MsgRecord {
                kind: Kind::User,
                date: 1_762_550_000_000 + k as i64,
                text: format!(
                    "message {k}: {}",
                    "lorem ipsum dolor sit amet ".repeat((k % 7) as usize + 1)
                ),
                line: None,
                images: vec![],
                imported: false,
                more: false,
            })
            .collect();
        s.append_messages(&recs).unwrap();
        s.roll(1).unwrap();
        s.seal_all().unwrap();
        s.save(KeptView::default(), KeptView::default(), vec![])
            .unwrap();
    }
    // One damaged byte in the first zstd frame (about 480 messages).
    let zst = dir.path().join("main").join("000000.zst");
    let mut b = std::fs::read(&zst).unwrap();
    b[8 + 200] ^= 0x5a;
    std::fs::write(&zst, b).unwrap();
    let host = Host::new(64, Duration::from_millis(50), |blocks, _, _| {
        ready(End::ok(line300(&blocks)))
    });
    let mem = Memory::open(dir.path(), host.clone()).unwrap();
    assert_eq!(mem.count(), n);
    // The last message is readable; its turn still waits.
    // Bounded for a machine under load: what it catches is a wait without end.
    let settled = tokio::time::timeout(Duration::from_secs(20), mem.settle(n)).await;
    mem.stop();
    assert!(
        host.calls() > 0,
        "no compaction at all ran: the window is stuck on unreadable leaves"
    );
    assert!(settled.is_ok(), "a turn waits forever");
}
