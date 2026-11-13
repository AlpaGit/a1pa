//! Smart-Compact off and on again (docs/MEMORY.md §9 bis): off, the journal takes everything and
//! nothing builds; on again, what it left out builds in the background, and no turn waits for it.

use std::sync::Arc;
use std::time::Duration;

use alpaa_core::{Block, BoxFuture, End, Kind};
use alpaa_memory::{Attempt, CompactorHost, Memory, NewMsg, Summaries};
use futures::FutureExt;
use parking_lot::Mutex;
use tokio::sync::watch;
use tokio_util::sync::CancellationToken;

/// How long a test waits at most for what should come at once: a guard, never a pace.
const GUARD: Duration = Duration::from_secs(10);

/// Records each task's first line (`asked` counts them); answers a 300-byte line at once, but
/// for the messages below `held`, which wait until `open` says so.
struct Host {
    tasks: Mutex<Vec<String>>,
    asked: watch::Sender<usize>,
    held: u64,
    open: watch::Receiver<bool>,
}

impl Host {
    fn new(held: u64) -> (Arc<Host>, watch::Sender<bool>) {
        let (tx, rx) = watch::channel(false);
        let host = Arc::new(Host {
            tasks: Mutex::new(Vec::new()),
            asked: watch::Sender::new(0),
            held,
            open: rx,
        });
        (host, tx)
    }

    fn tasks(&self) -> Vec<String> {
        self.tasks.lock().clone()
    }

    /// Waits until each of `ks` was asked to be compressed.
    async fn asked_for(&self, ks: std::ops::Range<u64>) {
        let mut asked = self.asked.subscribe();
        let all = asked.wait_for(|_| {
            let tasks = self.tasks.lock();
            ks.clone()
                .all(|k| tasks.iter().any(|t| compressed(t) == Some(k)))
        });
        let done = tokio::time::timeout(GUARD, all).await;
        assert!(
            matches!(done, Ok(Ok(_))),
            "{ks:?} not all asked: {:?}",
            self.tasks()
        );
    }
}

/// The message a compression task names, if it is one.
fn compressed(task: &str) -> Option<u64> {
    task.strip_prefix("Compaction: compress message ")?
        .split_whitespace()
        .next()?
        .parse()
        .ok()
}

impl CompactorHost for Host {
    fn compact(
        &self,
        blocks: Vec<Block>,
        _attempt: Attempt,
        _stop: CancellationToken,
    ) -> BoxFuture<'static, End> {
        let task = blocks.last().map(|b| b.text.clone()).unwrap_or_default();
        let head = task.lines().next().unwrap_or("").to_string();
        self.tasks.lock().push(head.clone());
        self.asked.send_modify(|n| *n += 1);
        let held = compressed(&head).is_some_and(|i| i < self.held);
        let mut open = self.open.clone();
        Box::pin(async move {
            if held {
                let _ = open.wait_for(|o| *o).await;
            }
            End::ok(format!("{head:.<300}"))
        })
    }
}

fn long(k: u64) -> NewMsg {
    let kind = if k.is_multiple_of(2) {
        Kind::User
    } else {
        Kind::Agent
    };
    NewMsg::new(
        kind,
        format!("message {k} {}", "lorem ipsum dolor sit amet ".repeat(25)),
    )
}

/// Waits until nothing builds or waits.
async fn idle(mem: &Memory) {
    tokio::time::timeout(GUARD, async {
        loop {
            // The cheap look first: a snapshot copies every line of the view, under the lock
            // the builders take, and a look that spins on it slows them down.
            if mem.idle() {
                let s = mem.snapshot();
                if s.building == 0 && s.waiting == 0 {
                    return;
                }
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("still building");
}

/// Off: every message is logged, word for word, and nothing builds, not even a line that is its
/// own node; a turn never waits.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn off_logs_everything_and_builds_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let (host, _open) = Host::new(0);
    let mem = Memory::open_as(dir.path(), host.clone(), false, Summaries::Off).unwrap();
    let mut msgs: Vec<NewMsg> = (0..6).map(long).collect();
    msgs.push(NewMsg::new(Kind::User, "short"));
    mem.push(msgs).unwrap();
    let s = mem.snapshot();
    assert_eq!(s.count, 7);
    assert_eq!(s.building, 0, "a call started while off");
    assert!(
        s.view.iter().all(|l| l.text.is_none()),
        "a line built: {s:?}"
    );
    assert_eq!(mem.message(6).map(|r| r.text), Some("short".to_string()));
    assert_eq!(
        mem.settle(7).now_or_never(),
        Some(Ok(())),
        "a turn waited while off"
    );
    tokio::task::yield_now().await;
    assert!(host.tasks().is_empty(), "{:?}", host.tasks());
    mem.close().await;
}

/// Turned off while a turn waits on a summary: the turn goes at once, the call in flight is cut,
/// and its node waits, built once it is on again.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn turned_off_a_waiting_turn_goes_at_once() {
    let dir = tempfile::tempdir().unwrap();
    let (host, open) = Host::new(u64::MAX);
    let mem = Memory::open(dir.path(), host.clone()).unwrap();
    mem.push(vec![long(0)]).unwrap();
    assert_eq!(mem.snapshot().building, 1);
    let waiting = tokio::spawn({
        let mem = mem.clone();
        async move { mem.settle(1).await }
    });
    tokio::task::yield_now().await;
    mem.set_summaries(Summaries::Off);
    let settled = tokio::time::timeout(GUARD, waiting).await;
    assert!(matches!(settled, Ok(Ok(Ok(())))), "{settled:?}");
    idle_or_held(&mem).await;
    assert_eq!(
        mem.snapshot().waiting,
        1,
        "the node waits for Smart-Compact"
    );
    open.send(true).unwrap();
    mem.set_summaries(Summaries::On { behind: 1 });
    idle(&mem).await;
    assert!(mem.snapshot().view[0].text.is_some());
    mem.close().await;
}

/// Waits until no call runs (off: nodes may still wait).
async fn idle_or_held(mem: &Memory) {
    tokio::time::timeout(GUARD, async {
        while mem.snapshot().building > 0 {
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("a call still runs");
}

/// On again after messages logged while off: those build in the background, and a turn waits
/// only for the messages logged since. The next opening keeps it so.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn on_again_what_was_left_out_builds_behind_and_no_turn_waits() {
    let dir = tempfile::tempdir().unwrap();
    // The messages logged while off answer only when the test says.
    let (host, open) = Host::new(6);
    let mem = Memory::open_as(dir.path(), host.clone(), false, Summaries::Off).unwrap();
    mem.push((0..6).map(long).collect()).unwrap();
    mem.set_summaries(Summaries::On { behind: 6 });
    mem.push(vec![long(6), long(7)]).unwrap();
    // The turn waits for 6 and 7 only: 0 to 5 build behind, held by the host meanwhile.
    let settled = tokio::time::timeout(GUARD, mem.settle(8)).await;
    assert_eq!(settled.ok(), Some(Ok(())));
    host.asked_for(0..8).await;
    let view = mem.snapshot().view;
    assert!(view.iter().take(6).all(|l| l.text.is_none()));
    mem.close().await;

    // Reopened with the same start: still behind, still no wait.
    let (host, open2) = Host::new(6);
    let mem =
        Memory::open_as(dir.path(), host.clone(), false, Summaries::On { behind: 6 }).unwrap();
    mem.push(vec![long(8)]).unwrap();
    let settled = tokio::time::timeout(GUARD, mem.settle(9)).await;
    assert_eq!(settled.ok(), Some(Ok(())));
    open2.send(true).unwrap();
    drop(open);
    idle(&mem).await;
    let s = mem.snapshot();
    assert!(s.view.iter().all(|l| l.text.is_some()), "{s:?}");
    mem.close().await;
}

/// A branch of a conversation with Smart-Compact off opens off: the nodes its cut split wait.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_branch_opens_off() {
    let dir = tempfile::tempdir().unwrap();
    let (host, _open) = Host::new(0);
    let mem = Memory::open_as(
        dir.path().join("a").as_path(),
        host.clone(),
        false,
        Summaries::Off,
    )
    .unwrap();
    mem.push((0..5).map(long).collect()).unwrap();
    let branch = mem
        .fork_as(3, &dir.path().join("b"), host.clone(), Summaries::Off)
        .unwrap();
    assert_eq!(branch.count(), 3);
    assert_eq!(branch.snapshot().building, 0);
    tokio::task::yield_now().await;
    assert!(host.tasks().is_empty(), "{:?}", host.tasks());
    branch.close().await;
    mem.close().await;
}
