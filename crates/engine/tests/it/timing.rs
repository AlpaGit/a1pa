//! Where an agent's time goes (`timing`): the day's parts counted by the engine as a turn runs,
//! and each conversation's share of them, both in the Analytics.

use crate::common;
use std::time::Duration;

use alpaa_core::{Event, Kind};
use alpaa_engine::config::ConnectorKind;
use alpaa_engine::tally;
use alpaa_engine::timing::{Part, Rank};
use common::*;
use futures::FutureExt;

/// A turn that runs the tests: the day's build time and the conversation's are both the run of
/// the command, from its call to its result, counted once; ranked by build and tests, the
/// conversation comes first, a chat that built nothing is left out, and ranked by tokens both
/// show with their time.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_build_counts_for_the_day_and_for_its_conversation() {
    let dir = tempfile::tempdir().unwrap();
    let builds = Fake::new(|c: Call| {
        async move {
            let _ = c.events.send(Event::Entry {
                kind: Kind::Tool,
                text: r#"Bash {"command":"cargo test --workspace"}"#.into(),
            });
            // The run of the tests: a moment long.
            tokio::time::sleep(Duration::from_millis(40)).await;
            let _ = c.events.send(Event::Entry {
                kind: Kind::Echo,
                text: "test result: ok".into(),
            });
            reply(&c.events, "All green.")
        }
        .boxed()
    });
    let (engine, mut rx) = engine(
        dir.path(),
        vec![
            ("a", ConnectorKind::AnthropicApi, builds),
            ("b", ConnectorKind::AnthropicApi, Fake::new(ok("hi"))),
        ],
    );
    // A turn that ran a command is reviewed by default, and its reviewer, on this same fake, would
    // run the tests too: its conversation's build would rank here whenever it landed. This test
    // reads a turn's own time, not its review.
    engine.set_config(|c| c.review = Some(false));
    let coding = engine.create();
    engine.send(&coding.id, "run the tests".into());
    until(&mut rx, Duration::from_secs(20), idle).await;
    let chat = engine.create();
    engine.set_pick(&chat.id, pick("b", "m"));
    engine.send(&chat.id, "hello".into());
    until(&mut rx, Duration::from_secs(20), idle).await;

    // From the day before: a run that crosses midnight counts its calls on two days.
    let today = tally::today();
    let by_build = engine.analytics(today - 1, today, Rank::Build).await;
    assert!(by_build.time.of(Part::Build) >= 40, "{:?}", by_build.time);
    assert_eq!(by_build.rank, Rank::Build);
    let ids: Vec<&str> = by_build.top.iter().map(|c| c.id.as_str()).collect();
    assert_eq!(ids, [coding.id.as_str()], "only what built");
    let own = by_build.top[0].time;
    assert!(own.of(Part::Build) >= 40, "{own:?}");
    assert_eq!(
        own.of(Part::Build),
        by_build.time.of(Part::Build),
        "the conversation's share is what the day counted"
    );

    let by_tokens = engine.analytics(today - 1, today, Rank::Tokens).await;
    assert_eq!(by_tokens.top.len(), 2);
    let chat_time = by_tokens
        .top
        .iter()
        .find(|c| c.id == chat.id)
        .map(|c| c.time)
        .expect("the chat is ranked");
    assert_eq!(
        chat_time.total(),
        chat_time.of(Part::Think),
        "a chat only thinks and answers"
    );
    shut_down(engine).await;
}
