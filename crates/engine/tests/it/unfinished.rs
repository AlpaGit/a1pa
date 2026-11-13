//! What is left to do in a conversation's folders (`alpaa_engine::unfinished`): its TEMP markers
//! looked at again at the end of each turn, told to the front ends, and read by the next turn
//! after the view, a short list.

use crate::common;
use std::time::Duration;

use alpaa_engine::EngineEvent;
use alpaa_engine::config::ConnectorKind;
use common::*;

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_markers_left_are_found_after_a_turn_and_read_after_the_view() {
    let dir = tempfile::tempdir().unwrap();
    let shop = dir.path().join("shop");
    std::fs::create_dir_all(shop.join("src")).unwrap();
    // A repository of its own, so git looks in it alone (the folder may sit under another one).
    let made = std::process::Command::new("git")
        .args(["init", "-q"])
        .current_dir(&shop)
        .status();
    // Skipped without git.
    if !made.is_ok_and(|s| s.success()) {
        return;
    }
    // The marker put together, so the repository's own sweep does not list this test.
    let marker = concat!("TE", "MP:");
    let text: String = (1..=2)
        .map(|k| format!("fn f{k}() {{}} // {marker} step {k} (waits for: the parser)\n"))
        .collect();
    std::fs::write(shop.join("src").join("lib.rs"), text).unwrap();
    let api = Fake::new(ok("answered"));
    let (engine, mut rx) = engine(
        dir.path(),
        vec![("api", ConnectorKind::AnthropicApi, api.clone())],
    );
    let meta = engine.create_in(vec![shop.clone()]);
    engine.send(&meta.id, "hello".into());
    // The turn looked at its folder: every front end is told what it holds, before the turn's
    // end or after it.
    let (mut rested, mut found) = (false, false);
    until(&mut rx, Duration::from_secs(20), |e| {
        rested |= idle(e);
        found |= matches!(e, EngineEvent::Unfinished(m) if m.folder == shop && m.count() == 2);
        rested && found
    })
    .await;
    engine.send(&meta.id, "again".into());
    let mut began = false;
    until(&mut rx, Duration::from_secs(20), |e| {
        began |= running(e);
        began && idle(e)
    })
    .await;
    // What follows the turn done, its look at the folder too: the folder's removal would not get
    // past a git at work there.
    let start = std::time::Instant::now();
    while !engine.tests_settled(&meta.id) {
        assert!(
            start.elapsed() < Duration::from_secs(20),
            "the turn's looks end"
        );
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    let asks = api.turn_asks();
    let state: String = asks[1].blocks.iter().map(|b| b.text.as_str()).collect();
    assert!(
        state.contains("Open TEMP markers in this chat's folders"),
        "{state}"
    );
    assert!(state.contains("- src/lib.rs:2: step 2 (waits for: the parser)"));
    engine.shutdown();
}
