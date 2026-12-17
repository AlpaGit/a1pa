//! Repair, durability and message boundaries after reopening a conversation.
use std::fs;
use std::time::{Duration, Instant};

use alpaa_core::Kind;
use alpaa_memory::store::{MsgRecord, Store, StoreError};
use alpaa_memory::text::LOST;
use alpaa_memory::{Memory, NewMsg};

#[test]
fn a_message_damaged_on_disk_reads_as_a_placeholder_and_never_blocks() {
    let dir = tempfile::tempdir().unwrap();
    {
        let (mut s, _, _) = Store::open(dir.path()).unwrap();
        let recs: Vec<MsgRecord> = (0..100)
            .map(|k| MsgRecord {
                kind: Kind::User,
                date: 1_762_550_000_000 + k,
                text: format!("short {k}"),
                images: vec![],
                imported: false,
                more: false,
            })
            .collect();
        s.append_messages(&recs).unwrap();
        s.save(&[]).unwrap();
    }
    // Damage message 50's text in the raw segment.
    let seg = dir.path().join("main").join("000000.seg");
    let mut bytes = fs::read(&seg).unwrap();
    let at = bytes.windows(8).position(|w| w == b"short 50").unwrap();
    bytes[at + 2] ^= 0x20;
    fs::write(&seg, bytes).unwrap();
    let mem = Memory::open(dir.path()).unwrap();
    assert_eq!(mem.count(), 100);
    assert_eq!(
        mem.try_message(50).unwrap_err().kind(),
        std::io::ErrorKind::InvalidData
    );
    assert_eq!(mem.say(49, 52).0, format!("short 49{LOST}short 51"));
    assert_eq!(mem.message(51).unwrap().text, "short 51");
    let fork = tempfile::tempdir().unwrap();
    let branch = mem.fork(52, fork.path()).unwrap();
    assert_eq!(branch.say(49, 52).0, format!("short 49{LOST}short 51"));
}

#[test]
fn close_frees_the_folder_at_once() {
    let dir = tempfile::tempdir().unwrap();
    let mem = Memory::open(dir.path()).unwrap();
    mem.push(vec![NewMsg::new(Kind::User, "first")]).unwrap();
    mem.close();
    let again = Memory::open(dir.path()).unwrap();
    assert_eq!(again.count(), 1);
    assert!(matches!(
        mem.push(vec![NewMsg::new(Kind::User, "second")]),
        Err(StoreError::Closed)
    ));
}

#[tokio::test]
async fn what_is_pushed_is_flushed_soon() {
    // The flusher's own path, without the disk's: a flush to the disk itself guards against a
    // machine that stops, which no test sees, and one flusher serves every test of the process,
    // so its batches here waited on all their files (seconds). The other tests skip it too.
    alpaa_memory::store::tests_without_disk_flush();
    let dir = tempfile::tempdir().unwrap();
    let mem = Memory::open(dir.path()).unwrap();
    mem.push(vec![NewMsg::new(Kind::User, "keep this")])
        .unwrap();
    let start = Instant::now();
    // At once on a quiet machine; the bound is far above it, for a machine under load.
    tokio::time::timeout(Duration::from_secs(20), mem.flushed())
        .await
        .expect("durable once its batch is flushed");
    println!("pushed to durable: {:?}", start.elapsed());
    mem.close();
}

#[test]
fn a_fork_never_cuts_a_message() {
    let parent_dir = tempfile::tempdir().unwrap();
    let parent = Memory::open(parent_dir.path()).unwrap();
    let text = "abcdefghij".repeat(7_000);
    parent
        .push(vec![
            NewMsg::new(Kind::User, "first"),
            NewMsg::new(Kind::User, text.clone()),
            NewMsg::new(Kind::User, "next"),
        ])
        .unwrap();
    assert_eq!(parent.count(), 5);
    for (k, kept) in [(2, 1), (3, 1), (4, 4), (5, 5)] {
        let dir = tempfile::tempdir().unwrap();
        let branch = parent.fork(k, dir.path()).unwrap();
        assert_eq!(branch.count(), kept, "a cut at {k}");
        let (got, _) = branch.say(0, kept);
        assert!(
            got == "first" || got == format!("first{text}") || got == format!("first{text}next"),
            "{} characters",
            got.len()
        );
    }
}

/// MEASURE (docs/STORAGE.md §6: a message written in < 1 ms, no flush awaited): `Memory::push`
/// one message at a time while the group commit flushes. Quiet machine,
/// release: p50 ~20 µs, p99 ~0.3 to 0.7 ms (before: p50 ~50 µs, p99 ~20 ms, max ~300 ms).
#[tokio::test]
async fn measure_a_push_never_waits_on_the_disk() {
    let dir = tempfile::tempdir().unwrap();
    let mem = Memory::open(dir.path()).unwrap();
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
    mem.close();
}
