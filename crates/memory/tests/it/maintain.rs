//! Maintenance at rest reports what it did (docs/STORAGE.md §5): the segments sealed, the bytes
//! their sealed copies hold and the bytes that freed, and nothing failed or lost.

use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::sync::atomic::Ordering::SeqCst;
use std::time::{Duration, Instant};

use alpaa_core::{Block, BoxFuture, End, Kind};
use alpaa_memory::{Attempt, CompactorHost, Memory, NewMsg};
use tokio_util::sync::CancellationToken;

/// A compactor that answers a short line (the messages here never need one).
struct Short;

impl CompactorHost for Short {
    fn compact(
        &self,
        _blocks: Vec<Block>,
        _attempt: Attempt,
        _stop: CancellationToken,
    ) -> BoxFuture<'static, End> {
        Box::pin(async { End::ok("sum".to_string()) })
    }

    fn again(&self) -> Duration {
        Duration::from_millis(50)
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_maintenance_pass_says_what_it_sealed_and_freed() {
    let dir = tempfile::tempdir().unwrap();
    let mem = Memory::open(dir.path(), Arc::new(Short)).unwrap();
    // Short lines (their own nodes, no call), alike enough to compress well.
    mem.push(
        (0..2000)
            .map(|k| NewMsg::new(Kind::User, format!("message {k}: the same words, again")))
            .collect(),
    )
    .unwrap();
    let start = Instant::now();
    while !mem.idle() {
        assert!(start.elapsed() < Duration::from_secs(10), "never idle");
        // A timer would round each look up to the system tick (about 16 ms on Windows).
        tokio::task::yield_now().await;
    }
    let before = mem.disk_bytes().unwrap();
    // Every active segment holding anything is closed and sealed.
    let pass = mem.maintain(1).await.unwrap();
    assert!(pass.sealed >= 1, "{pass:?}");
    assert!(pass.failed.is_empty(), "{pass:?}");
    assert!(pass.written > 0 && pass.freed > pass.written, "{pass:?}");
    assert_eq!(pass.later, 0, "every raw copy went: {pass:?}");
    assert_eq!(pass.kept_sealed, 0, "nothing was sealed before: {pass:?}");
    let after = mem.disk_bytes().unwrap();
    assert!(
        format!("{after:?}") != format!("{before:?}"),
        "the files changed"
    );
    // Nothing left to do: an empty pass.
    let again = mem.maintain(1).await.unwrap();
    assert_eq!((again.sealed, again.freed), (0, 0), "{again:?}");
    assert_eq!(
        again.kept_sealed, pass.written,
        "what is sealed is kept: {again:?}"
    );
    // Every message still reads.
    assert!(mem.zoom(0, 1, 0).contains("message 0:"));
    mem.stop();
}

/// Holds the first pump after a summary started, until told: one slot, so that pump is the job's
/// end, caught at its start.
struct Gate {
    called: AtomicBool,
    held: AtomicBool,
    at: std::sync::Mutex<std::sync::mpsc::Sender<()>>,
    go: std::sync::Mutex<std::sync::mpsc::Receiver<()>>,
}

impl CompactorHost for Gate {
    fn compact(
        &self,
        _blocks: Vec<Block>,
        _attempt: Attempt,
        _stop: CancellationToken,
    ) -> BoxFuture<'static, End> {
        self.called.store(true, SeqCst);
        Box::pin(async { End::ok("sum".to_string()) })
    }

    fn jobs(&self) -> usize {
        if self.called.load(SeqCst) && !self.held.swap(true, SeqCst) {
            let _ = self.at.lock().unwrap().send(());
            let _ = self.go.lock().unwrap().recv();
        }
        1
    }
}

/// A job's end lets its slot go, then starts the next jobs: in between nothing runs, and yet
/// nodes wait to build. The memory is not idle there, or maintenance at rest would close its
/// segments under the builds (failed on the code the review found).
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn between_one_job_and_the_next_the_memory_is_not_idle() {
    let dir = tempfile::tempdir().unwrap();
    let (at_tx, at_rx) = std::sync::mpsc::channel();
    let (go_tx, go_rx) = std::sync::mpsc::channel();
    let gate = Arc::new(Gate {
        called: false.into(),
        held: false.into(),
        at: std::sync::Mutex::new(at_tx),
        go: std::sync::Mutex::new(go_rx),
    });
    let mem = Memory::open(dir.path(), gate).unwrap();
    // Lines too long to merge without a call: each merge is a job.
    mem.push(
        (0..8)
            .map(|k| NewMsg::new(Kind::User, format!("{k} {}", "words ".repeat(60))))
            .collect(),
    )
    .unwrap();
    let caught =
        tokio::task::spawn_blocking(move || at_rx.recv_timeout(Duration::from_secs(10)).is_ok())
            .await
            .unwrap();
    assert!(caught, "no job ended");
    let idle = mem.idle();
    go_tx.send(()).unwrap();
    assert!(!idle, "idle between one job and the next");
    mem.stop();
}

/// A raw copy that cannot go yet (another process holds it) is no failure: the sealed copy
/// serves at once, every message still reads, and the next opening removes what was left.
#[test]
fn a_raw_copy_left_behind_is_no_failure() {
    use alpaa_memory::store::{MsgRecord, Store, seal_file};
    let dir = tempfile::tempdir().unwrap();
    let (mut store, _, _) = Store::open(dir.path()).unwrap();
    let recs: Vec<MsgRecord> = (0..200)
        .map(|k| MsgRecord {
            kind: Kind::User,
            date: 0,
            text: format!("message {k}: the same words, again"),
            line: None,
            images: vec![],
            imported: false,
            more: false,
        })
        .collect();
    store.append_messages(&recs).unwrap();
    store.roll(1).unwrap();
    let (log, raw) = store.unsealed().into_iter().next().unwrap();
    let sealed = seal_file(&raw).unwrap();
    // Stands for a copy the system keeps a moment longer: its removal fails.
    let kept = raw.with_extension("held");
    std::fs::rename(&raw, &kept).unwrap();
    assert!(
        !store.install_sealed(log, &sealed).unwrap(),
        "installed, raw left"
    );
    assert_eq!(store.message(7).unwrap().unwrap().text, recs[7].text);
    store.close();
    std::fs::rename(&kept, &raw).unwrap();
    let (store, _, _) = Store::open(dir.path()).unwrap();
    assert!(!raw.exists(), "the opening removed the raw copy left");
    assert_eq!(store.message(199).unwrap().unwrap().text, recs[199].text);
}
