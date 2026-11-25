//! A turn goes on in the session its provider kept (`alpaa_core::Thread::continues`) only when
//! that session got everything the view's new lines stand for: a quiet report logged between two
//! turns, or messages whose start went into the view, and the session starts anew.

use crate::common;
use std::time::Duration;

use alpaa_core::{Ask, Event, Kind};
use alpaa_engine::EngineEvent;
use alpaa_engine::config::ConnectorKind;
use common::*;
use futures::FutureExt;

const WITHIN: Duration = Duration::from_secs(20);
/// The mail's quiet, as the other tests of this binary set it (they run side by side).
const QUIET: Duration = Duration::from_secs(3_600);

/// Whether each turn of conversation `id` went on in a kept session, in their order.
fn continued(asks: &[Ask], id: &str) -> Vec<bool> {
    asks.iter()
        .filter_map(|a| a.tools.as_ref().and_then(|t| t.thread()))
        .filter(|t| t.id == id)
        .map(|t| t.continues)
        .collect()
}

fn said(e: &EngineEvent, id: &str, text: &str) -> bool {
    matches!(e, EngineEvent::Logged { id: at, roots }
        if at == id && roots.iter().any(|r| r.kind == Kind::Agent && r.text == text))
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_quiet_report_between_two_turns_starts_the_session_anew() {
    alpaa_engine::subchats::tests_quiet(QUIET);
    let dir = tempfile::tempdir().unwrap();
    let work = tempfile::tempdir().unwrap();
    let edit = r#"Edit {"file_path":"src/a.rs","old_string":"a","new_string":"b"}"#;
    let fake = Fake::new(move |c: Call| {
        async move {
            let text = turn_text(&c.ask);
            if text.contains("This is a turn, not a compaction") {
                // The reviewer finds nothing: its report waits quietly in the journal.
                reply(&c.events, "No findings.")
            } else if text.ends_with("Fix the parser.") {
                let _ = c.events.send(Event::Entry {
                    kind: Kind::Tool,
                    text: edit.to_string(),
                });
                reply(&c.events, "Fixed.")
            } else {
                reply(&c.events, "Noted.")
            }
        }
        .boxed()
    });
    let (engine, mut rx) = engine(
        dir.path(),
        vec![("a", ConnectorKind::AnthropicApi, fake.clone())],
    );
    let parent = engine.create_in(vec![work.path().to_path_buf()]);
    engine.send(&parent.id, "Hello.".into());
    until(&mut rx, WITHIN, |e| said(e, &parent.id, "Noted.")).await;
    engine.send(&parent.id, "Fix the parser.".into());
    until(&mut rx, WITHIN, |e| said(e, &parent.id, "Fixed.")).await;
    // The review's report, quiet: logged, no turn opened.
    let mail = std::time::Instant::now() + WITHIN;
    while !engine
        .conversations()
        .iter()
        .any(|m| m.id == parent.id && m.mail.iter().any(|x| x.at.is_none()))
    {
        assert!(std::time::Instant::now() < mail, "the review's report");
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    alpaa_engine::subchats::tests_deliver(&engine, &parent.id);
    until(&mut rx, WITHIN, |e| {
        matches!(e, EngineEvent::Logged { id, roots }
            if *id == parent.id && roots.iter().any(|r| r.kind == Kind::Work))
    })
    .await;
    engine.send(&parent.id, "Next.".into());
    until(&mut rx, WITHIN, |e| said(e, &parent.id, "Noted.")).await;
    assert_eq!(
        continued(&fake.turn_asks(), &parent.id),
        [false, true, false],
        "the second turn goes on; the third has a report no session got"
    );
    engine.shutdown();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn messages_whose_start_went_into_the_view_start_the_session_anew() {
    let dir = tempfile::tempdir().unwrap();
    let fake = Fake::new(ok("Noted."));
    let (engine, mut rx) = engine(
        dir.path(),
        vec![("a", ConnectorKind::AnthropicApi, fake.clone())],
    );
    let id = engine.create().id;
    engine.send(&id, "Hello.".into());
    until(&mut rx, WITHIN, |e| said(e, &id, "Noted.")).await;
    // Past the view's ceiling (`HIGH`): its start goes into the view.
    let big = format!("Begins here. {}", "a long line of notes\n".repeat(10_000));
    engine.send(&id, big.clone());
    until(&mut rx, WITHIN, |e| said(e, &id, "Noted.")).await;
    let asks = fake.turn_asks();
    let last = asks.last().expect("the second turn");
    let text = turn_text(last);
    assert!(
        !text.contains("Begins here."),
        "its start went into the view"
    );
    assert_eq!(continued(&asks, &id), [false, false]);
    engine.shutdown();
}
