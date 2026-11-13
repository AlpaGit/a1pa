//! Skills in a1pa's own turns (docs/MEMORY.md §7.4, docs/CONNECTORS.md §6.12): an API's turn
//! reads the present skills whole and the offered ones by name before its view, the same block
//! from one turn to the next, and loads an offered one with the `skill` tool.

use crate::common;
use std::sync::atomic::Ordering;
use std::time::Duration;

use alpaa_engine::config::ConnectorKind;
use common::*;

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_api_turn_reads_its_skills_before_the_view_and_loads_one() {
    let dir = tempfile::tempdir().unwrap();
    let api = Fake::new(ok("answered"));
    let (engine, mut rx) = engine(
        dir.path(),
        vec![("api", ConnectorKind::AnthropicApi, api.clone())],
    );
    let meta = engine.create();
    for text in ["hello", "again"] {
        engine.send(&meta.id, text.into());
        until(&mut rx, Duration::from_secs(20), replied).await;
        until(&mut rx, Duration::from_secs(20), idle).await;
    }
    let asks = api.turn_asks();
    assert_eq!(asks.len(), 2);
    let first = &asks[0].blocks[0].text;
    assert!(first.starts_with("Skills:"), "{first}");
    assert!(
        first.contains("<skill name=\"natural-writing\">"),
        "present whole"
    );
    assert!(first.contains("\n- testing: "), "offered by name");
    assert!(
        !first.contains("adversarial-review"),
        "the review is a coding agent's"
    );
    assert_eq!(
        asks[1].blocks[0].text, *first,
        "the same block each turn: read from the cache"
    );
    let tools = asks[0].tools.clone().unwrap();
    assert!(tools.specs().iter().any(|s| s.name == "skill"));
    let said = tools
        .call("skill".into(), serde_json::json!({ "name": "testing" }))
        .await;
    assert!(
        said.text.starts_with("<skill name=\"testing\">"),
        "{}",
        said.text
    );
    engine.shutdown();
}

/// A model whose window cannot hold the present skills whole beside its view gets them by name,
/// or none: its request stays within its window, everything it carries counted (the system
/// prompt, the blocks, the tools' definitions; docs/MEMORY.md §7).
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_small_window_never_gets_a_request_too_long_from_the_skills() {
    let dir = tempfile::tempdir().unwrap();
    let api = Fake::new(ok("answered"));
    let (engine, mut rx) = engine(
        dir.path(),
        vec![("api", ConnectorKind::AnthropicApi, api.clone())],
    );
    let last = |api: &std::sync::Arc<Fake>| -> alpaa_core::Ask {
        api.turn_asks().last().cloned().expect("a turn")
    };
    let bytes = |a: &alpaa_core::Ask| -> usize {
        let tools: usize = a.tools.as_ref().map_or(0, |t| {
            t.specs()
                .iter()
                .map(|s| s.name.len() + s.description.len() + s.schema.to_string().len())
                .sum()
        });
        a.system.len() + a.blocks.iter().map(|b| b.text.len()).sum::<usize>() + tools
    };
    let first = engine.create();
    engine.send(&first.id, "hello".into());
    until(&mut rx, Duration::from_secs(20), idle).await;
    let wide = last(&api);
    let whole = wide.blocks[0].text.len();
    assert!(
        wide.blocks[0].text.contains("<skill"),
        "a wide window: whole"
    );
    // Windows that leave just less than the whole block's room, then barely any.
    let base = bytes(&wide) - whole;
    for room in [whole - 1, 16] {
        let tokens = (base + room + 64) as u64 * 4 / 9;
        api.context.store(tokens, Ordering::SeqCst);
        let meta = engine.create();
        engine.send(&meta.id, "hello".into());
        until(&mut rx, Duration::from_secs(20), idle).await;
        let small = last(&api);
        let head = &small.blocks[0].text;
        assert!(!head.contains("<skill"), "{head}");
        let window = tokens * 3;
        assert!(
            (bytes(&small) + 64) as u64 <= window - window / 4,
            "{} bytes in a window of {tokens} tokens",
            bytes(&small)
        );
    }
    engine.shutdown();
}

/// A conversation whose feature is not yet in production, in a project that is (item 54): its
/// turns read `hardcutover-feature` whole, never `hardcutover`; its branch keeps the mark.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_feature_not_yet_in_production_reads_its_cutover_and_its_branch_keeps_it() {
    let dir = tempfile::tempdir().unwrap();
    let project = dir.path().join("shop");
    std::fs::create_dir_all(&project).unwrap();
    let api = Fake::new(ok("answered"));
    let (engine, mut rx) = engine(
        dir.path(),
        vec![("api", ConnectorKind::AnthropicApi, api.clone())],
    );
    let meta = engine.create_in(vec![project]);
    engine.set_unreleased(&meta.id, true);
    engine.send(&meta.id, "hello".into());
    until(&mut rx, Duration::from_secs(20), replied).await;
    until(&mut rx, Duration::from_secs(20), idle).await;
    let first = &api.turn_asks()[0].blocks[0].text;
    assert!(
        first.contains("<skill name=\"hardcutover-feature\">"),
        "{first}"
    );
    assert!(!first.contains("<skill name=\"hardcutover\">"));
    let branch = engine.branch(&meta.id, 0, Some("again".into())).unwrap();
    assert!(branch.unreleased, "a branch works on the same feature");
    engine.shutdown();
}
