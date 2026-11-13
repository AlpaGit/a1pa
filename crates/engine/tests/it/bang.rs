//! A line the user starts with `!` (`alpaa_engine::bang`): run in the conversation's folder, its
//! end logged without a turn, and read whole with the user's next message; a stop ends it.

use crate::common;
use std::time::Duration;

use alpaa_engine::EngineEvent;
use alpaa_engine::config::ConnectorKind;
use common::*;

/// Every text the turn's request carries.
fn asked(api: &Fake, k: usize) -> String {
    api.turn_asks()[k]
        .blocks
        .iter()
        .map(|b| b.text.as_str())
        .collect()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_command_runs_in_the_folder_and_goes_whole_with_the_next_message() {
    let dir = tempfile::tempdir().unwrap();
    let shop = dir.path().join("shop");
    std::fs::create_dir_all(&shop).unwrap();
    std::fs::write(shop.join("marker-file.txt"), "x").unwrap();
    let api = Fake::new(ok("answered"));
    let (engine, mut rx) = engine(
        dir.path(),
        vec![("api", ConnectorKind::AnthropicApi, api.clone())],
    );
    let meta = engine.create_in(vec![shop.clone()]);
    // A command every shell a1pa may pick reads alike (Git Bash, cmd, sh).
    engine.send(&meta.id, "!echo said-by-the-shell && ls".into());
    until(
        &mut rx,
        Duration::from_secs(20),
        |e| matches!(e, EngineEvent::Logged { id, .. } if id == &meta.id),
    )
    .await;
    // Logged, and no turn for it alone, not even when the conversation is asked to answer
    // what waits (a reconnection, a switch): the next message's turn is the only one.
    engine.resume(&meta.id);
    engine.send(&meta.id, "!!what did it say?".into());
    until(&mut rx, Duration::from_secs(20), idle).await;
    assert_eq!(api.turn_asks().len(), 1);
    let text = asked(&api, 0);
    assert!(
        text.contains("[Shell] The user ran a command in "),
        "{text}"
    );
    assert!(text.contains("said-by-the-shell"), "{text}");
    assert!(text.contains("\n\n!what did it say?"), "{text}");
    engine.shutdown();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_stop_ends_a_command_and_says_so() {
    let dir = tempfile::tempdir().unwrap();
    let api = Fake::new(ok("answered"));
    let (engine, mut rx) = engine(
        dir.path(),
        vec![("api", ConnectorKind::AnthropicApi, api.clone())],
    );
    let meta = engine.create_in(vec![dir.path().to_path_buf()]);
    let long = if cfg!(windows) {
        "!ping -n 30 127.0.0.1"
    } else {
        "!sleep 30"
    };
    engine.send(&meta.id, long.into());
    engine.stop(&meta.id);
    until(
        &mut rx,
        Duration::from_secs(20),
        |e| matches!(e, EngineEvent::Logged { id, .. } if id == &meta.id),
    )
    .await;
    engine.send(&meta.id, "and?".into());
    until(&mut rx, Duration::from_secs(20), idle).await;
    let text = asked(&api, 0);
    assert!(text.contains("; the user stopped it."), "{text}");
    engine.shutdown();
}
