//! Which summaries start when (docs/MEMORY.md §4.1, §4.4, §7, §12.4, §12.8, §12.11): the order of
//! the queues, a paused import, a view for a model with a small context.

use std::sync::Arc;
use std::time::{Duration, Instant};

use alpaa_core::{Block, BoxFuture, End, Kind};
use alpaa_memory::{Attempt, CompactorHost, Limits, Memory, NewMsg};
use parking_lot::Mutex;
use tokio_util::sync::CancellationToken;

/// Records each task's first line; answers a 300-byte line after `pace`.
struct Recorder {
    tasks: Mutex<Vec<String>>,
    jobs: usize,
    pace: Duration,
}

impl Recorder {
    fn new(jobs: usize, pace: Duration) -> Arc<Recorder> {
        Arc::new(Recorder {
            tasks: Mutex::new(Vec::new()),
            jobs,
            pace,
        })
    }

    fn tasks(&self) -> Vec<String> {
        self.tasks.lock().clone()
    }
}

impl CompactorHost for Recorder {
    fn compact(
        &self,
        blocks: Vec<Block>,
        _attempt: Attempt,
        _stop: CancellationToken,
    ) -> BoxFuture<'static, End> {
        let task = blocks.last().map(|b| b.text.clone()).unwrap_or_default();
        let head = task.lines().next().unwrap_or("").to_string();
        self.tasks.lock().push(head.clone());
        let pace = self.pace;
        Box::pin(async move {
            // No pace: no timer either (a zero sleep still waits for the timer's next turn,
            // a system tick on Windows).
            if pace.is_zero() {
                tokio::task::yield_now().await;
            } else {
                tokio::time::sleep(pace).await;
            }
            End::ok(format!("{head:.<300}"))
        })
    }

    fn jobs(&self) -> usize {
        self.jobs
    }
}

fn long(k: u64) -> NewMsg {
    NewMsg::new(
        if k.is_multiple_of(2) {
            Kind::User
        } else {
            Kind::Agent
        },
        format!("message {k} {}", "lorem ipsum dolor sit amet ".repeat(25)),
    )
}

async fn idle(mem: &Memory, within: Duration) {
    let start = Instant::now();
    loop {
        // The cheap look first: a snapshot copies every line of the view, under the lock the
        // builders take, and a look that spins on it slows them down.
        if mem.idle() {
            let s = mem.snapshot();
            if s.building == 0 && s.waiting == 0 {
                return;
            }
        }
        if start.elapsed() >= within {
            panic!("still building: {:?}", mem.snapshot());
        }
        // A timer would round each look up to the system tick (about 16 ms on Windows).
        tokio::task::yield_now().await;
    }
}

/// §12.8: nodes start by `ctx`, a merge first at a tie (one job at a time shows the order).
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn nodes_start_in_ctx_order_a_merge_first_at_a_tie() {
    let dir = tempfile::tempdir().unwrap();
    let host = Recorder::new(1, Duration::from_millis(5));
    let mem = Memory::open(dir.path(), host.clone()).unwrap();
    mem.push((0..4).map(long).collect()).unwrap();
    idle(&mem, Duration::from_secs(10)).await;
    let short = |t: &str| {
        t.split(" into one line")
            .next()
            .unwrap_or(t)
            .trim_end_matches(", adjacent,")
            .to_string()
    };
    let order: Vec<String> = host.tasks().iter().map(|t| short(t)).collect();
    assert_eq!(
        order,
        [
            "Compaction: compress message 0",
            "Compaction: compress message 1",
            // ctx 2: the merge 0+2 and the message 2; the merge first.
            "Compaction: merge lines 0+1 and 1+1",
            "Compaction: compress message 2",
            "Compaction: compress message 3",
            // ctx 4: 2+2, then 0+4 (its half).
            "Compaction: merge lines 2+1 and 3+1",
            "Compaction: merge lines 0+2 and 2+2",
        ]
    );
    mem.close().await;
}

/// §4.4, §12.4: a paused import makes no call; resumed, it builds.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_paused_import_makes_no_call_until_resumed() {
    let dir = tempfile::tempdir().unwrap();
    let host = Recorder::new(64, Duration::ZERO);
    let mem = Memory::open(dir.path(), host.clone()).unwrap();
    mem.pause_imports();
    let imported = (0..6)
        .map(|k| NewMsg {
            imported: true,
            ..long(k)
        })
        .collect();
    mem.push(imported).unwrap();
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert!(
        host.tasks().is_empty(),
        "a paused import called the compactor: {:?}",
        host.tasks()
    );
    // The chat's side is never held: a message of the chat after the import still builds.
    mem.push(vec![long(6)]).unwrap();
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(
        host.tasks(),
        ["Compaction: compress message 6 into one line of at most 512 bytes"]
    );
    mem.resume_imports();
    idle(&mem, Duration::from_secs(10)).await;
    assert!(
        host.tasks()
            .iter()
            .any(|t| t.starts_with("Compaction: compress message 0 "))
    );
    mem.close().await;
}

/// §9, §12.4: an imported conversation opens and reads without a call, again and again, until
/// the chat's first message lets its imports' summaries start; once written in, it opens as any.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_imported_conversation_makes_no_call_until_written_in() {
    let dir = tempfile::tempdir().unwrap();
    let host = Recorder::new(64, Duration::ZERO);
    let imported: Vec<NewMsg> = (0..6)
        .map(|k| NewMsg {
            imported: true,
            ..long(k)
        })
        .collect();
    let mem = Memory::open_imported(dir.path(), host.clone()).unwrap();
    mem.push(imported).unwrap();
    tokio::time::sleep(Duration::from_millis(200)).await;
    mem.close().await;
    let mem = Memory::open_imported(dir.path(), host.clone()).unwrap();
    assert_eq!(mem.message(5).map(|r| r.imported), Some(true));
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert!(
        host.tasks().is_empty(),
        "an unopened import called the compactor: {:?}",
        host.tasks()
    );
    // The chat's first message: the import's summaries start with its own.
    mem.push(vec![long(6)]).unwrap();
    idle(&mem, Duration::from_secs(10)).await;
    let tasks = host.tasks();
    for k in 0..7 {
        let head = format!("Compaction: compress message {k} ");
        assert!(tasks.iter().any(|t| t.starts_with(&head)), "{tasks:?}");
    }
    mem.close().await;
    // Written in: nothing holds its imports any more, those still to come build at once.
    let mem = Memory::open_imported(dir.path(), host.clone()).unwrap();
    let before = host.tasks().len();
    mem.push(vec![NewMsg {
        imported: true,
        ..long(7)
    }])
    .unwrap();
    idle(&mem, Duration::from_secs(10)).await;
    assert!(host.tasks().len() > before);
    mem.close().await;
}

/// §7, §12.11: a model whose context can't hold the view gets a coarser one, made of the same
/// tree's nodes, that fits; the view itself is untouched.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_small_context_view_fits_its_budget() {
    let dir = tempfile::tempdir().unwrap();
    let host = Recorder::new(64, Duration::ZERO);
    let mem = Memory::open(dir.path(), host.clone()).unwrap();
    for chunk in (0..400).collect::<Vec<u64>>().chunks(25) {
        mem.push(chunk.iter().map(|&k| long(k)).collect()).unwrap();
        idle(&mem, Duration::from_secs(20)).await;
    }
    let n = mem.count();
    let bytes = |blocks: &[Block]| blocks.iter().map(|b| b.text.len()).sum::<usize>();
    let full = mem.view(n);
    assert!(bytes(&full) > 40_000, "{} bytes", bytes(&full));
    for budget in [24_000usize, 8_000, 3_000] {
        let small = mem.view_within(n, budget as u64);
        assert!(
            bytes(&small) <= budget,
            "{} bytes for a budget of {budget}",
            bytes(&small)
        );
        // Contiguous lines over the whole chat, one mark.
        let mut at = 0u64;
        for line in small
            .iter()
            .flat_map(|b| b.text.lines())
            .filter(|l| l.contains('|'))
        {
            let (id, count) = line.split('|').next().unwrap().split_once('+').unwrap();
            assert_eq!(id.parse::<u64>().unwrap(), at);
            at += count.parse::<u64>().unwrap();
        }
        assert_eq!(at, n);
        assert_eq!(small.iter().filter(|b| b.mark).count(), 1);
    }
    assert_eq!(mem.view(n), full, "the view itself never changes");
    mem.close().await;
}

/// Another conversation's context, read off this one's memory without a call: its key points,
/// the compactions' view (coarse, bounded, the whole chat), or its turns' view, oldest first;
/// neither names a line.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn key_points_are_the_coarsest_view_read_without_a_call() {
    let dir = tempfile::tempdir().unwrap();
    let limits = Limits {
        high: 12_000,
        seen: 3_000,
    };
    let host = Recorder::new(64, Duration::ZERO);
    let mem = Memory::open_with(dir.path(), host.clone(), limits).unwrap();
    for chunk in (0..200).collect::<Vec<u64>>().chunks(10) {
        mem.push(chunk.iter().map(|&k| long(k)).collect()).unwrap();
        idle(&mem, Duration::from_secs(20)).await;
    }
    let calls = host.tasks().len();
    let bytes = |lines: &[String]| lines.iter().map(String::len).sum::<usize>();
    let points = mem.lines_for(true);
    let view = mem.lines_for(false);
    // 60 KB of messages: the key points hold within the compactions' view, the view within its own.
    assert!(!points.is_empty());
    assert!(bytes(&points) as u64 <= limits.seen, "{}", bytes(&points));
    assert!(bytes(&view) as u64 <= limits.high, "{}", bytes(&view));
    assert!(bytes(&points) < bytes(&view));
    assert_eq!(view.len(), mem.snapshot().view.len());
    assert!(points.iter().chain(&view).all(|l| !l.contains('|')));
    assert_eq!(host.tasks().len(), calls, "no model was asked");
    mem.close().await;
}
