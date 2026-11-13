//! Self-repair and lifetime at the memory's level (docs/MEMORY.md §12.6, §12.11, §14): a lost or
//! damaged view file, a damaged message, closing, durability, calls a model may get wrong.

use std::fs;
use std::sync::Arc;
use std::time::{Duration, Instant};

use alpaa_core::{Block, BoxFuture, End, Kind, Part};
use alpaa_memory::store::{KeptView, MsgRecord, Saved, Store, StoreError};
use alpaa_memory::text::{LOST, flat};
use alpaa_memory::{Attempt, CompactorHost, Limits, Memory, NewMsg};
use tokio_util::sync::CancellationToken;

/// Answers each try at once with a short line naming its input.
struct Quick;

impl CompactorHost for Quick {
    fn compact(
        &self,
        blocks: Vec<Block>,
        _attempt: Attempt,
        _stop: CancellationToken,
    ) -> BoxFuture<'static, End> {
        let task = blocks.last().map(|b| b.text.clone()).unwrap_or_default();
        let input = task.split("<input>\n").nth(1).unwrap_or("").to_string();
        let head: String = flat(&input).chars().take(200).collect();
        Box::pin(async move { End::ok(format!("sum[{head}]")) })
    }
}

/// Never answers, and ignores its token.
struct Hang;

impl CompactorHost for Hang {
    fn compact(
        &self,
        _blocks: Vec<Block>,
        _attempt: Attempt,
        _stop: CancellationToken,
    ) -> BoxFuture<'static, End> {
        Box::pin(std::future::pending())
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

async fn idle(mem: &Memory) {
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
        if start.elapsed() >= Duration::from_secs(20) {
            panic!("still building: {:?}", mem.snapshot());
        }
        // A timer would round each look up to the system tick (about 16 ms on Windows).
        tokio::task::yield_now().await;
    }
}

/// The lines of a rendered view: (first message, count), in order.
fn heads(blocks: &[Block]) -> Vec<(u64, u64)> {
    blocks
        .iter()
        .flat_map(|b| b.text.lines())
        .filter_map(|l| l.split_once('|'))
        .filter_map(|(h, _)| h.split_once('+'))
        .map(|(id, n)| (id.parse().unwrap(), n.parse().unwrap()))
        .collect()
}

/// Lines covering `[0, end)` with no gap, every one built.
fn covers(blocks: &[Block], end: u64) -> bool {
    let mut at = 0;
    for (id, n) in heads(blocks) {
        if id != at {
            return false;
        }
        at += n;
    }
    at == end
}

async fn reopen(dir: &std::path::Path, limits: Limits) -> Memory {
    Memory::open_with(dir, Arc::new(Quick), limits).unwrap()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_deleted_or_damaged_view_file_gives_a_valid_view_and_the_chat_goes_on() {
    let dir = tempfile::tempdir().unwrap();
    let limits = Limits {
        high: 12_000,
        seen: 3_000,
    };
    let mem = reopen(dir.path(), limits).await;
    for chunk in (0..300).collect::<Vec<u64>>().chunks(20) {
        mem.push(chunk.iter().map(|&k| long(k)).collect()).unwrap();
        idle(&mem).await;
    }
    mem.close().await;
    for damage in [None, Some(b"garbage".to_vec())] {
        match &damage {
            None => fs::remove_file(dir.path().join("view.bin")).unwrap(),
            Some(bytes) => fs::write(dir.path().join("view.bin"), bytes).unwrap(),
        }
        let mem = reopen(dir.path(), limits).await;
        let n = mem.count();
        let view = mem.view(n);
        assert!(
            covers(&view, n),
            "the rebuilt view covers the chat: {:?}",
            heads(&view)
        );
        assert!(
            heads(&view).iter().any(|&(_, n)| n > 1),
            "from the highest nodes built, not every message"
        );
        // The conversation goes on.
        mem.push(vec![long(n)]).unwrap();
        tokio::time::timeout(Duration::from_secs(5), mem.settle(n + 1))
            .await
            .unwrap()
            .unwrap();
        assert!(covers(&mem.view(n + 1), n + 1));
        mem.close().await;
    }
}

#[test]
fn the_view_file_is_replaced_whole_and_reloads_identically() {
    let dir = tempfile::tempdir().unwrap();
    let view = KeptView {
        parts: vec![Part::new(2, 0), Part::new(1, 2), Part::new(0, 6)],
        batch: true,
    };
    let seen = KeptView {
        parts: vec![Part::new(2, 0), Part::new(2, 1)],
        batch: false,
    };
    let before = {
        let (mut s, _, _) = Store::open(dir.path()).unwrap();
        s.append_messages(
            &(0..7)
                .map(|k| MsgRecord {
                    kind: Kind::User,
                    date: k,
                    text: format!("m{k}"),
                    line: None,
                    images: vec![],
                    imported: false,
                    more: false,
                })
                .collect::<Vec<_>>(),
        )
        .unwrap();
        s.save(view.clone(), seen.clone(), b"state".to_vec())
            .unwrap();
        assert!(
            !dir.path().join("view.bin.new").exists(),
            "nothing left beside it"
        );
        Saved::read(dir.path()).unwrap()
    };
    // A crash while the next one was written leaves a part of it beside the file: never read.
    fs::write(
        dir.path().join("view.bin.new"),
        &fs::read(dir.path().join("view.bin")).unwrap()[..9],
    )
    .unwrap();
    let (_, saved, opening) = Store::open(dir.path()).unwrap();
    assert!(!opening.no_view && !opening.reindexed);
    let saved = saved.unwrap();
    assert_eq!(saved, before);
    assert_eq!((saved.view, saved.seen), (view, seen));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_message_damaged_on_disk_reads_as_a_placeholder_and_never_blocks() {
    let dir = tempfile::tempdir().unwrap();
    {
        let (mut s, _, _) = Store::open(dir.path()).unwrap();
        let recs: Vec<MsgRecord> = (0..100)
            .map(|k| MsgRecord {
                kind: Kind::User,
                date: 1_762_550_000_000 + k,
                text: format!("short {k}"),
                line: None,
                images: vec![],
                imported: false,
                more: false,
            })
            .collect();
        s.append_messages(&recs).unwrap();
        s.save(KeptView::default(), KeptView::default(), vec![])
            .unwrap();
    }
    // Damage message 50's text in the raw segment.
    let seg = dir.path().join("main").join("000000.seg");
    let mut bytes = fs::read(&seg).unwrap();
    let at = bytes.windows(8).position(|w| w == b"short 50").unwrap();
    bytes[at + 2] ^= 0x20;
    fs::write(&seg, bytes).unwrap();
    let mem = reopen(dir.path(), Limits::default()).await;
    assert_eq!(mem.count(), 100);
    tokio::time::timeout(Duration::from_secs(5), mem.settle(100))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        mem.try_message(50).unwrap_err().kind(),
        std::io::ErrorKind::InvalidData
    );
    assert_eq!(mem.zoom(50, 1, 0), format!("50+0|{LOST}"));
    assert_eq!(mem.say(49, 52).0, format!("short 49{LOST}short 51"));
    assert_eq!(
        mem.level(0, 50, 1),
        vec![(Part::leaf(50), LOST.to_string())]
    );
    assert_eq!(mem.message(51).unwrap().text, "short 51");
    mem.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn close_frees_the_folder_at_once_even_with_a_call_that_hangs() {
    let dir = tempfile::tempdir().unwrap();
    let mem = Memory::open(dir.path(), Arc::new(Hang)).unwrap();
    mem.push(vec![long(0)]).unwrap();
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert_eq!(mem.snapshot().building, 1);
    tokio::time::timeout(Duration::from_secs(2), mem.close())
        .await
        .expect("close waits for no hanging call");
    // The handle still lives, the folder is free.
    let again = Memory::open(dir.path(), Arc::new(Quick)).unwrap();
    assert_eq!(again.count(), 1);
    assert!(matches!(mem.push(vec![long(1)]), Err(StoreError::Closed)));
    again.close().await;
}

/// Let go on the caller's thread (a test's engine dropped), a call under way: the folder is free
/// on the spot, and a later write fails.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn let_go_frees_the_folder_on_the_spot() {
    let dir = tempfile::tempdir().unwrap();
    let mem = Memory::open(dir.path(), Arc::new(Hang)).unwrap();
    mem.push(vec![long(0)]).unwrap();
    mem.let_go();
    let again = Memory::open(dir.path(), Arc::new(Quick)).unwrap();
    assert_eq!(again.count(), 1);
    assert!(matches!(mem.push(vec![long(1)]), Err(StoreError::Closed)));
    again.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn what_is_pushed_is_flushed_soon() {
    // The flusher's own path, without the disk's: a flush to the disk itself guards against a
    // machine that stops, which no test sees, and one flusher serves every test of the process,
    // so its batches here waited on all their files (seconds). The other tests skip it too.
    alpaa_memory::store::tests_without_disk_flush();
    let dir = tempfile::tempdir().unwrap();
    let mem = reopen(dir.path(), Limits::default()).await;
    mem.push(vec![NewMsg::new(Kind::User, "keep this")])
        .unwrap();
    let start = Instant::now();
    // At once on a quiet machine; the bound is far above it, for a machine under load.
    tokio::time::timeout(Duration::from_secs(20), mem.flushed())
        .await
        .expect("durable once its batch is flushed");
    println!("pushed to durable: {:?}", start.elapsed());
    mem.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn calls_out_of_range_never_panic() {
    let dir = tempfile::tempdir().unwrap();
    let mem = reopen(dir.path(), Limits::default()).await;
    mem.push(
        (0..5)
            .map(|k| NewMsg::new(Kind::User, format!("m{k}")))
            .collect(),
    )
    .unwrap();
    for (id, n) in [
        (u64::MAX, 1),
        (u64::MAX - 1, 2),
        (0, 1 << 63),
        (1 << 63, 1 << 63),
        (4, 4),
        (5, 1),
    ] {
        assert!(
            mem.zoom(id, n, 0)
                .starts_with(&format!("No line {id}+{n}: ")),
            "{id}+{n}"
        );
    }
    assert!(mem.zoom(4, 1, usize::MAX).starts_with("4+0|user: "));
    assert!(mem.level(64, 0, 10).is_empty());
    assert!(mem.level(200, 0, 10).is_empty());
    assert!(mem.level(1, u64::MAX, 10).is_empty());
    assert_eq!(mem.level(0, 0, 10).len(), 5);
    assert_eq!(mem.date(u64::MAX), format!("No message {}.", u64::MAX));
    mem.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_fork_never_cuts_a_message_and_keeps_the_parents_limits() {
    let parent_dir = tempfile::tempdir().unwrap();
    let limits = Limits {
        high: 4_000,
        seen: 2_000,
    };
    let parent = reopen(parent_dir.path(), limits).await;
    let text = "abcdefghij".repeat(7_000);
    parent
        .push(vec![
            NewMsg::new(Kind::User, "first"),
            NewMsg::new(Kind::User, text.clone()),
            NewMsg::new(Kind::User, "next"),
        ])
        .unwrap();
    assert_eq!(parent.count(), 5);
    idle(&parent).await;
    for (k, kept) in [(2, 1), (3, 1), (4, 4), (5, 5)] {
        let dir = tempfile::tempdir().unwrap();
        let branch = parent.fork(k, dir.path(), Arc::new(Quick)).unwrap();
        assert_eq!(branch.count(), kept, "a cut at {k}");
        let (got, _) = branch.say(0, kept);
        assert!(
            got == "first" || got == format!("first{text}") || got == format!("first{text}next"),
            "{} characters",
            got.len()
        );
        branch.close().await;
    }
    // The branch merges as its parent does.
    let dir = tempfile::tempdir().unwrap();
    let branch = parent.fork(5, dir.path(), Arc::new(Quick)).unwrap();
    for chunk in (0..60).collect::<Vec<u64>>().chunks(10) {
        branch
            .push(chunk.iter().map(|&k| long(k)).collect())
            .unwrap();
        idle(&branch).await;
    }
    let s = branch.snapshot();
    assert!(
        s.view_bytes <= limits.high,
        "{} bytes over the parent's {}",
        s.view_bytes,
        limits.high
    );
    branch.close().await;
    parent.close().await;
}

/// MEASURE (docs/STORAGE.md §6: a message written in < 1 ms, no flush awaited): `Memory::push`
/// one message at a time while summaries build and the group commit flushes. Quiet machine,
/// release: p50 ~20 µs, p99 ~0.3 to 0.7 ms (before: p50 ~50 µs, p99 ~20 ms, max ~300 ms).
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn measure_a_push_never_waits_on_the_disk() {
    let dir = tempfile::tempdir().unwrap();
    let mem = reopen(dir.path(), Limits::default()).await;
    let mut lat = Vec::new();
    // Enough pushes for a median while flushes run under them (each flush takes milliseconds).
    for k in 0..600u64 {
        let msg = NewMsg::new(
            Kind::User,
            format!(
                "message {k} {}",
                "lorem ipsum dolor sit amet ".repeat(3 + (k % 20) as usize)
            ),
        );
        let t = Instant::now();
        mem.push(vec![msg]).unwrap();
        lat.push(t.elapsed().as_secs_f64() * 1e6);
        if k % 10 == 0 {
            tokio::task::yield_now().await;
        }
    }
    lat.sort_by(f64::total_cmp);
    let p = |q: f64| lat[((lat.len() - 1) as f64 * q) as usize];
    println!(
        "Memory::push one message: p50 {:.0} µs, p99 {:.0} µs, p99.9 {:.0} µs, max {:.0} µs",
        p(0.5),
        p(0.99),
        p(0.999),
        p(1.0)
    );
    assert!(p(0.5) < 1000.0, "p50 {:.0} µs", p(0.5));
    mem.close().await;
}

/// Every compactor down while a turn waits: a few quick tries, then waits, never a hot loop. On
/// the runtime's own clock, paused: the tries counted in a second do not depend on how busy the
/// machine is.
#[tokio::test(start_paused = true)]
async fn a_turn_waiting_on_a_dead_fallback_makes_no_hot_loop() {
    struct Down(std::sync::atomic::AtomicUsize);
    impl CompactorHost for Down {
        fn compact(
            &self,
            _blocks: Vec<Block>,
            _attempt: Attempt,
            _stop: CancellationToken,
        ) -> BoxFuture<'static, End> {
            self.0.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            Box::pin(async { End::failed(alpaa_core::Stop::Down, "down") })
        }
    }
    let dir = tempfile::tempdir().unwrap();
    let host = Arc::new(Down(std::sync::atomic::AtomicUsize::new(0)));
    let mem = Memory::open(dir.path(), host.clone()).unwrap();
    mem.push(vec![long(0)]).unwrap();
    assert!(
        tokio::time::timeout(Duration::from_secs(1), mem.settle(1))
            .await
            .is_err()
    );
    let calls = host.0.load(std::sync::atomic::Ordering::SeqCst);
    println!("calls in 1 s with every compactor down and a turn waiting: {calls}");
    assert!((2..10).contains(&calls), "{calls} calls");
    mem.close().await;
}
