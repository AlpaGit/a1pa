//! a1pa's work handed to another app (`alpaa_engine::moving`): what is held, what leaves with it,
//! and what the next engine does once it comes back.

use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use alpaa_core::Kind;
use alpaa_engine::config::{ConnectorKind, Paths};
use alpaa_engine::moving::{self, Back, Leave, NOTE, Progress};
use alpaa_engine::{Engine, EngineEvent};
use futures::FutureExt;
use tokio::sync::Semaphore;
use tokio::sync::mpsc::UnboundedReceiver;

use crate::common::*;

const WAIT: Duration = Duration::from_secs(20);

/// An account whose every turn waits for a permit of `gate`.
fn gated(gate: &Arc<Semaphore>) -> Arc<Fake> {
    let gate = Arc::clone(gate);
    Fake::new(move |c: Call| {
        let gate = Arc::clone(&gate);
        async move {
            gate.acquire().await.unwrap().forget();
            reply(&c.events, "done")
        }
        .boxed()
    })
}

/// A conversation whose turn is under way, with a message in its queue; another at rest.
async fn at_work(engine: &Engine, rx: &mut UnboundedReceiver<EngineEvent>) -> (String, String) {
    let (busy, rest) = (engine.create().id, engine.create().id);
    engine.send(&busy, "first".into());
    until(rx, WAIT, running).await;
    engine.send(&busy, "queued".into());
    (busy, rest)
}

fn queue(engine: &Engine, id: &str) -> usize {
    let metas = engine.conversations();
    metas.iter().find(|m| m.id == id).unwrap().queue.len()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn held_the_turns_end_and_nothing_new_begins_until_it_is_given_up() {
    let dir = tempfile::tempdir().unwrap();
    let gate = Arc::new(Semaphore::new(0));
    let fake = gated(&gate);
    let (engine, mut rx) = engine(
        dir.path(),
        vec![("a", ConnectorKind::AnthropicAccount, fake.clone())],
    );
    let (busy, rest) = at_work(&engine, &mut rx).await;
    let working = engine.hold();
    assert_eq!(working.turns.len(), 1);
    assert_eq!(working.turns[0].id, busy);
    // A message the user sends meanwhile is kept, and starts nothing.
    engine.send(&rest, "meanwhile".into());

    gate.add_permits(10);
    until(&mut rx, WAIT, idle).await;
    while !engine.hold().turns.is_empty() {
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    assert_eq!(fake.calls.load(Ordering::SeqCst), 1);
    assert_eq!(queue(&engine, &busy), 1);

    engine.release();
    until(&mut rx, WAIT, replied).await;
    until(&mut rx, WAIT, replied).await;
    let texts: Vec<String> = fake.turn_asks().iter().map(turn_text).collect();
    assert_eq!(texts.len(), 3);
    assert!(texts[1..].iter().any(|t| t.contains("queued")));
    assert!(texts[1..].iter().any(|t| t.contains("meanwhile")));
    shut_down(engine).await;
}

/// A reviewer that never answers holds no move; given up, the goal is reviewed again.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_goals_review_stops_with_the_hold_and_begins_again_after_it() {
    let dir = tempfile::tempdir().unwrap();
    let (asked, mut asks) = tokio::sync::mpsc::unbounded_channel();
    let fake = Fake::reviewing(ok("done"), move |c: Call| {
        asked.send(()).unwrap();
        async move {
            c.stop.cancelled().await;
            alpaa_core::End::ok("")
        }
        .boxed()
    });
    let (engine, _rx) = engine(
        dir.path(),
        vec![("a", ConnectorKind::AnthropicAccount, fake)],
    );
    let id = engine.create().id;
    engine.goal(&id, "make the tests pass".into());
    tokio::time::timeout(WAIT, asks.recv()).await.unwrap();
    assert_eq!(engine.hold().turns, []);
    engine.release();
    tokio::time::timeout(WAIT, asks.recv()).await.unwrap();
    shut_down(engine).await;
}

/// The move, its turn cut; then the next engine, told `back` of the conversation that worked: the
/// texts of the `turns` it asks, and what it logs beside the replies.
async fn moved_then(back: impl Fn(String) -> Back, turns: usize) -> (Vec<String>, Vec<String>) {
    let dir = tempfile::tempdir().unwrap();
    let data = Paths::in_dir(dir.path()).data;
    let gate = Arc::new(Semaphore::new(0));
    let (first, mut rx) = engine(
        dir.path(),
        vec![("a", ConnectorKind::AnthropicAccount, gated(&gate))],
    );
    let (busy, _) = at_work(&first, &mut rx).await;
    first.hold();
    first
        .move_out(vec!["paseo".into()], Vec::new(), Leave::AfterWindows)
        .unwrap();
    until(&mut rx, WAIT, |e| matches!(e, EngineEvent::MovedOut)).await;
    assert!(moving::moved(&data).is_some());
    shut_down(first).await;

    moving::come_back(&data, back(busy.clone())).unwrap();
    let next = Fake::new(ok("done"));
    let (engine, mut rx) = start(dir.path(), &[("a", next.clone())]);
    let mut logged = Vec::new();
    for _ in 0..turns {
        until(&mut rx, WAIT, |e| {
            if let EngineEvent::Logged { roots, .. } = e {
                let own = roots.iter().filter(|r| r.kind != Kind::Agent);
                logged.extend(own.map(|r| r.text.clone()));
            }
            replied(e)
        })
        .await;
    }
    assert_eq!(queue(&engine, &busy), 0);
    let texts = next.turn_asks().iter().map(turn_text).collect();
    shut_down(engine).await;
    // Read once: another start does nothing of it again.
    assert!(!data.join("back.json").exists());
    (texts, logged)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn back_with_nothing_done_elsewhere_a1pa_goes_on_as_after_any_quit() {
    let (texts, logged) = moved_then(|_| Back::default(), 2).await;
    assert_eq!(texts.len(), 2);
    assert!(texts[0].contains(alpaa_engine::resume::NOTE));
    assert!(texts[1].contains("queued"));
    assert!(!logged.iter().any(|t| t == NOTE));
}

/// A quit that waits for its agents' windows, then the user who waits no more: the same quit goes on,
/// and the child it cuts tells its parent nothing.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn moved_at_once_a_child_is_cut_and_its_parent_is_not_told_that_it_stopped() {
    let dir = tempfile::tempdir().unwrap();
    // The parent starts a child; both work until they are stopped.
    let fake = Fake::new(|c: Call| {
        async move {
            if turn_text(&c.ask).ends_with("Start it") {
                let input = serde_json::json!({ "title": "Child", "task": "Do it." });
                let said = c.ask.tools.unwrap().call("start_chat".into(), input).await;
                assert!(said.text.starts_with("Started chat "), "{}", said.text);
            }
            c.stop.cancelled().await;
            alpaa_core::End::ok("")
        }
        .boxed()
    });
    let (engine, _rx) = engine(dir.path(), vec![("a", ConnectorKind::AnthropicApi, fake)]);
    let parent = engine.create().id;
    engine.send(&parent, "Start it".into());
    let start_of = std::time::Instant::now();
    while engine.working().turns.len() < 2 {
        assert!(start_of.elapsed() < WAIT, "the child does not start");
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    let turns = engine.hold().turns;
    // Copied: the engine goes before what it wrote is read.
    let child = turns.iter().find(|b| b.id != parent).unwrap().id.clone();
    let move_out = |leave| engine.move_out(Vec::new(), Vec::new(), leave).unwrap();
    move_out(Leave::AfterWindows);
    assert!(!engine.leaves_at_once());
    move_out(Leave::AtOnce);
    assert!(engine.leaves_at_once());
    shut_down(engine).await;

    let data = Paths::in_dir(dir.path()).data;
    let waits: serde_json::Value =
        serde_json::from_slice(&std::fs::read(data.join("waits.json")).unwrap()).unwrap();
    assert_eq!(
        [&waits[&parent]["cut"], &waits[&child]["cut"]],
        [true, true]
    );
    let meta = data.join("conversations").join(&parent).join("meta.json");
    assert!(!std::fs::read_to_string(meta).unwrap().contains("stopped"));
}

/// Neither its cut turn nor its queue goes again, but what was still to be asked there does.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn back_from_an_app_that_went_on_a1pa_only_asks_what_was_left_there() {
    let back = |id: String| Back {
        went_on: [id.clone()].into(),
        to_send: [(id, vec!["asked there".to_string()])].into(),
        ..Back::default()
    };
    let (texts, logged) = moved_then(back, 1).await;
    assert_eq!(texts.len(), 1);
    assert_eq!(logged, [NOTE, "asked there"]);
}

/// a1pa was killed as it took the work back, before it could forget what it was told: the next
/// start does what was left, and touches nothing of a conversation that took its part.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_return_taken_in_twice_changes_each_conversation_once() {
    let dir = tempfile::tempdir().unwrap();
    let data = Paths::in_dir(dir.path()).data;
    let gate = Arc::new(Semaphore::new(0));
    let providers = || vec![("a", ConnectorKind::AnthropicAccount, gated(&gate))];
    let (first, _rx) = engine(dir.path(), providers());
    let id = first.create().id;
    first.set_wake(&id, "10m ci").unwrap();
    let first_wake = first.conversations()[0].wakes[0].name.clone();
    shut_down(first).await;

    let there = Back {
        id: "one".into(),
        to_send: [(id.clone(), vec!["asked there".to_string()])].into(),
        wakes: [(id.clone(), [(first_wake, LATER)].into())].into(),
        ..Back::default()
    };
    moving::come_back(&data, there).unwrap();
    let told = std::fs::read(data.join("back.json")).unwrap();
    let (second, mut rx) = start(dir.path(), &[("a", gated(&gate))]);
    until(&mut rx, WAIT, running).await;
    let next = |e: &Engine| {
        let metas = e.conversations();
        metas.iter().find(|m| m.id == id).unwrap().wakes[0].next
    };
    assert_eq!(Some(next(&second)), LATER.next);
    second.send(&id, "since".into());
    shut_down(second).await;

    std::fs::write(data.join("back.json"), told).unwrap();
    let open = Fake::new(ok("done"));
    let (third, mut rx) = start(dir.path(), &[("a", open.clone())]);
    until(&mut rx, WAIT, replied).await;
    until(&mut rx, WAIT, replied).await;
    let texts: Vec<String> = open.turn_asks().iter().map(turn_text).collect();
    assert_eq!(texts.len(), 2);
    assert!(texts[1].contains("since"));
    assert!(!data.join("back.json").exists());
    shut_down(third).await;
}

const LATER: Progress = Progress {
    next: Some(4_000_000_000_000),
    left: Some(3),
    paused: false,
};

/// A message on its way as a1pa is held, which was then killed: the next one asks it.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_message_held_is_asked_after_a_kill() {
    let dir = tempfile::tempdir().unwrap();
    // Whether the hold or the turn comes first, no reply does.
    let gate = Arc::new(Semaphore::new(0));
    let (engine, mut rx) = engine(
        dir.path(),
        vec![("a", ConnectorKind::AnthropicAccount, gated(&gate))],
    );
    let id = engine.create().id;
    engine.send(&id, "meanwhile".into());
    engine.hold();
    let logged = |e: &EngineEvent| matches!(e, EngineEvent::Logged { .. });
    until(&mut rx, WAIT, logged).await;
    // Its receipt goes once its journal and what waits are written: the disk as a kill leaves it.
    let start_of = std::time::Instant::now();
    let meta = Paths::in_dir(dir.path())
        .conversations()
        .join(&id)
        .join("meta.json");
    while std::fs::read_to_string(&meta).map_or(true, |m| m.contains("sending")) {
        assert!(start_of.elapsed() < WAIT, "its receipt stays");
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    let killed = tempfile::tempdir().unwrap();
    copy_unlocked(dir.path(), killed.path());
    shut_down(engine).await;

    let next = Fake::new(ok("done"));
    let (engine, mut rx) = start(killed.path(), &[("a", next.clone())]);
    until(&mut rx, WAIT, replied).await;
    assert!(turn_text(&next.turn_asks()[0]).contains("meanwhile"));
    shut_down(engine).await;
}

/// A data folder with `id`'s message in its journal, never answered, and its receipt.
async fn logged_unasked(dir: &std::path::Path) -> std::path::PathBuf {
    let (engine, mut rx) = engine(
        dir,
        vec![("a", ConnectorKind::AnthropicAccount, Fake::new(ok("done")))],
    );
    let id = engine.create().id;
    engine.send(&id, "first".into());
    until(&mut rx, WAIT, idle).await;
    engine.hold();
    engine.send(&id, "meanwhile".into());
    let logged = |e: &EngineEvent| matches!(e, EngineEvent::Logged { .. });
    until(&mut rx, WAIT, logged).await;
    shut_down(engine).await;
    Paths::in_dir(dir)
        .conversations()
        .join(&id)
        .join("meta.json")
}

/// a1pa was killed once a message was in its journal, before anything said that it waits: its
/// receipt is enough.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_message_logged_that_no_turn_took_is_asked() {
    let dir = tempfile::tempdir().unwrap();
    let meta = logged_unasked(dir.path()).await;
    let waits = Paths::in_dir(dir.path()).data.join("waits.json");
    std::fs::remove_file(waits).unwrap();
    let mut kept: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&meta).unwrap()).unwrap();
    kept["sending"] = serde_json::json!([[0, "first"], [2, "meanwhile"]]);
    std::fs::write(&meta, serde_json::to_vec(&kept).unwrap()).unwrap();

    let next = Fake::new(ok("done"));
    let (engine, mut rx) = start(dir.path(), &[("a", next.clone())]);
    until(&mut rx, WAIT, replied).await;
    during(&mut rx, Duration::from_millis(100)).await;
    // The one answered before is not asked again.
    let asks = next.turn_asks();
    assert_eq!(asks.len(), 1);
    assert!(turn_text(&asks[0]).contains("meanwhile"));
    shut_down(engine).await;
}

/// The disk refuses what says that a held message waits: its receipt stays.
#[cfg(windows)]
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_held_message_keeps_its_receipt_while_its_wait_is_not_written() {
    let dir = tempfile::tempdir().unwrap();
    let data = Paths::in_dir(dir.path()).data;
    std::fs::create_dir_all(&data).unwrap();
    let blocked = data.join("waits.json");
    std::fs::write(&blocked, "{}").unwrap();
    let held = block(&blocked);
    let meta = logged_unasked(dir.path()).await;
    drop(held);
    assert!(std::fs::read_to_string(meta).unwrap().contains("sending"));
}

/// Keeps `file` from being replaced or removed, as an antivirus that reads it does.
#[cfg(windows)]
fn block(file: &std::path::Path) -> std::fs::File {
    use std::os::windows::fs::OpenOptionsExt;
    const SHARE_READ: u32 = 1;
    let mut open = std::fs::OpenOptions::new();
    open.read(true).share_mode(SHARE_READ).open(file).unwrap()
}

/// What waited here before the move could not be forgotten on the disk: the return is taken in again
/// at the next start, and the old turn never comes back.
#[cfg(windows)]
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_old_turn_does_not_come_back_though_the_disk_refused_to_forget_it() {
    let dir = tempfile::tempdir().unwrap();
    let data = Paths::in_dir(dir.path()).data;
    let gate = Arc::new(Semaphore::new(0));
    let (first, mut rx) = engine(
        dir.path(),
        vec![("a", ConnectorKind::AnthropicAccount, gated(&gate))],
    );
    let (busy, _) = at_work(&first, &mut rx).await;
    first.hold();
    first
        .move_out(Vec::new(), Vec::new(), Leave::AfterWindows)
        .unwrap();
    until(&mut rx, WAIT, |e| matches!(e, EngineEvent::MovedOut)).await;
    shut_down(first).await;
    let back = Back {
        id: "one".into(),
        went_on: [busy].into(),
        ..Back::default()
    };
    moving::come_back(&data, back).unwrap();

    let waits = data.join("waits.json");
    let held = block(&waits);
    let (second, _rx) = start(dir.path(), &[("a", Fake::new(ok("done")))]);
    shut_down(second).await;
    drop(held);
    let next = Fake::new(ok("done"));
    let (third, mut rx) = start(dir.path(), &[("a", next.clone())]);
    during(&mut rx, Duration::from_millis(300)).await;
    assert_eq!(next.turn_asks().len(), 0);
    assert!(!data.join("back.json").exists());
    shut_down(third).await;
}
