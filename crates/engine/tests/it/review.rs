//! a1pa's own review of a turn's work (`review`): one fresh reviewer after a turn that changed
//! files, in Plan mode, in the same folders; its report says its model and its findings, and
//! opens a turn that is not reviewed again; a turn that only answered, or a conversation whose
//! review is off, gets none; the conversation's Stop stops its reviewer.

use crate::common;
use std::time::{Duration, Instant};

use alpaa_core::{Event, Kind, Mode};
use alpaa_engine::config::ConnectorKind;
use alpaa_engine::subchats::said;
use alpaa_engine::{EngineEvent, TurnState};
use common::*;
use futures::FutureExt;

const WITHIN: Duration = Duration::from_secs(20);
/// The mail's quiet, the same value as the other tests of this binary set (they run side by
/// side): each test delivers once it has seen what it waits for.
const QUIET: Duration = Duration::from_secs(3_600);

/// Conversation `id`'s mail delivered once a message waits in it.
async fn deliver(engine: &alpaa_engine::Engine, id: &str) {
    let end = Instant::now() + WITHIN;
    loop {
        let waiting = engine
            .conversations()
            .iter()
            .find(|m| m.id == id)
            .is_some_and(|m| m.mail.iter().any(|x| x.at.is_none()));
        if waiting {
            alpaa_engine::subchats::tests_deliver(engine, id);
            return;
        }
        assert!(Instant::now() < end, "mail for {id}");
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
}

/// Conversation `id` logged `text` as a reply.
fn said(e: &EngineEvent, id: &str, text: &str) -> bool {
    matches!(e, EngineEvent::Logged { id: at, roots }
        if at == id && roots.iter().any(|r| r.kind == Kind::Agent && r.text == text))
}

/// The reviewers of conversation `id`: the conversations it did not start itself that report
/// to it.
fn reviewers(engine: &alpaa_engine::Engine, id: &str) -> Vec<alpaa_engine::conversations::Meta> {
    engine
        .conversations()
        .into_iter()
        .filter(|m| m.launched_by.as_deref() == Some(id))
        .collect()
}

/// Conversation `id`'s first reviewer, once it is there.
async fn reviewer(engine: &alpaa_engine::Engine, id: &str) -> alpaa_engine::conversations::Meta {
    let found = Instant::now() + WITHIN;
    loop {
        if let Some(r) = reviewers(engine, id).into_iter().next() {
            return r;
        }
        assert!(Instant::now() < found, "a reviewer");
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn one_reviewer_reads_a_turn_that_did_work_and_its_answer_is_not_reviewed() {
    alpaa_engine::subchats::tests_quiet(QUIET);
    let dir = tempfile::tempdir().unwrap();
    let work = tempfile::tempdir().unwrap();
    let edit = r#"Edit {"file_path":"src/a.rs","old_string":"a","new_string":"b"}"#;
    let fake = Fake::new(move |c: Call| {
        async move {
            let text = turn_text(&c.ask);
            let log = |kind, text: &str| {
                let _ = c.events.send(Event::Entry {
                    kind,
                    text: text.to_string(),
                });
            };
            if text.contains("This is a turn, not a compaction") {
                if text.contains("Fix and wait.") {
                    // A reviewer still at work when its conversation is stopped.
                    c.stop.cancelled().await;
                }
                reply(&c.events, "1. A test is missing.")
            } else if text.contains("reviewed the work of your last turn") {
                log(Kind::Tool, edit);
                log(Kind::Echo, "The file src/a.rs has been updated.");
                reply(&c.events, "Added the test.")
            } else if text.ends_with("Fix the parser.") || text.ends_with("Fix and wait.") {
                log(Kind::Tool, edit);
                log(Kind::Echo, "The file src/a.rs has been updated.");
                reply(&c.events, "Fixed.")
            } else {
                reply(&c.events, "It parses.")
            }
        }
        .boxed()
    });
    let (engine, mut rx) = engine(
        dir.path(),
        vec![("a", ConnectorKind::AnthropicApi, fake.clone())],
    );
    let quiet = engine.create_in(vec![work.path().to_path_buf()]);
    engine.send(&quiet.id, "What does it do?".into());
    until(&mut rx, WITHIN, |e| said(e, &quiet.id, "It parses.")).await;
    let off = engine.create_in(vec![work.path().to_path_buf()]);
    engine.set_review(&off.id, Some(false));
    engine.send(&off.id, "Fix the parser.".into());
    until(&mut rx, WITHIN, |e| said(e, &off.id, "Fixed.")).await;

    let parent = engine.create_in(vec![work.path().to_path_buf()]);
    engine.send(&parent.id, "Fix the parser.".into());
    until(&mut rx, WITHIN, |e| said(e, &parent.id, "Fixed.")).await;
    let reviewer_of = reviewer(&engine, &parent.id).await;
    // Where the conversation works, reading only, and known for what it is.
    assert_eq!(reviewer_of.mode, Some(Mode::Plan));
    assert_eq!(reviewer_of.folders, vec![work.path().to_path_buf()]);
    assert!(reviewer_of.reviewer);
    until(&mut rx, WITHIN, |e| {
        said(e, &reviewer_of.id, "1. A test is missing.")
    })
    .await;
    // It read what the turn was asked and the change, never what the agent wrote along the way.
    let asked: Vec<String> = fake.turn_asks().iter().map(turn_text).collect();
    let task = asked
        .iter()
        .find(|t| t.contains("This is a turn, not a compaction"))
        .expect("its task");
    assert!(task.contains("user: Fix the parser."), "{task}");
    assert!(task.contains("src/a.rs (+1 -1)"), "{task}");
    assert!(task.contains("Fixed."), "{task}");
    // Its report says its model and counts its findings; it opens the conversation's next turn,
    // which is not reviewed again.
    deliver(&engine, &parent.id).await;
    let evs = until(&mut rx, WITHIN, |e| said(e, &parent.id, "Added the test.")).await;
    let report = evs
        .iter()
        .find_map(|e| match e {
            EngineEvent::Logged { id, roots } if *id == parent.id => {
                roots.iter().find(|r| r.kind == Kind::Work)
            }
            _ => None,
        })
        .expect("the review's report");
    let r = said::read(Kind::Work, &report.text).expect("a report");
    assert_eq!(
        (r.said, r.id, r.findings, r.body),
        (
            said::Said::Reviewed,
            reviewer_of.id.as_str(),
            Some(1),
            "1. A test is missing."
        )
    );
    assert!(!r.model.is_empty(), "{}", report.text);
    during(&mut rx, Duration::from_millis(300)).await;
    assert_eq!(reviewers(&engine, &parent.id).len(), 1, "one review");
    assert!(reviewers(&engine, &quiet.id).is_empty(), "it only answered");
    assert!(reviewers(&engine, &off.id).is_empty(), "its review is off");

    // The conversation's Stop stops its reviewer at work.
    let stopped = engine.create_in(vec![work.path().to_path_buf()]);
    engine.send(&stopped.id, "Fix and wait.".into());
    until(&mut rx, WITHIN, |e| said(e, &stopped.id, "Fixed.")).await;
    let waiting = reviewer(&engine, &stopped.id).await;
    until(&mut rx, WITHIN, |e| {
        matches!(e, EngineEvent::Turn { id, state: TurnState::Running, .. } if *id == waiting.id)
    })
    .await;
    engine.stop(&stopped.id);
    until(
        &mut rx,
        WITHIN,
        |e| matches!(e, EngineEvent::Turn { id, state: TurnState::Idle, .. } if *id == waiting.id),
    )
    .await;
    engine.shutdown();
}
