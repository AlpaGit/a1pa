//! The turn after a usage limit (docs/CONNECTORS.md §6.21): the CLI's own subagents the limit cut
//! are named to it, so only their work goes again; one that finished is not, nor one a cut one
//! started (its work holds it), and once a turn answers, none is.

use std::time::Duration;

use alpaa_core::{Ask, Subagent};
use alpaa_engine::config::ConnectorKind;
use alpaa_engine::{EngineEvent, TurnState};
use futures::FutureExt;

use crate::common::*;

fn waiting_on_limit(e: &EngineEvent) -> bool {
    matches!(
        e,
        EngineEvent::Turn {
            state: TurnState::Waiting { limit: true, .. },
            ..
        }
    )
}

/// The block of a turn's request that names the cut subagents ("": none).
fn cut_note(ask: &Ask) -> String {
    ask.blocks
        .iter()
        .find(|b| b.text.contains("before these subagents finished"))
        .map(|b| b.text.clone())
        .unwrap_or_default()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_limit_names_the_subagents_it_cut_to_the_next_turn() {
    let dir = tempfile::tempdir().unwrap();
    let acct = Fake::new(|c: Call| {
        async move {
            if c.n > 1 {
                return reply(&c.events, "done");
            }
            // As Claude Code's reader tells them: two subagents, one done, the other cut with the
            // one it started when the limit ended the process.
            let tools = c.ask.tools.clone().expect("a turn's tools");
            let start =
                |call: &str, what: &str, kind: &str, parent: Option<&str>| Subagent::Started {
                    call: call.into(),
                    what: what.into(),
                    kind: kind.into(),
                    task: format!("{what}, please."),
                    parent: parent.map(Into::into),
                    background: false,
                    cli: "Claude Code",
                };
            tools.subagent(start("toolu_a", "Find the callers", "Explore", None));
            tools.subagent(start(
                "toolu_b",
                "Rewrite the parser",
                "general-purpose",
                None,
            ));
            tools.subagent(start(
                "toolu_c",
                "Read the grammar",
                "Explore",
                Some("toolu_b"),
            ));
            let end = |call: &str, ok| Subagent::Ended {
                call: call.into(),
                ok,
            };
            tools.subagent(end("toolu_a", true));
            tools.subagent(end("toolu_c", false));
            tools.subagent(end("toolu_b", false));
            at_limit(3600)(c).await
        }
        .boxed()
    });
    let (engine, mut rx) = engine(
        dir.path(),
        vec![("acct", ConnectorKind::AnthropicAccount, acct.clone())],
    );
    let meta = engine.create();
    engine.send(&meta.id, "hello".into());
    until(&mut rx, Duration::from_secs(20), waiting_on_limit).await;
    // The user goes on (tried at once): the cut one named, the one done not.
    engine.send(&meta.id, "again".into());
    until(&mut rx, Duration::from_secs(20), replied).await;
    let asks = acct.turn_asks();
    assert_eq!(cut_note(&asks[0]), "", "the first turn names none");
    let note = cut_note(&asks[1]);
    assert!(
        note.contains("- general-purpose: Rewrite the parser\n"),
        "{note}"
    );
    assert!(!note.contains("Find the callers"), "{note}");
    assert!(!note.contains("Read the grammar"), "{note}");
    // It answered: the next turn names none.
    until(&mut rx, Duration::from_secs(20), idle).await;
    engine.send(&meta.id, "and now?".into());
    until(&mut rx, Duration::from_secs(20), replied).await;
    assert_eq!(cut_note(&acct.turn_asks()[2]), "");
    engine.shutdown();
}
