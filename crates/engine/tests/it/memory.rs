//! Journal maintenance at rest (docs/STORAGE.md §5).

use std::time::{Duration, Instant};

use alpaa_engine::config::ConnectorKind;

use crate::common::{Fake, engine, idle, ok, until};

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_resting_conversation_seals_its_full_segments() {
    let dir = tempfile::tempdir().unwrap();
    let (engine, mut rx) = engine(
        dir.path(),
        vec![("a", ConnectorKind::AnthropicApi, Fake::new(ok("ok")))],
    );
    engine.set_maintenance(Duration::from_millis(50), 1);
    let meta = engine.create();
    engine.send(&meta.id, "hello".into());
    until(&mut rx, Duration::from_secs(20), idle).await;
    let main = dir
        .path()
        .join("data")
        .join("conversations")
        .join(&meta.id)
        .join("main");
    let start = Instant::now();
    loop {
        let sealed = std::fs::read_dir(&main)
            .unwrap()
            .flatten()
            .any(|e| e.path().extension().is_some_and(|x| x == "zst"));
        if sealed {
            break;
        }
        assert!(
            start.elapsed() < Duration::from_secs(20),
            "nothing sealed at rest"
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    engine.shutdown();
}
