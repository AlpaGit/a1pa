//! The queue of a conversation's turns: what a failed call gives back, the order of messages,
//! stops and wake-ups, branches (docs/MEMORY.md §7 and §8, AGENTS.md §3).

use crate::common;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use alpaa_core::{End, Event, Kind, Stop};
use alpaa_engine::config::ConnectorKind;
use alpaa_engine::{EngineEvent, FailureKind, TurnState};
use common::*;
use futures::FutureExt;

/// Inbox receipt is not submission: a promoted message can still be withdrawn, including its
/// files, without logging it or confusing another message with exactly the same text.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn send_now_stays_retractable_until_the_connector_claims_it() {
    let dir = tempfile::tempdir().unwrap();
    let gate = Arc::new(tokio::sync::Semaphore::new(0));
    let ready = Arc::clone(&gate);
    let a = Fake::new(move |mut c: Call| {
        let gate = Arc::clone(&ready);
        async move {
            let _permit = gate.acquire().await.unwrap();
            let say = tokio::time::timeout(Duration::from_secs(20), c.inbox.recv())
                .await
                .unwrap()
                .unwrap();
            assert_eq!(say.text, "same words");
            reply(&c.events, "received once")
        }
        .boxed()
    });
    let (engine, mut rx) = engine(
        dir.path(),
        vec![("a", ConnectorKind::AnthropicAccount, a.clone())],
    );
    let meta = engine.create();
    engine.send(&meta.id, "begin".into());
    until(&mut rx, Duration::from_secs(20), running).await;
    let file = engine
        .put_file("cancelled.txt".into(), b"must never reach the journal")
        .unwrap();
    engine.send_now_out(
        &meta.id,
        alpaa_engine::conversations::Out {
            text: "same words".into(),
            files: vec![file.clone()],
        },
    );
    engine.send_now(&meta.id, "same words".into());
    let queued = engine
        .conversations()
        .into_iter()
        .find(|m| m.id == meta.id)
        .unwrap()
        .queue;
    assert_eq!(queued.len(), 2);
    assert_ne!(queued[0].id, queued[1].id);
    // A second promotion neither logs nor submits the same ticket twice.
    engine.send_queued(&meta.id, queued[0].id);
    let cancelled = engine.unqueue(&meta.id, queued[0].id).unwrap();
    assert_eq!(cancelled.text, "same words");
    assert_eq!(cancelled.files, vec![file]);
    assert!(engine.unqueue(&meta.id, queued[0].id).is_none());
    gate.add_permits(1);
    let evs = until(&mut rx, Duration::from_secs(20), replied).await;
    let users: Vec<_> = evs
        .iter()
        .filter_map(|e| match e {
            EngineEvent::Logged { roots, .. } => Some(roots),
            _ => None,
        })
        .flatten()
        .filter(|r| r.kind == Kind::User)
        .collect();
    assert_eq!(users.len(), 1);
    assert_eq!(users[0].text, "same words");
    assert_eq!(a.calls.load(Ordering::SeqCst), 1);
    assert!(
        engine
            .conversations()
            .into_iter()
            .find(|m| m.id == meta.id)
            .unwrap()
            .queue
            .is_empty()
    );
    assert!(
        engine.unqueue(&meta.id, queued[1].id).is_none(),
        "already handed on"
    );
    shut_down(engine).await;
}

// On the paused clock, which the limits' wall clock follows in a test: the reset a second away
// comes, and goes by, as the test's time does.
#[tokio::test(start_paused = true)]
async fn a_stop_cancels_the_wake_up_and_gives_the_message_back_to_the_draft() {
    let dir = tempfile::tempdir().unwrap();
    let a = Fake::new(at_limit(1));
    let (engine, mut rx) = engine(
        dir.path(),
        vec![("a", ConnectorKind::AnthropicAccount, a.clone())],
    );
    let meta = engine.create();
    engine.send(&meta.id, "keep me".into());
    until(&mut rx, Duration::from_secs(20), |e| {
        matches!(
            e,
            EngineEvent::Turn {
                state: TurnState::Waiting { .. },
                ..
            }
        )
    })
    .await;
    engine.stop(&meta.id);
    let evs = until(
        &mut rx,
        Duration::from_secs(20),
        |e| matches!(e, EngineEvent::Draft { text, .. } if text == "keep me"),
    )
    .await;
    assert!(evs.iter().any(idle));
    // Past the reset (the limit lifted on the paused clock): nothing is asked again.
    during(&mut rx, Duration::from_millis(1600)).await;
    assert!(
        engine.connectors()[0].limited.is_none(),
        "the reset went by"
    );
    assert_eq!(a.calls.load(Ordering::SeqCst), 1);
    assert_eq!(engine.conversations()[0].draft, "keep me");
    shut_down(engine).await;
}

// On the paused clock, as above.
#[tokio::test(start_paused = true)]
async fn the_trash_cancels_the_wake_up_too() {
    let dir = tempfile::tempdir().unwrap();
    let a = Fake::new(at_limit(1));
    let (engine, mut rx) = engine(
        dir.path(),
        vec![("a", ConnectorKind::AnthropicAccount, a.clone())],
    );
    let meta = engine.create();
    engine.send(&meta.id, "hello".into());
    until(&mut rx, Duration::from_secs(20), |e| {
        matches!(
            e,
            EngineEvent::Turn {
                state: TurnState::Waiting { .. },
                ..
            }
        )
    })
    .await;
    engine.trash(&meta.id);
    during(&mut rx, Duration::from_millis(1600)).await;
    assert!(
        engine.connectors()[0].limited.is_none(),
        "the reset went by"
    );
    assert_eq!(a.calls.load(Ordering::SeqCst), 1);
    shut_down(engine).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_message_handed_to_a_call_that_fails_goes_again_with_the_next_one() {
    let dir = tempfile::tempdir().unwrap();
    let a = Fake::new(|mut c: Call| {
        async move {
            if c.n > 1 {
                return reply(&c.events, "both");
            }
            // The first call takes the second message between tool calls, then the service fails.
            let got = tokio::time::timeout(Duration::from_secs(20), c.inbox.recv()).await;
            assert!(matches!(got, Ok(Some(_))), "no message handed to the call");
            End::failed(Stop::Down, "the service is down")
        }
        .boxed()
    });
    let (engine, mut rx) = engine(
        dir.path(),
        vec![("a", ConnectorKind::AnthropicApi, a.clone())],
    );
    let meta = engine.create();
    engine.send(&meta.id, "first".into());
    until(&mut rx, Duration::from_secs(20), running).await;
    engine.send_now(&meta.id, "second".into());
    until(&mut rx, Duration::from_secs(20), |e| {
        failure(e, FailureKind::Down)
    })
    .await;
    // Asked again now rather than after the wait.
    engine.resume(&meta.id);
    until(&mut rx, Duration::from_secs(20), replied).await;
    let last = turn_text(a.turn_asks().last().unwrap());
    assert!(last.contains("first") && last.contains("second"), "{last}");
    assert!(last.find("first") < last.find("second"));
    engine.shutdown();
}

/// Messages sent from several threads at once while short turns keep ending: each one is
/// queued behind a turn that will send it, or sent at once, never left queued with nothing
/// coming to send it.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn messages_sent_while_turns_end_never_stay_queued() {
    let dir = tempfile::tempdir().unwrap();
    let a = Fake::new(|c: Call| {
        async move {
            // Turns of every length, down to none: their ends fall among the sends.
            let wait = (c.n * 7919) % 3;
            if wait > 0 {
                tokio::time::sleep(Duration::from_millis(wait as u64)).await;
            }
            reply(&c.events, "ok")
        }
        .boxed()
    });
    let (engine, mut rx) = engine(
        dir.path(),
        vec![("a", ConnectorKind::AnthropicApi, a.clone())],
    );
    let engine = Arc::new(engine);
    let meta = engine.create();
    let (threads, each) = (4usize, 60usize);
    let senders: Vec<_> = (0..threads)
        .map(|t| {
            let (engine, id) = (engine.clone(), meta.id.clone());
            std::thread::spawn(move || {
                for k in 0..each {
                    engine.send(&id, format!("t{t} m{k}"));
                    // Uneven gaps, some none: sends land before, during and after turn ends.
                    let gap = ((t * 31 + k * 17) % 5) as u64 * 150;
                    std::thread::sleep(Duration::from_micros(gap));
                }
            })
        })
        .collect();
    for s in senders {
        s.join().unwrap();
    }
    let mut logged = 0;
    let start = Instant::now();
    while logged < threads * each {
        let left = Duration::from_secs(30).saturating_sub(start.elapsed());
        let ev = tokio::time::timeout(left, rx.recv()).await;
        let Ok(Some(ev)) = ev else {
            panic!(
                "{logged} of {} logged; still queued: {:?}",
                threads * each,
                engine.conversations()[0].queue
            );
        };
        if let EngineEvent::Logged { roots, .. } = &ev {
            logged += roots.iter().filter(|r| r.kind == Kind::User).count();
        }
    }
    until(&mut rx, Duration::from_secs(20), idle).await;
    during(&mut rx, Duration::from_millis(200)).await;
    assert!(engine.conversations()[0].queue.is_empty());
    engine.shutdown();
}

/// A message queued behind messages being logged, which then start no turn (here the memory
/// cannot open, so they go back to the draft): no turn's end is coming to send it, so the end
/// of the logging does. It is never left queued; it cannot be logged either, so it joins the
/// draft, never lost.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_message_queued_behind_messages_that_start_no_turn_is_not_left_queued() {
    let dir = tempfile::tempdir().unwrap();
    let (engine, _rx) = engine(
        dir.path(),
        vec![("a", ConnectorKind::AnthropicApi, Fake::new(ok("ok")))],
    );
    let meta = engine.create();
    // A folder where the memory's lock file goes: it cannot open.
    let folder = alpaa_engine::config::Paths::in_dir(dir.path())
        .conversations()
        .join(&meta.id);
    std::fs::create_dir_all(folder.join("lock")).unwrap();
    engine.send_now(&meta.id, "first".into());
    // While "first" is being logged, this one waits in the queue behind it.
    engine.send(&meta.id, "second".into());
    let start = Instant::now();
    loop {
        let m = engine.conversations()[0].clone();
        if m.queue.is_empty() && m.draft.contains("second") && m.draft.contains("first") {
            break;
        }
        assert!(
            start.elapsed() < Duration::from_secs(20),
            "left queued: {:?}, draft {:?}",
            m.queue,
            m.draft
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    engine.shutdown();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn messages_sent_in_a_burst_are_logged_in_order_and_all_answered() {
    let dir = tempfile::tempdir().unwrap();
    let n = 40;
    let last = format!("message {}", n - 1);
    let a = Fake::new(move |c: Call| {
        let answered_last = turn_text(&c.ask).ends_with(&last);
        async move {
            tokio::time::sleep(Duration::from_millis(3)).await;
            reply(&c.events, if answered_last { "last reply" } else { "ok" })
        }
        .boxed()
    });
    let (engine, mut rx) = engine(
        dir.path(),
        vec![("a", ConnectorKind::AnthropicApi, a.clone())],
    );
    let meta = engine.create();
    for k in 0..n {
        engine.send(&meta.id, format!("message {k}"));
    }
    let mut logged = Vec::new();
    let mut last_answered = false;
    let start = Instant::now();
    loop {
        assert!(start.elapsed() < Duration::from_secs(20), "{logged:?}");
        let ev = tokio::time::timeout(
            Duration::from_secs(20).saturating_sub(start.elapsed()),
            rx.recv(),
        )
        .await
        .unwrap()
        .unwrap();
        if let EngineEvent::Logged { roots, .. } = &ev {
            last_answered |= roots
                .iter()
                .any(|r| r.kind == Kind::Agent && r.text == "last reply");
            logged.extend(
                roots
                    .iter()
                    .filter(|r| r.kind == Kind::User)
                    .map(|r| r.text.clone()),
            );
        }
        // An earlier turn's Idle may follow the last user's Logged. Only the unique reply
        // proves that the call containing the final message has actually answered.
        if logged.len() == n && last_answered && idle(&ev) {
            break;
        }
    }
    let want: Vec<String> = (0..n).map(|k| format!("message {k}")).collect();
    assert_eq!(logged, want);
    // Each one reached a call, whole.
    let asked: Vec<String> = a
        .turn_asks()
        .iter()
        .flat_map(|ask| {
            let text = turn_text(ask);
            let msgs = text.strip_prefix(HEAD).unwrap_or("").to_string();
            msgs.split("\n\n").map(str::to_string).collect::<Vec<_>>()
        })
        .collect();
    for w in &want {
        assert!(asked.contains(w), "{w} never asked: {asked:?}");
    }
    engine.shutdown();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_branch_opened_at_once_from_everywhere_keeps_its_edited_message() {
    let dir = tempfile::tempdir().unwrap();
    let a = Fake::new(|c: Call| {
        async move {
            let last = turn_text(&c.ask);
            reply(
                &c.events,
                &format!("re: {}", last.lines().last().unwrap_or("")),
            )
        }
        .boxed()
    });
    let (engine, mut rx) = engine(dir.path(), vec![("a", ConnectorKind::AnthropicApi, a)]);
    let meta = engine.create();
    engine.send(&meta.id, "first".into());
    until(&mut rx, Duration::from_secs(20), idle).await;
    engine.send(&meta.id, "second".into());
    until(&mut rx, Duration::from_secs(20), idle).await;
    let branch = engine
        .branch(&meta.id, 2, Some("second, edited".into()))
        .unwrap();
    // The app shows it, loads it, and the user writes again, all at once.
    for _ in 0..5 {
        engine.open(&branch.id);
        engine.load(&branch.id, 0, 10);
    }
    engine.send(&branch.id, "third".into());
    let mut users = Vec::new();
    let start = Instant::now();
    while users.len() < 2 {
        assert!(start.elapsed() < Duration::from_secs(20), "{users:?}");
        let ev = tokio::time::timeout(Duration::from_secs(20), rx.recv())
            .await
            .unwrap()
            .unwrap();
        assert!(!matches!(ev, EngineEvent::Failure { .. }), "{ev:?}");
        if let EngineEvent::Logged { id, roots } = &ev
            && *id == branch.id
        {
            users.extend(
                roots
                    .iter()
                    .filter(|r| r.kind == Kind::User)
                    .map(|r| (r.i, r.text.clone())),
            );
        }
    }
    // The edited message comes first, right after the parent's prefix; then the next one.
    assert_eq!(users[0], (2, "second, edited".to_string()));
    assert_eq!(users[1].1, "third");
    until(
        &mut rx,
        Duration::from_secs(20),
        |e| matches!(e, EngineEvent::Turn { id, state: TurnState::Idle, .. } if *id == branch.id),
    )
    .await;
    engine.load(&branch.id, 0, 2);
    let evs = until(&mut rx, Duration::from_secs(20), |e| {
        matches!(e, EngineEvent::Messages { id, from: 0, roots } if *id == branch.id && roots.len() == 2)
    })
    .await;
    if let Some(EngineEvent::Messages { roots, .. }) = evs.last() {
        let texts: Vec<&str> = roots.iter().map(|r| r.text.as_str()).collect();
        assert_eq!(texts, vec!["first", "re: first"]);
    }
    engine.shutdown();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_regenerated_long_message_goes_whole() {
    let dir = tempfile::tempdir().unwrap();
    let a = Fake::new(ok("answer"));
    let (engine, mut rx) = engine(
        dir.path(),
        vec![("a", ConnectorKind::AnthropicApi, a.clone())],
    );
    let meta = engine.create();
    // Over 30,000 characters: logged in pages.
    let long = format!("{}THE END", "word ".repeat(7_000));
    engine.send(&meta.id, long.clone());
    let evs = until(&mut rx, Duration::from_secs(20), idle).await;
    let pages = evs
        .iter()
        .filter_map(|e| match e {
            EngineEvent::Logged { roots, .. } => {
                Some(roots.iter().filter(|r| r.kind == Kind::User).count())
            }
            _ => None,
        })
        .sum::<usize>();
    assert!(pages >= 2, "{pages} pages");
    let reply_at = pages as u64;
    let branch = engine.branch(&meta.id, reply_at, None).unwrap();
    until(
        &mut rx,
        Duration::from_secs(20),
        |e| matches!(e, EngineEvent::Turn { id, state: TurnState::Idle, .. } if *id == branch.id),
    )
    .await;
    let last = turn_text(a.turn_asks().last().unwrap());
    assert!(last.starts_with(&format!("{HEAD}word word")));
    assert!(last.ends_with("THE END"));
    assert_eq!(last.len(), HEAD.len() + long.len());
    engine.shutdown();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_call_streaming_again_after_a_retry_is_running_again() {
    let dir = tempfile::tempdir().unwrap();
    let a = Fake::new(|c: Call| {
        async move {
            let _ = c.events.send(Event::Retry {
                why: "overloaded".into(),
                wait_ms: 10,
            });
            tokio::time::sleep(Duration::from_millis(20)).await;
            reply(&c.events, "back")
        }
        .boxed()
    });
    let (engine, mut rx) = engine(dir.path(), vec![("a", ConnectorKind::AnthropicApi, a)]);
    let meta = engine.create();
    engine.send(&meta.id, "hello".into());
    let evs = until(&mut rx, Duration::from_secs(20), idle).await;
    let states: Vec<&TurnState> = evs
        .iter()
        .filter_map(|e| match e {
            EngineEvent::Turn { state, .. } => Some(state),
            _ => None,
        })
        .collect();
    let waiting = states
        .iter()
        .position(|s| matches!(s, TurnState::Waiting { .. }))
        .expect("a waiting state");
    assert_eq!(states[waiting + 1], &TurnState::Running, "{states:?}");
    engine.shutdown();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_draft_typed_last_is_on_disk_after_shutdown() {
    let dir = tempfile::tempdir().unwrap();
    let (engine, _rx) = engine(
        dir.path(),
        vec![("a", ConnectorKind::AnthropicApi, Fake::new(ok("x")))],
    );
    let meta = engine.create();
    for k in 0..50 {
        engine.set_draft(&meta.id, format!("half typed {k}"));
    }
    engine.shutdown();
    let path = dir
        .path()
        .join("data")
        .join("conversations")
        .join(&meta.id)
        .join("meta.json");
    let text = std::fs::read_to_string(path).unwrap();
    assert!(text.contains("half typed 49"), "{text}");
}
/// A turn that waits for `gate`, then says whether a message reached it within `within`.
fn gated(
    gate: Arc<tokio::sync::Notify>,
    handed: Arc<AtomicBool>,
    within: Duration,
) -> impl Fn(Call) -> futures::future::BoxFuture<'static, End> + Send + Sync {
    move |mut c: Call| {
        let (gate, handed) = (gate.clone(), handed.clone());
        async move {
            if c.n == 1 {
                gate.notified().await;
                // A message is logged (and told) a moment before it is handed over: what is on
                // its way gets `within` to come, taken as soon as it does.
                let got = tokio::time::timeout(within, c.inbox.recv()).await;
                if matches!(got, Ok(Some(_))) {
                    handed.store(true, Ordering::SeqCst);
                }
            }
            reply(&c.events, "ok")
        }
        .boxed()
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_message_sent_during_a_turn_waits_in_the_queue_and_goes_when_it_ends() {
    let dir = tempfile::tempdir().unwrap();
    let gate = Arc::new(tokio::sync::Notify::new());
    let handed = Arc::new(AtomicBool::new(false));
    // A queued message must not reach the call: one that did would come in this moment.
    let a = Fake::new(gated(
        gate.clone(),
        handed.clone(),
        Duration::from_millis(300),
    ));
    let (engine, mut rx) = engine(
        dir.path(),
        vec![("a", ConnectorKind::AnthropicApi, a.clone())],
    );
    let meta = engine.create();
    engine.send(&meta.id, "first".into());
    until(&mut rx, Duration::from_secs(20), running).await;
    engine.send(&meta.id, "second".into());
    assert_eq!(queued(&engine), vec!["second".to_string()]);
    gate.notify_one();
    until(&mut rx, Duration::from_secs(20), replied).await;
    until(&mut rx, Duration::from_secs(20), replied).await;
    assert!(
        !handed.load(Ordering::SeqCst),
        "the queued message reached the running call"
    );
    assert!(engine.conversations()[0].queue.is_empty());
    let asks = a.turn_asks();
    assert_eq!(asks.len(), 2);
    let second = turn_text(&asks[1]);
    assert!(
        second.contains("second") && !second.contains("first"),
        "{second}"
    );
    engine.shutdown();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_stop_gives_the_queue_back_to_the_draft() {
    let dir = tempfile::tempdir().unwrap();
    let a = Fake::new(|c: Call| {
        async move {
            c.stop.cancelled().await;
            End::failed(Stop::Lost, "stopped")
        }
        .boxed()
    });
    let (engine, mut rx) = engine(
        dir.path(),
        vec![("a", ConnectorKind::AnthropicApi, a.clone())],
    );
    let meta = engine.create();
    engine.send(&meta.id, "first".into());
    until(&mut rx, Duration::from_secs(20), running).await;
    engine.send(&meta.id, "second".into());
    engine.send(&meta.id, "third".into());
    engine.stop(&meta.id);
    until(
        &mut rx,
        Duration::from_secs(20),
        |e| matches!(e, EngineEvent::Draft { text, .. } if text == "second\n\nthird"),
    )
    .await;
    during(&mut rx, Duration::from_millis(300)).await;
    let meta = &engine.conversations()[0];
    assert!(meta.queue.is_empty());
    assert_eq!(meta.draft, "second\n\nthird");
    assert_eq!(a.calls.load(Ordering::SeqCst), 1);
    engine.shutdown();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_queued_message_can_be_taken_back_or_sent_now() {
    let dir = tempfile::tempdir().unwrap();
    let gate = Arc::new(tokio::sync::Notify::new());
    let handed = Arc::new(AtomicBool::new(false));
    // The message sent now must reach the call: looked for up to 20 s on a loaded machine,
    // taken as soon as it comes.
    let a = Fake::new(gated(gate.clone(), handed.clone(), Duration::from_secs(20)));
    let (engine, mut rx) = engine(
        dir.path(),
        vec![("a", ConnectorKind::AnthropicApi, a.clone())],
    );
    let meta = engine.create();
    engine.send(&meta.id, "first".into());
    until(&mut rx, Duration::from_secs(20), running).await;
    engine.send(&meta.id, "edit me".into());
    engine.send(&meta.id, "now".into());
    let ids: Vec<u64> = engine.conversations()[0]
        .queue
        .iter()
        .map(|q| q.id)
        .collect();
    assert_eq!(
        engine.unqueue(&meta.id, ids[0]).map(|o| o.text).as_deref(),
        Some("edit me")
    );
    // A second click on the same row: it already left, nothing comes back.
    assert_eq!(engine.unqueue(&meta.id, ids[0]), None);
    assert_eq!(engine.unqueue(&meta.id, u64::MAX), None);
    // The head left: the other row still names its own message. Sent now, twice (a double
    // click): retained once until the connector is ready to take it.
    engine.send_queued(&meta.id, ids[1]);
    engine.send_queued(&meta.id, ids[1]);
    assert_eq!(engine.conversations()[0].queue.len(), 1);
    gate.notify_one();
    until(&mut rx, Duration::from_secs(20), |e| {
        matches!(e, EngineEvent::Logged { roots, .. } if roots.iter().any(|r| r.kind == Kind::User && r.i > 0))
    })
    .await;
    assert!(engine.conversations()[0].queue.is_empty());
    until(&mut rx, Duration::from_secs(20), replied).await;
    assert!(
        handed.load(Ordering::SeqCst),
        "sent now, it did not reach the running call within 20 s"
    );
    // Time for a second copy to be logged, were there one.
    during(&mut rx, Duration::from_millis(300)).await;
    engine.load(&meta.id, 0, 20);
    let evs = until(&mut rx, Duration::from_secs(20), |e| {
        matches!(e, EngineEvent::Messages { .. })
    })
    .await;
    if let Some(EngineEvent::Messages { roots, .. }) = evs.last() {
        let users: Vec<&str> = roots
            .iter()
            .filter(|r| r.kind == Kind::User)
            .map(|r| r.text.as_str())
            .collect();
        assert_eq!(users, vec!["first", "now"]);
    }
    engine.shutdown();
}

/// The texts waiting in the first conversation's queue.
fn queued(engine: &alpaa_engine::Engine) -> Vec<String> {
    engine.conversations()[0]
        .queue
        .iter()
        .map(|q| q.text.clone())
        .collect()
}

/// A turn that runs until it is stopped (the app closing, a crash), then turns that answer.
fn first_turn_hangs() -> impl Fn(Call) -> futures::future::BoxFuture<'static, End> + Send + Sync {
    |c: Call| {
        async move {
            if c.n == 1 {
                c.stop.cancelled().await;
                return End::failed(Stop::Lost, "stopped");
            }
            reply(&c.events, "ok")
        }
        .boxed()
    }
}

/// The next run, with no turn coming to end: the queue an earlier run left goes on its own, in
/// order, once, and the meta is left empty.
async fn the_queue_goes_on_its_own(
    engine: &alpaa_engine::Engine,
    rx: &mut tokio::sync::mpsc::UnboundedReceiver<EngineEvent>,
    a: &Fake,
    id: &str,
) {
    let mut users = Vec::new();
    let start = Instant::now();
    while users.len() < 2 {
        assert!(start.elapsed() < Duration::from_secs(20), "{users:?}");
        let ev = tokio::time::timeout(Duration::from_secs(20), rx.recv())
            .await
            .unwrap()
            .unwrap();
        if let EngineEvent::Logged { id: of, roots } = &ev
            && of == id
        {
            users.extend(
                roots
                    .iter()
                    .filter(|r| r.kind == Kind::User)
                    .map(|r| r.text.clone()),
            );
        }
    }
    assert_eq!(users, vec!["kept".to_string(), "and this".to_string()]);
    until(rx, Duration::from_secs(20), idle).await;
    assert!(queued(engine).is_empty());
    let asks = a.turn_asks();
    assert!(
        asks.iter().any(|ask| turn_text(ask).contains("kept")),
        "the queue never reached a call"
    );
    // Once: nothing is logged or asked again afterwards.
    let evs = during(rx, Duration::from_millis(400)).await;
    assert!(
        !evs.iter()
            .any(|e| matches!(e, EngineEvent::Logged { roots, .. } if roots.iter().any(|r| r.kind == Kind::User))),
        "the queue went twice"
    );
    assert_eq!(a.turn_asks().len(), asks.len());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_queue_survives_a_restart_and_goes() {
    let dir = tempfile::tempdir().unwrap();
    let a = Fake::new(first_turn_hangs());
    let id = {
        let (engine, mut rx) = engine(
            dir.path(),
            vec![("a", ConnectorKind::AnthropicApi, a.clone())],
        );
        let meta = engine.create();
        engine.send(&meta.id, "first".into());
        until(&mut rx, Duration::from_secs(20), running).await;
        engine.send(&meta.id, "kept".into());
        engine.send(&meta.id, "and this".into());
        // The app closing keeps the queue, for next time.
        engine.shutdown();
        assert_eq!(queued(&engine), vec!["kept", "and this"]);
        meta.id
    };
    // The next launch (this test's first engine still holds its locks: the next one works on
    // a copy of what it left).
    let after = tempfile::tempdir().unwrap();
    copy_unlocked(dir.path(), after.path());
    let (engine, mut rx) = engine(
        after.path(),
        vec![("a", ConnectorKind::AnthropicApi, a.clone())],
    );
    the_queue_goes_on_its_own(&engine, &mut rx, &a, &id).await;
    engine.shutdown();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_queue_left_by_a_crash_goes_when_the_conversation_opens() {
    let dir = tempfile::tempdir().unwrap();
    let a = Fake::new(first_turn_hangs());
    let (crashed, mut rx) = engine(
        dir.path(),
        vec![("a", ConnectorKind::AnthropicApi, a.clone())],
    );
    let meta = crashed.create();
    crashed.send(&meta.id, "first".into());
    until(&mut rx, Duration::from_secs(20), running).await;
    crashed.send(&meta.id, "kept".into());
    crashed.send(&meta.id, "and this".into());
    // The queue reaches the disk on its own, with no shutdown to write it.
    let file = alpaa_engine::config::Paths::in_dir(dir.path())
        .conversations()
        .join(&meta.id)
        .join("meta.json");
    let start = Instant::now();
    while !std::fs::read_to_string(&file).is_ok_and(|t| t.contains("and this")) {
        assert!(
            start.elapsed() < Duration::from_secs(20),
            "the queue never reached the disk"
        );
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    // The next launch, as after a crash: the files as they were left, no process holding them
    // (the first engine still runs its turn and holds its locks, so the next one works on a
    // copy).
    let after = tempfile::tempdir().unwrap();
    copy_unlocked(dir.path(), after.path());
    let b = Fake::new(ok("ok"));
    let (engine, mut rx) = engine(
        after.path(),
        vec![("a", ConnectorKind::AnthropicApi, b.clone())],
    );
    engine.open(&meta.id);
    the_queue_goes_on_its_own(&engine, &mut rx, &b, &meta.id).await;
    engine.shutdown();
    crashed.shutdown();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_turn_cut_by_a_crash_goes_on_once_told_so() {
    let dir = tempfile::tempdir().unwrap();
    // The cut turn ran a command, then the app went down in the middle of the call.
    let a = Fake::new(|c: Call| {
        async move {
            let _ = c.events.send(Event::Entry {
                kind: Kind::Tool,
                text: r#"Bash {"command":"make"}"#.into(),
            });
            c.stop.cancelled().await;
            End::failed(Stop::Lost, "stopped")
        }
        .boxed()
    });
    let (crashed, mut rx) = engine(
        dir.path(),
        vec![("a", ConnectorKind::AnthropicApi, a.clone())],
    );
    let meta = crashed.create();
    crashed.send(&meta.id, "build it".into());
    until(&mut rx, Duration::from_secs(20), running).await;
    // The call under way reaches the disk on its own, with no shutdown to write it.
    let waits = alpaa_engine::config::Paths::in_dir(dir.path())
        .data
        .join("waits.json");
    let start = Instant::now();
    while !std::fs::read_to_string(&waits).is_ok_and(|t| t.contains(r#""cut":true"#)) {
        assert!(
            start.elapsed() < Duration::from_secs(20),
            "the cut never reached the disk"
        );
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    // The next launch, as after a crash (the first engine still holds its locks: the next one
    // works on a copy of what it left).
    let after = tempfile::tempdir().unwrap();
    copy_unlocked(dir.path(), after.path());
    let b = Fake::new(ok("done"));
    let (engine, mut rx) = engine(
        after.path(),
        vec![("a", ConnectorKind::AnthropicApi, b.clone())],
    );
    until(&mut rx, Duration::from_secs(20), replied).await;
    until(&mut rx, Duration::from_secs(20), idle).await;
    // The turns of this conversation: the resumed turn ran a command, so a1pa's reviewer reads
    // it too (`review`), in a conversation of its own.
    let own = |b: &Fake| -> Vec<alpaa_core::Ask> {
        b.turn_asks()
            .into_iter()
            .filter(|a| !turn_text(a).contains("Review, adversarially"))
            .collect()
    };
    let asks = own(&b);
    assert_eq!(asks.len(), 1, "resumed once");
    // The turn's message is the note; the user's message and the command are in the view.
    assert_eq!(
        turn_text(&asks[0]),
        format!("{HEAD}{}", alpaa_engine::resume::NOTE)
    );
    let view: String = asks[0].blocks.iter().map(|b| b.text.as_str()).collect();
    assert!(view.contains("build it") && view.contains("make"), "{view}");
    // Nothing is asked again afterwards, and nothing of it is left to resume. a1pa's reviewer
    // of the resumed turn may still be at work when this engine quits: its own cut turn is kept
    // for the next one, as it should, under its own conversation.
    during(&mut rx, Duration::from_millis(300)).await;
    assert_eq!(own(&b).len(), 1);
    engine.shutdown();
    crashed.shutdown();
    let waits = alpaa_engine::config::Paths::in_dir(after.path())
        .data
        .join("waits.json");
    let left = std::fs::read_to_string(&waits).unwrap_or_default();
    assert!(
        !left.contains(&meta.id),
        "nothing left once the turn went on: {left}"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn messages_on_their_way_when_the_app_crashed_are_logged_once() {
    let dir = tempfile::tempdir().unwrap();
    let a = Fake::new(ok("re"));
    let id = {
        let (engine, mut rx) = engine(
            dir.path(),
            vec![("a", ConnectorKind::AnthropicApi, a.clone())],
        );
        let meta = engine.create();
        engine.send(&meta.id, "hello".into());
        until(&mut rx, Duration::from_secs(20), replied).await;
        until(&mut rx, Duration::from_secs(20), idle).await;
        engine.shutdown();
        meta.id
    };
    // The next launch, as after a crash: "hello" logged at 0 (and answered) with its receipt not
    // cleared yet, "again" marked for 2 and never logged.
    let after = tempfile::tempdir().unwrap();
    copy_unlocked(dir.path(), after.path());
    let file = alpaa_engine::config::Paths::in_dir(after.path())
        .conversations()
        .join(&id)
        .join("meta.json");
    let mut meta: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    meta["sending"] = serde_json::json!([[0, "hello"], [2, "again"]]);
    std::fs::write(&file, serde_json::to_vec(&meta).unwrap()).unwrap();
    let b = Fake::new(ok("re"));
    let (engine, mut rx) = engine(
        after.path(),
        vec![("a", ConnectorKind::AnthropicApi, b.clone())],
    );
    until(&mut rx, Duration::from_secs(20), replied).await;
    until(&mut rx, Duration::from_secs(20), idle).await;
    during(&mut rx, Duration::from_millis(300)).await;
    engine.load(&id, 0, 100);
    let evs = until(&mut rx, Duration::from_secs(20), |e| {
        matches!(e, EngineEvent::Messages { .. })
    })
    .await;
    let users: Vec<String> = evs
        .iter()
        .filter_map(|e| match e {
            EngineEvent::Messages { roots, .. } => Some(roots),
            _ => None,
        })
        .flatten()
        .filter(|r| r.kind == Kind::User)
        .map(|r| r.text.clone())
        .collect();
    assert_eq!(users, ["hello", "again"]);
    let asks = b.turn_asks();
    assert_eq!(
        asks.len(),
        1,
        "{:#?}",
        asks.iter().map(turn_text).collect::<Vec<_>>()
    );
    assert_eq!(turn_text(&asks[0]), format!("{HEAD}again"));
    // The receipt goes once the journal holds the message for good (a batch, 500 ms at most).
    let end = Instant::now() + Duration::from_secs(20);
    while !engine.conversations()[0].sending.is_empty() && Instant::now() < end {
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert!(engine.conversations()[0].sending.is_empty());
    engine.shutdown();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_fork_cut_short_is_set_aside_and_made_again() {
    let dir = tempfile::tempdir().unwrap();
    let a = Fake::new(ok("re"));
    let branch = {
        let (engine, mut rx) = engine(
            dir.path(),
            vec![("a", ConnectorKind::AnthropicApi, a.clone())],
        );
        let meta = engine.create();
        engine.send(&meta.id, "first".into());
        until(&mut rx, Duration::from_secs(20), replied).await;
        let b = engine.branch(&meta.id, 2, Some("edited".into())).unwrap();
        until(
            &mut rx,
            Duration::from_secs(20),
            |e| matches!(e, EngineEvent::Turn { id, state: TurnState::Idle, .. } if *id == b.id),
        )
        .await;
        engine.shutdown();
        b.id
    };
    // The next launch, as after a crash: the files as they were left, no process holding them
    // (this test's first engine still holds its locks, so the next one works on a copy).
    let after = tempfile::tempdir().unwrap();
    copy_unlocked(dir.path(), after.path());
    // The app stopped in the middle of the fork: its marker is still there.
    let folder = alpaa_engine::config::Paths::in_dir(after.path())
        .conversations()
        .join(&branch);
    std::fs::write(folder.join("forking"), b"").unwrap();
    let (engine, mut rx) = engine(
        after.path(),
        vec![("a", ConnectorKind::AnthropicApi, a.clone())],
    );
    engine.open(&branch);
    let evs = until(
        &mut rx,
        Duration::from_secs(20),
        |e| matches!(e, EngineEvent::Opened { id, .. } if *id == branch),
    )
    .await;
    // Forked again from its parent, whole: the two messages before the cut.
    assert!(
        evs.iter()
            .any(|e| matches!(e, EngineEvent::Opened { id, count: 2 } if *id == branch)),
        "{:?}",
        evs.iter()
            .filter(|e| matches!(e, EngineEvent::Opened { .. }))
            .collect::<Vec<_>>()
    );
    assert!(!folder.join("forking").exists());
    let aside = std::fs::read_dir(&folder)
        .unwrap()
        .flatten()
        .any(|e| e.file_name().to_string_lossy().starts_with("unfinished-"));
    assert!(aside, "what the cut fork wrote is kept aside");
    engine.shutdown();
}
