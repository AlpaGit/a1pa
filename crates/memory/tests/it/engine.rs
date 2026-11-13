//! The memory engine with a fake compactor (docs/MEMORY.md §12: sizes, fail-safe, order, crash,
//! constant memory, pages, self-healing).

use std::sync::Arc;
use std::time::{Duration, Instant};

use alpaa_core::{Block, BoxFuture, End, Kind, Stop};
use alpaa_memory::text::{NODE, WAIT, cut, flat, over};
use alpaa_memory::{Attempt, CompactorHost, Limits, Memory, NewMsg, Sent};
use parking_lot::Mutex;
use tokio_util::sync::CancellationToken;

type Behavior = Box<dyn Fn(&[Block], Attempt, usize) -> End + Send + Sync>;

/// A compactor that records every call and answers as told.
struct Fake {
    calls: Mutex<Vec<(Vec<Block>, Attempt)>>,
    behavior: Behavior,
    again: Duration,
}

impl Fake {
    fn new(
        behavior: impl Fn(&[Block], Attempt, usize) -> End + Send + Sync + 'static,
    ) -> Arc<Fake> {
        Arc::new(Fake {
            calls: Mutex::new(Vec::new()),
            behavior: Box::new(behavior),
            again: Duration::from_millis(50),
        })
    }

    fn calls(&self) -> Vec<(Vec<Block>, Attempt)> {
        self.calls.lock().clone()
    }
}

/// The `<input>` a task asks to compress.
fn input(blocks: &[Block]) -> String {
    let task = &blocks.last().unwrap().text;
    let task = task.split("\n\nToo long:").next().unwrap();
    let start = task.find("<input>\n").map_or(0, |k| k + 8);
    let end = task.rfind("\n</input>").unwrap_or(task.len());
    task[start..end].to_string()
}

/// A good compactor: a short line naming what it compressed.
fn summary(blocks: &[Block]) -> String {
    let src = flat(&input(blocks));
    let head: String = src.chars().take(60).collect();
    format!("sum[{head}]")
}

impl CompactorHost for Fake {
    fn compact(
        &self,
        blocks: Vec<Block>,
        attempt: Attempt,
        _stop: CancellationToken,
    ) -> BoxFuture<'static, End> {
        let n = {
            let mut calls = self.calls.lock();
            calls.push((blocks.clone(), attempt));
            calls.len()
        };
        let end = (self.behavior)(&blocks, attempt, n);
        Box::pin(async move { end })
    }

    fn again(&self) -> Duration {
        self.again
    }
}

fn long(k: usize) -> NewMsg {
    let kind = if k.is_multiple_of(2) {
        Kind::User
    } else {
        Kind::Agent
    };
    NewMsg::new(
        kind,
        format!(
            "message {k} {}",
            "lorem ipsum dolor sit amet, consectetur adipiscing elit ".repeat(20)
        ),
    )
}

/// Until nothing builds or waits, or the deadline.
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
            panic!("still building after {within:?}: {:?}", mem.snapshot());
        }
        // A timer would round each look up to the system tick (about 16 ms on Windows).
        tokio::task::yield_now().await;
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn short_messages_are_their_own_nodes_without_any_call() {
    let dir = tempfile::tempdir().unwrap();
    let fake = Fake::new(|b, _, _| End::ok(summary(b)));
    let mem = Memory::open(dir.path(), fake.clone()).unwrap();
    mem.push(
        (0..64)
            .map(|k| NewMsg::new(Kind::User, format!("hi {k}")))
            .collect(),
    )
    .unwrap();
    idle(&mem, Duration::from_secs(5)).await;
    // Leaves fit; merges of two short lines fit too, up the tree while they stay under 512 bytes.
    assert!(
        fake.calls().iter().all(|(b, _)| !b
            .last()
            .unwrap()
            .text
            .starts_with("Compaction: compress"))
    );
    assert_eq!(mem.zoom(0, 2, 0), "0+1|user: hi 0\n1+1|user: hi 1");
    mem.stop();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn compactions_get_the_exact_task_and_never_a_placeholder_or_half_a_message() {
    let dir = tempfile::tempdir().unwrap();
    let fake = Fake::new(|b, _, _| End::ok(summary(b)));
    let mem = Memory::open(dir.path(), fake.clone()).unwrap();
    mem.push((0..40).map(long).collect()).unwrap();
    idle(&mem, Duration::from_secs(10)).await;
    let calls = fake.calls();
    assert!(!calls.is_empty());
    for (blocks, _) in &calls {
        let all: String = blocks.iter().map(|b| b.text.as_str()).collect();
        assert!(!all.contains(WAIT), "a compaction saw a placeholder");
        assert!(blocks[0].text.starts_with("<chat>"));
        assert!(blocks.iter().filter(|b| b.mark).count() <= 1);
        assert!(!blocks.last().unwrap().mark);
        let task = &blocks.last().unwrap().text;
        assert!(
            task.starts_with("Compaction: compress message ")
                || task.starts_with("Compaction: merge lines ")
        );
        assert!(task.ends_with("\n</input>"));
    }
    // A leaf's compaction sees only lines before its message.
    let leaf = calls
        .iter()
        .find(|(b, _)| {
            b.last()
                .unwrap()
                .text
                .starts_with("Compaction: compress message 30 ")
        })
        .unwrap();
    let view: String = leaf.0[..leaf.0.len() - 1]
        .iter()
        .map(|b| b.text.as_str())
        .collect();
    for line in view.lines().filter(|l| l.contains('|')) {
        let head = line.split('|').next().unwrap();
        let (id, n) = head.split_once('+').unwrap();
        let last = id.parse::<u64>().unwrap() + n.parse::<u64>().unwrap() - 1;
        assert!(last < 30, "line {head} reaches message 30 or past it");
    }
    mem.stop();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_line_too_long_is_asked_again_with_the_note_and_the_shortest_is_kept() {
    let dir = tempfile::tempdir().unwrap();
    // Every try too long, each a little shorter: 5 tries, the shortest kept.
    let fake = Fake::new(|b, _, _| {
        let tries = b.iter().filter(|x| x.text.starts_with("Too long:")).count();
        let _ = tries;
        let retry = b.last().unwrap().text.starts_with("Too long:");
        let len = if retry { 600 - 10 * (b.len() % 7) } else { 700 };
        End::ok("w".repeat(len))
    });
    let mem = Memory::open(dir.path(), fake.clone()).unwrap();
    mem.push(vec![long(0)]).unwrap();
    idle(&mem, Duration::from_secs(10)).await;
    let calls = fake.calls();
    assert_eq!(calls.len(), 5, "TRIES tries for one node");
    let first = &calls[0].0;
    for (blocks, _) in &calls[1..] {
        // Same blocks as the first try, plus the note only.
        assert_eq!(&blocks[..first.len()], &first[..]);
        assert_eq!(blocks.len(), first.len() + 1);
        assert!(
            blocks
                .last()
                .unwrap()
                .text
                .starts_with("Too long: your last line for this <input> was ")
        );
    }
    assert_eq!(calls[1].0.last().unwrap().text, over(&"w".repeat(700)));
    let kept = mem.zoom(0, 1, 0);
    assert!(kept.starts_with("0+0|user: message 0"), "{kept}");
    let node = mem.snapshot().view[0].text.clone().unwrap();
    assert!(
        node.len() < 700 && node.len() > NODE,
        "the shortest of the too-long lines: {}",
        node.len()
    );
    mem.stop();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_outage_delays_a_summary_and_never_clips_it() {
    let dir = tempfile::tempdir().unwrap();
    let fake = Fake::new(|b, _, n| {
        if n <= 3 {
            End::failed(Stop::Down, "overloaded")
        } else {
            End::ok(summary(b))
        }
    });
    let mem = Memory::open(dir.path(), fake.clone()).unwrap();
    mem.push(vec![long(0)]).unwrap();
    idle(&mem, Duration::from_secs(10)).await;
    let node = mem.snapshot().view[0].text.clone().unwrap();
    assert!(
        node.starts_with("sum["),
        "built from an answer, not clipped: {node}"
    );
    assert_eq!(fake.calls().len(), 4);
    mem.stop();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_refusal_clips_only_that_node() {
    let dir = tempfile::tempdir().unwrap();
    let fake = Fake::new(|b, _, _| {
        if input(b).contains("message 1 ") {
            End::failed(Stop::Fail, "refused")
        } else {
            End::ok(summary(b))
        }
    });
    let mem = Memory::open(dir.path(), fake.clone()).unwrap();
    let msgs: Vec<NewMsg> = (0..2).map(long).collect();
    let source = format!("a1pa: {}", msgs[1].text);
    mem.push(msgs).unwrap();
    idle(&mem, Duration::from_secs(10)).await;
    let snap = mem.snapshot();
    let lines: Vec<String> = snap
        .view
        .iter()
        .map(|l| l.text.clone().unwrap_or_default())
        .collect();
    let clipped = cut(&flat(&source)).to_string();
    assert!(lines.iter().any(|l| l == &clipped) || mem.level(0, 1, 1)[0].1 == clipped);
    assert!(mem.level(0, 0, 1)[0].1.starts_with("sum["));
    mem.stop();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_turn_waiting_during_an_outage_gets_the_fallback_compactor() {
    let dir = tempfile::tempdir().unwrap();
    // The usual compactor is down; only an urgent try (the fallback) answers.
    let fake = Arc::new(Fake {
        calls: Mutex::new(Vec::new()),
        behavior: Box::new(|b, a, _| {
            if a.urgent {
                End::ok(summary(b))
            } else {
                End::failed(Stop::Down, "down")
            }
        }),
        again: Duration::from_secs(60),
    });
    let mem = Memory::open(dir.path(), fake.clone()).unwrap();
    mem.push((0..3).map(long).collect()).unwrap();
    tokio::time::sleep(Duration::from_millis(50)).await;
    let start = Instant::now();
    tokio::time::timeout(Duration::from_secs(5), mem.settle(3))
        .await
        .expect("settled without waiting the outage out")
        .unwrap();
    assert!(start.elapsed() < Duration::from_secs(5));
    assert!(fake.calls().iter().any(|(_, a)| a.urgent));
    mem.stop();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_reopened_memory_renders_the_same_view_byte_for_byte() {
    let dir = tempfile::tempdir().unwrap();
    let limits = Limits {
        high: 12_000,
        seen: 3_000,
    };
    let fake = Fake::new(|b, _, _| End::ok(summary(b)));
    let before = {
        let mem = Memory::open_with(dir.path(), fake.clone(), limits).unwrap();
        for chunk in (0..400).collect::<Vec<_>>().chunks(10) {
            mem.push(chunk.iter().map(|&k| long(k)).collect()).unwrap();
            idle(&mem, Duration::from_secs(20)).await;
        }
        let blocks = mem.view(mem.count());
        assert!(
            mem.snapshot().view.iter().any(|l| l.part.l > 0),
            "batches happened"
        );
        // Closed, not just stopped: the folder is opened again at once, and a stopped memory
        // frees its lock only when its last job lets go (`Locked` on a loaded machine).
        mem.close().await;
        blocks
    };
    let mem = Memory::open_with(dir.path(), fake, limits).unwrap();
    idle(&mem, Duration::from_secs(20)).await;
    assert_eq!(mem.view(mem.count()), before);
    mem.stop();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn memory_is_bounded_by_the_views_not_the_chat() {
    let dir = tempfile::tempdir().unwrap();
    let limits = Limits {
        high: 16_000,
        seen: 4_000,
    };
    let fake = Fake::new(|b, _, _| End::ok(summary(b)));
    let mem = Memory::open_with(dir.path(), fake, limits).unwrap();
    let mut peaks = Vec::new();
    for round in 0..6 {
        for chunk in (0..500).collect::<Vec<_>>().chunks(25) {
            mem.push(chunk.iter().map(|&k| long(round * 500 + k)).collect())
                .unwrap();
            idle(&mem, Duration::from_secs(30)).await;
        }
        let s = mem.snapshot();
        peaks.push(s.held);
        assert!(
            s.held <= 4 * (s.view.len() + s.seen_lines) + 128,
            "held {} for {} lines",
            s.held,
            s.view.len()
        );
    }
    println!("node texts held in RAM after each 500 messages: {peaks:?}");
    assert!(
        peaks[5] < peaks[1] * 2,
        "RAM grows with the chat: {peaks:?}"
    );
    mem.stop();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn long_texts_go_in_pages_and_zoom_pages_them() {
    let dir = tempfile::tempdir().unwrap();
    let fake = Fake::new(|b, _, _| End::ok(summary(b)));
    let mem = Memory::open(dir.path(), fake).unwrap();
    let text = "abcdefghij".repeat(7_000); // 70,000 characters: 3 pages
    let pages = mem
        .push(vec![NewMsg::new(Kind::User, text.clone())])
        .unwrap();
    assert_eq!(pages.len(), 3);
    assert!(pages[0].more && pages[1].more && !pages[2].more);
    assert_eq!(mem.count(), 3);
    assert_eq!(mem.say(0, 3).0, text);
    assert_eq!(mem.whole(0), 0);
    let zoomed = mem.zoom(0, 1, 0);
    assert!(zoomed.starts_with("0+0|user: abcdefghij"));
    assert!(zoomed.len() < 31_000);
    assert!(mem.zoom(3, 2, 0).starts_with(
        "No line 3+2: n is a power of 2, id a multiple of n. The tree's roots: 0+2, 2+1."
    ));
    assert!(mem.date(0).len() == 19, "{}", mem.date(0));
    assert_eq!(mem.date(9), "No message 9.");
    mem.stop();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_message_a_call_gets_smaller_goes_whole_or_not_at_all() {
    let dir = tempfile::tempdir().unwrap();
    let fake = Fake::new(|b, _, _| End::ok(summary(b)));
    let mem = Memory::open(dir.path(), fake).unwrap();
    // Seven pages, then a short message.
    mem.push(vec![
        NewMsg::new(Kind::User, "x".repeat(200_000)),
        NewMsg::new(Kind::User, "ok"),
    ])
    .unwrap();
    assert_eq!(mem.count(), 8);
    // As the journal holds it, its first pages go in the view.
    assert_eq!(mem.whole(0), 3);
    // Sent as a short note, it goes whole from its first page.
    let small = Sent {
        start: 0,
        end: 7,
        less: 199_000,
    };
    assert_eq!(mem.whole_sent(0, &[small]), 0);
    // Still past the call's room: all of it in the view, never its first pages alone.
    let big = Sent {
        less: 1_000,
        ..small
    };
    assert_eq!(mem.whole_sent(0, &[big]), 7);
    mem.stop();
    // The last message, still past the room, goes by its pages, as any message.
    let dir = tempfile::tempdir().unwrap();
    let fake = Fake::new(|b, _, _| End::ok(summary(b)));
    let alone = Memory::open(dir.path(), fake).unwrap();
    alone
        .push(vec![NewMsg::new(Kind::User, "x".repeat(200_000))])
        .unwrap();
    assert_eq!(alone.whole_sent(0, &[big]), alone.whole(0));
    assert_eq!(alone.whole_sent(0, &[small]), 0);
    alone.stop();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_view_never_holds_a_whole_long_message() {
    let dir = tempfile::tempdir().unwrap();
    let fake = Fake::new(|b, _, _| End::ok(summary(b)));
    let mem = Memory::open(dir.path(), fake).unwrap();
    mem.push(vec![
        NewMsg::new(Kind::Echo, "y".repeat(30_000)),
        NewMsg::new(Kind::User, "ok"),
    ])
    .unwrap();
    idle(&mem, Duration::from_secs(10)).await;
    let view: String = mem.view(2).iter().map(|b| b.text.as_str()).collect();
    assert!(view.len() < 2 * NODE + 64, "{} bytes", view.len());
    mem.stop();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_branch_keeps_the_parents_lines_byte_for_byte_and_leaves_it_untouched() {
    let parent_dir = tempfile::tempdir().unwrap();
    let branch_dir = tempfile::tempdir().unwrap();
    let limits = Limits {
        high: 12_000,
        seen: 3_000,
    };
    let fake = Fake::new(|b, _, _| End::ok(summary(b)));
    let parent = Memory::open_with(parent_dir.path(), fake.clone(), limits).unwrap();
    for chunk in (0..300).collect::<Vec<_>>().chunks(10) {
        parent
            .push(chunk.iter().map(|&k| long(k)).collect())
            .unwrap();
        idle(&parent, Duration::from_secs(20)).await;
    }
    let k = 250;
    let parent_view = parent.view(parent.count());
    let parent_lines: Vec<String> = parent_view
        .iter()
        .flat_map(|b| b.text.lines().map(str::to_string).collect::<Vec<_>>())
        .collect();
    let branch = parent.fork(k, branch_dir.path(), fake.clone()).unwrap();
    idle(&branch, Duration::from_secs(20)).await;
    assert_eq!(branch.count(), k);
    assert_eq!(branch.message(k - 1), parent.message(k - 1));
    // Every parent line wholly before k opens the branch's view, in the same order and bytes.
    let before: Vec<&String> = parent_lines
        .iter()
        .filter(|l| l.contains('|'))
        .take_while(|l| {
            let head = l.split('|').next().unwrap();
            let (id, n) = head.split_once('+').unwrap();
            id.parse::<u64>().unwrap() + n.parse::<u64>().unwrap() <= k
        })
        .collect();
    let branch_lines: Vec<String> = branch
        .view(k)
        .iter()
        .flat_map(|b| b.text.lines().map(str::to_string).collect::<Vec<_>>())
        .collect();
    let branch_lines: Vec<&String> = branch_lines.iter().filter(|l| l.contains('|')).collect();
    assert!(!before.is_empty());
    assert_eq!(&branch_lines[..before.len()], &before[..]);
    // The parent goes on as before.
    assert_eq!(parent.count(), 300);
    assert_eq!(parent.view(parent.count()), parent_view);
    branch
        .push(vec![NewMsg::new(Kind::User, "a different future")])
        .unwrap();
    assert_eq!(branch.count(), k + 1);
    assert_eq!(parent.count(), 300);
    parent.stop();
    branch.stop();
}
