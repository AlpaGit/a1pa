//! Rescue of summaries a turn needs, without disturbing patient primaries.

use super::*;

/// Completing a waited leaf can leave the next leaf behind merges already queued at rest.
#[tokio::test(start_paused = true)]
async fn a_merge_gains_priority_when_the_waited_leaf_before_it_finishes() {
    struct Queued {
        jobs: AtomicUsize,
        merges: AtomicUsize,
        leaf_started: AtomicBool,
        changed: tokio::sync::Notify,
        leaf_gate: Arc<tokio::sync::Semaphore>,
    }
    impl CompactorHost for Queued {
        fn compact(
            &self,
            _: Vec<Block>,
            _: Attempt,
            _: CancellationToken,
        ) -> BoxFuture<'static, End> {
            panic!("promotion should finish before a rescue is needed");
        }
        fn compact_promotable(
            &self,
            blocks: Vec<Block>,
            _: Attempt,
            _: CancellationToken,
            priority: CancellationToken,
        ) -> BoxFuture<'static, End> {
            let task = task(&blocks);
            if task.starts_with("Compaction: compress message 8 ") {
                self.leaf_started.store(true, Ordering::SeqCst);
                self.changed.notify_one();
                let gate = Arc::clone(&self.leaf_gate);
                return Box::pin(async move {
                    let _permit = gate.acquire().await.unwrap();
                    End::ok(line300(&blocks))
                });
            }
            if task.starts_with("Compaction: merge lines ") {
                self.merges.fetch_add(1, Ordering::SeqCst);
                self.changed.notify_one();
                return Box::pin(async move {
                    priority.cancelled().await;
                    End::ok(line300(&blocks))
                });
            }
            ready(End::ok(line300(&blocks)))
        }
        fn jobs(&self) -> usize {
            self.jobs.load(Ordering::SeqCst)
        }
    }
    let dir = tempfile::tempdir().unwrap();
    let host = Arc::new(Queued {
        jobs: AtomicUsize::new(64),
        merges: AtomicUsize::new(0),
        leaf_started: AtomicBool::new(false),
        changed: tokio::sync::Notify::new(),
        leaf_gate: Arc::new(tokio::sync::Semaphore::new(0)),
    });
    let mem = Memory::open(dir.path(), host.clone()).unwrap();
    // Start the leaves together, then let their completion fill four slots with three
    // queued merges and leaf 8. This isolates the change of blocker, without any timers.
    mem.push((0..9).map(long).collect()).unwrap();
    host.jobs.store(4, Ordering::SeqCst);
    tokio::time::timeout(Duration::from_secs(1), async {
        while host.merges.load(Ordering::SeqCst) < 3 || !host.leaf_started.load(Ordering::SeqCst) {
            host.changed.notified().await;
        }
    })
    .await
    .unwrap();
    mem.push(vec![long(9)]).unwrap();
    let pending = mem.pending(10);
    assert_eq!(pending.leaves, 2, "one running leaf and one queued leaf");
    assert_eq!(pending.building_leaves, 1);
    assert_eq!(pending.building_merges, 3, "the other slots hold merges");
    let settling = mem.settle(10);
    tokio::pin!(settling);
    tokio::select! {
        biased;
        _ = &mut settling => panic!("leaf 8 is still held"),
        _ = tokio::task::yield_now() => {}
    }
    let status = mem.status();
    assert_eq!(status.waiting_before, Some(10));
    assert_eq!(status.pending, pending);
    host.leaf_gate.add_permits(1);
    let result = tokio::time::timeout(Duration::from_secs(1), &mut settling).await;
    mem.stop();
    result
        .expect("the queued merges did not notice the new blocker")
        .unwrap();
    assert!(built(&mem, Part::leaf(9)));
    assert_eq!(mem.pending(10).leaves, 0, "the turn's summaries are ready");
    assert_eq!(mem.status().waiting_before, None);
    assert_eq!(mem.message(9).unwrap().text, long(9).text);
}

/// A background call already in admission gains priority without a second model request.
#[tokio::test(start_paused = true)]
async fn a_queued_summary_is_promoted_when_a_turn_starts_waiting() {
    struct Queued {
        started: tokio::sync::Notify,
        calls: AtomicUsize,
    }
    impl CompactorHost for Queued {
        fn compact(
            &self,
            _: Vec<Block>,
            _: Attempt,
            _: CancellationToken,
        ) -> BoxFuture<'static, End> {
            panic!("no rescue should be needed");
        }
        fn compact_promotable(
            &self,
            blocks: Vec<Block>,
            attempt: Attempt,
            _: CancellationToken,
            priority: CancellationToken,
        ) -> BoxFuture<'static, End> {
            assert!(!attempt.urgent);
            assert!(!priority.is_cancelled());
            self.calls.fetch_add(1, Ordering::SeqCst);
            self.started.notify_one();
            Box::pin(async move {
                priority.cancelled().await;
                End::ok(line300(&blocks))
            })
        }
    }
    let dir = tempfile::tempdir().unwrap();
    let host = Arc::new(Queued {
        started: tokio::sync::Notify::new(),
        calls: AtomicUsize::new(0),
    });
    let mem = Memory::open(dir.path(), host.clone()).unwrap();
    mem.push(vec![long(0)]).unwrap();
    tokio::time::timeout(Duration::from_secs(1), host.started.notified())
        .await
        .unwrap();
    tokio::time::timeout(Duration::from_secs(1), mem.settle(1))
        .await
        .expect("promotion wakes the existing call before the rescue deadline")
        .unwrap();
    assert_eq!(host.calls.load(Ordering::SeqCst), 1);
    assert!(built(&mem, Part::leaf(0)));
    assert_eq!(mem.message(0).unwrap().text, long(0).text);
    mem.stop();
}

/// Releasing one of several occupied merge slots is enough to start a turn's queued leaf.
#[tokio::test(start_paused = true)]
async fn only_one_merge_is_rescued_to_free_a_slot_for_a_waiting_leaf() {
    let dir = tempfile::tempdir().unwrap();
    let merges = Arc::new(AtomicUsize::new(0));
    let rescues = Arc::new(AtomicUsize::new(0));
    let wake = Arc::new(tokio::sync::Notify::new());
    let (running, rescue_calls, changed) =
        (Arc::clone(&merges), Arc::clone(&rescues), Arc::clone(&wake));
    let host = Host::new(4, Duration::from_secs(60), move |blocks, attempt, stop| {
        if !task(&blocks).starts_with("Compaction: merge lines ") {
            return ready(End::ok(line300(&blocks)));
        }
        if attempt.failures > 0 {
            rescue_calls.fetch_add(1, Ordering::SeqCst);
            return Box::pin(async move {
                tokio::time::sleep(Duration::from_secs(1)).await;
                End::ok(line300(&blocks))
            });
        }
        running.fetch_add(1, Ordering::SeqCst);
        changed.notify_one();
        Box::pin(async move {
            stop.cancelled().await;
            End::failed(Stop::Lost, "stopped")
        })
    });
    let mem = Memory::open(dir.path(), host).unwrap();
    mem.push((0..8).map(long).collect()).unwrap();
    mem.settle(8).await.unwrap();
    tokio::time::timeout(Duration::from_secs(20), async {
        while merges.load(Ordering::SeqCst) < 4 {
            wake.notified().await;
        }
    })
    .await
    .unwrap();
    mem.push(vec![long(8)]).unwrap();
    tokio::time::timeout(Duration::from_secs(32), mem.settle(9))
        .await
        .unwrap()
        .unwrap();
    mem.stop();
    assert!(built(&mem, Part::leaf(8)));
    assert_eq!(
        rescues.load(Ordering::SeqCst),
        1,
        "one freed slot is enough; other merges stay patient"
    );
}

/// A turn already waiting when the job starts also gets a fallback if its first call hangs.
#[tokio::test(start_paused = true)]
async fn an_initially_urgent_summary_races_a_fallback_when_its_first_call_hangs() {
    let dir = tempfile::tempdir().unwrap();
    let host = Host::new(64, Duration::from_secs(60), |blocks, attempt, stop| {
        if attempt.failures > 0 {
            return ready(End::ok(line300(&blocks)));
        }
        assert!(attempt.urgent, "the turn registered before the job started");
        Box::pin(async move {
            stop.cancelled().await;
            End::failed(Stop::Lost, "stopped")
        })
    });
    let compactor: Arc<dyn CompactorHost> = host.clone();
    let mem = Memory::open(dir.path(), compactor).unwrap();
    mem.push(vec![long(0)]).unwrap();
    let settled = mem.settle(1);
    tokio::pin!(settled);
    assert!(
        tokio::time::timeout(Duration::from_secs(29), &mut settled)
            .await
            .is_err(),
        "a healthy call gets thirty seconds before a speculative rescue"
    );
    assert_eq!(host.calls(), 1);
    let settled = tokio::time::timeout(Duration::from_secs(2), &mut settled).await;
    mem.stop();
    assert!(
        settled.is_ok(),
        "an already urgent summary never tried its fallback"
    );
    settled.unwrap().unwrap();
    assert!(built(&mem, Part::leaf(0)), "the fallback wrote the leaf");
}

/// A failed or stalled rescue is replaced; a later rescue can finish the same leaf.
#[tokio::test(start_paused = true)]
async fn a_stalled_summary_gets_another_rescue_after_the_first_one_fails_or_hangs() {
    for rescue_fails in [true, false] {
        let dir = tempfile::tempdir().unwrap();
        let calls = Arc::new(AtomicUsize::new(0));
        let seen = Arc::clone(&calls);
        let host = Host::new(1, Duration::from_secs(60), move |blocks, _, stop| {
            let call = seen.fetch_add(1, Ordering::SeqCst);
            if call >= 2 {
                return ready(End::ok(line300(&blocks)));
            }
            if call == 1 && rescue_fails {
                return ready(End::failed(Stop::Down, "rescue unavailable"));
            }
            Box::pin(async move {
                stop.cancelled().await;
                End::failed(Stop::Lost, "stopped")
            })
        });
        let mem = Memory::open(dir.path(), host).unwrap();
        mem.push(vec![long(0)]).unwrap();
        tokio::time::timeout(Duration::from_secs(65), mem.settle(1))
            .await
            .expect("a later rescue finishes the leaf")
            .unwrap();
        assert!(built(&mem, Part::leaf(0)));
        assert_eq!(mem.message(0).unwrap().text, long(0).text);
        mem.stop();
    }
}

/// A healthy primary still wins when its rescue fails before it finishes.
#[tokio::test(start_paused = true)]
async fn a_primary_summary_can_finish_after_its_rescue_failed() {
    let dir = tempfile::tempdir().unwrap();
    let host = Host::new(1, Duration::from_secs(60), |_, attempt, _| {
        Box::pin(async move {
            if attempt.failures > 0 {
                return End::failed(Stop::Down, "rescue unavailable");
            }
            tokio::time::sleep(Duration::from_secs(40)).await;
            End::ok("Primary summary")
        })
    });
    let mem = Memory::open(dir.path(), host).unwrap();
    mem.push(vec![long(0)]).unwrap();
    tokio::time::timeout(Duration::from_secs(45), mem.settle(1))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(mem.level(0, 0, 1)[0].1, "Primary summary");
    mem.stop();
}

/// A slow backup eventually receives enough uninterrupted time even with a hung primary.
#[tokio::test(start_paused = true)]
async fn a_slow_rescue_can_finish_after_an_earlier_rescue_timed_out() {
    let dir = tempfile::tempdir().unwrap();
    let host = Host::new(1, Duration::from_secs(60), |_, attempt, stop| {
        Box::pin(async move {
            if attempt.failures == 0 {
                stop.cancelled().await;
                return End::failed(Stop::Lost, "stopped");
            }
            tokio::time::sleep(Duration::from_secs(40)).await;
            End::ok("Slow rescue summary")
        })
    });
    let mem = Memory::open(dir.path(), host).unwrap();
    mem.push(vec![long(0)]).unwrap();
    tokio::time::timeout(Duration::from_secs(105), mem.settle(1))
        .await
        .expect("the next rescue gets more than forty seconds")
        .unwrap();
    assert_eq!(mem.level(0, 0, 1)[0].1, "Slow rescue summary");
    mem.stop();
}

/// A merge occupying the only slot receives rescue when a new turn needs a queued leaf.
#[tokio::test(start_paused = true)]
async fn a_hanging_merge_cannot_starve_a_leaf_a_turn_waits_on() {
    let dir = tempfile::tempdir().unwrap();
    let calls = Arc::new(AtomicUsize::new(0));
    let seen = Arc::clone(&calls);
    let host = Host::new(1, Duration::from_secs(60), move |blocks, attempt, stop| {
        let call = seen.fetch_add(1, Ordering::SeqCst);
        if call != 2 || attempt.failures > 0 {
            return ready(End::ok(line300(&blocks)));
        }
        Box::pin(async move {
            stop.cancelled().await;
            End::failed(Stop::Lost, "stopped")
        })
    });
    let mem = Memory::open(dir.path(), host).unwrap();
    mem.push(vec![long(0), long(1)]).unwrap();
    mem.settle(2).await.unwrap();
    tokio::time::timeout(Duration::from_secs(1), async {
        while calls.load(Ordering::SeqCst) < 3 {
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    mem.push(vec![long(2)]).unwrap();
    tokio::time::timeout(Duration::from_secs(31), mem.settle(3))
        .await
        .expect("the queued leaf was held behind a hanging merge")
        .unwrap();
    assert!(built(&mem, Part::leaf(2)));
    mem.stop();
}
