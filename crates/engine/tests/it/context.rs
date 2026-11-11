//! Where each call's context goes (item 41): a turn's spread at the model's rate, the rate
//! learned on what a key's provider counts, a compaction's and a title's own parts.

use crate::common;
use std::time::Duration;

use alpaa_core::{End, Event, Kind, Usage};
use alpaa_engine::EngineEvent;
use alpaa_engine::config::ConnectorKind;
use alpaa_engine::context::{Call, Part, Rate, Spread};
use common::*;
use futures::FutureExt;

/// A reply whose provider counts four bytes a token of all it was sent.
fn counted_at_four(c: common::Call) -> futures::future::BoxFuture<'static, End> {
    async move {
        let tools: usize = c.ask.tools.as_ref().map_or(0, |t| {
            t.specs()
                .iter()
                .map(|s| s.name.len() + s.description.len() + s.schema.to_string().len())
                .sum()
        });
        let sent = c.ask.system.len() + c.ask.blocks.iter().map(|b| b.text.len()).sum::<usize>();
        let _ = c.events.send(Event::Entry {
            kind: Kind::Agent,
            text: "Bien.".into(),
        });
        let _ = c.events.send(Event::Usage(Usage {
            input: ((sent + tools) / 4) as u64,
            output: 2,
            ..Default::default()
        }));
        End::ok("Bien.")
    }
    .boxed()
}

fn spreads(evs: &[EngineEvent], call: Call) -> Vec<Spread> {
    evs.iter()
        .filter_map(|e| match e {
            EngineEvent::Context { spread, .. } if spread.call == call => Some(spread.clone()),
            _ => None,
        })
        .collect()
}

/// A key's turn is weighed at 3.3 bytes a token, then its count teaches the model its rate,
/// which the next turn is weighed at; a compaction tells its source and its task apart, and a
/// title the exchange it reads.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn each_call_tells_its_spread_and_a_key_teaches_the_rate() {
    let dir = tempfile::tempdir().unwrap();
    let fake = Fake::new(counted_at_four);
    let (engine, mut rx) = engine(dir.path(), vec![("a", ConnectorKind::AnthropicApi, fake)]);
    let meta = engine.create();
    engine.send(&meta.id, "a long question about the plan ".repeat(40));
    let mut evs = until(&mut rx, Duration::from_secs(15), idle).await;
    let turns = spreads(&evs, Call::Turn);
    assert_eq!(turns[0].rate, Rate::default());
    assert!(turns[0].tokens_of(Part::Messages) > 0 && turns[0].bytes_of(Part::Messages) > 0);
    assert_eq!(
        turns[1].tokens_of(Part::Agent),
        0,
        "a key's count is a1pa's alone"
    );
    // The window asks for a title once the first exchange is done.
    engine.title_after_turn(&meta.id);
    engine.send(&meta.id, "Et ensuite ?".into());
    evs.extend(until(&mut rx, Duration::from_secs(15), idle).await);
    let next = spreads(&evs, Call::Turn);
    assert_eq!(
        next[2].rate,
        Rate {
            centi: 400,
            learned: true
        }
    );
    // The long message's summary and the title, each with its own parts (the title comes once
    // the first exchange is done, on the side).
    let mut seen = evs;
    let has = |seen: &[EngineEvent], call| !spreads(seen, call).is_empty();
    for _ in 0..2 {
        if has(&seen, Call::Compaction) && has(&seen, Call::Title) {
            break;
        }
        seen.extend(
            until(&mut rx, Duration::from_secs(15), |e| {
                matches!(e, EngineEvent::Context { spread, .. }
                    if matches!(spread.call, Call::Compaction | Call::Title))
            })
            .await,
        );
    }
    let compaction = &spreads(&seen, Call::Compaction)[0];
    for p in [Part::System, Part::Task, Part::Source] {
        assert!(compaction.bytes_of(p) > 0, "{p:?}: {compaction:?}");
    }
    let title = &spreads(&seen, Call::Title)[0];
    assert!(title.bytes_of(Part::Messages) > 0 && title.bytes_of(Part::Task) > 0);
    shut_down(engine).await;
}
