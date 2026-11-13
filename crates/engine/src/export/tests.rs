//! A conversation exported, on a temporary data folder: no network, no provider.

use std::sync::Arc;
use std::time::{Duration, Instant};

use alpaa_core::Kind;
use alpaa_memory::NewMsg;

use super::*;
use crate::config::Paths;
use crate::{Engine, Options};

fn said(id: u64, kind: Kind, text: &str) -> Said {
    Said {
        id,
        kind,
        date: 1,
        text: Some(text.into()),
        images: Vec::new(),
    }
}

/// Markdown: a heading per message, who and when; a tool step in a fence that holds it whole,
/// even when it holds backticks.
#[test]
fn markdown_heads_each_message_and_fences_the_steps() {
    let md = markdown(
        "Parser",
        &[
            said(0, Kind::User, "Rename it"),
            said(1, Kind::Tool, "Bash {\"command\":\"echo ```\"}"),
            said(2, Kind::Agent, "Renamed.\n\n"),
        ],
    );
    assert!(md.starts_with("# Parser\n\n## "), "{md}");
    assert_eq!(md.matches("\n## ").count(), 3, "{md}");
    assert!(md.contains("\n\nRename it\n"), "{md}");
    assert!(md.contains("\n## a1pa, "), "{md}");
    assert!(
        md.contains("````\nBash {\"command\":\"echo ```\"}\n````\n"),
        "{md}"
    );
    assert!(md.ends_with("\n\nRenamed.\n"), "{md}");
}

/// A reply stopped inside a code block has it closed in the export: what follows is no code;
/// a message that does not read is said in its place.
#[test]
fn a_code_block_left_open_is_closed_and_a_lost_message_said() {
    assert_eq!(open_fence("Look:\n```rust\nfn a() {"), Some("```".into()));
    assert_eq!(open_fence("  ~~~~\nx\n~~~~~\n"), None);
    assert_eq!(open_fence("````\n```\n"), Some("````".into()));
    assert_eq!(open_fence("    ```\nindented code\n"), None);
    let mut lost = said(1, Kind::Agent, "");
    lost.text = None;
    let md = markdown(
        "T",
        &[said(0, Kind::Agent, "Here:\n```rust\nfn a() {"), lost],
    );
    assert!(md.contains("fn a() {\n```\n\n## "), "{md}");
    assert!(
        md.ends_with(&format!("{}\n", said::export_unreadable())),
        "{md}"
    );
}
fn start(dir: &std::path::Path) -> Engine {
    let (engine, _rx) = Engine::start_on(
        tokio::runtime::Handle::current(),
        Options {
            paths: Paths::in_dir(dir),
            factory: Arc::new(|_, _| None),
            pricer: Arc::new(|_, _| 0),
            features: Default::default(),
        },
    );
    engine
}

/// The export once `id` holds `n` messages (seeded on the engine's runtime).
async fn exported(engine: &Engine, id: &str, format: Format, steps: bool, n: usize) -> String {
    let start = Instant::now();
    loop {
        let text = engine.export(id, format, steps).await.unwrap_or_default();
        let count = match format {
            Format::Json => serde_json::from_str::<serde_json::Value>(&text)
                .ok()
                .and_then(|v| v["messages"].as_array().map(Vec::len))
                .unwrap_or(0),
            Format::Markdown => text.matches("\n## ").count(),
        };
        if count == n || start.elapsed() > Duration::from_secs(20) {
            return text;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

/// The branch shown is exported, its parent's past with it; the tool steps only on request; JSON
/// says each message's kind, date and text, its pages joined.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_branch_exports_its_past_and_its_steps_on_request() {
    let dir = tempfile::tempdir().unwrap();
    let engine = start(dir.path());
    let meta = engine.create();
    engine.rename(&meta.id, "Parser".into());
    let long_text = "a line of the pasted log\n".repeat(3_000);
    let mut pictured = NewMsg::new(Kind::User, &long_text);
    pictured.images = vec![[1u8; 16]];
    engine.seed(
        &meta.id,
        vec![
            NewMsg::new(Kind::User, "Rename the parser"),
            NewMsg::new(Kind::Tool, "Bash {\"command\":\"ls\"}"),
            NewMsg::new(Kind::Echo, "parser.rs"),
            NewMsg::new(Kind::Agent, "Renamed."),
            pictured,
            NewMsg::new(Kind::User, "Now the tests"),
        ],
    );
    let all = exported(&engine, &meta.id, Format::Json, true, 6).await;
    let v: serde_json::Value = serde_json::from_str(&all).unwrap();
    assert_eq!(v["title"], "Parser");
    // Three pages, one message, whole; its picture where the file store keeps it.
    let long = &v["messages"][4];
    assert_eq!(long["text"].as_str().map(str::len), Some(long_text.len()));
    let picture = long["images"][0].as_str().unwrap();
    assert!(picture.ends_with(&"01".repeat(16)), "{picture}");
    let kinds: Vec<&str> = v["messages"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["kind"].as_str().unwrap())
        .collect();
    assert_eq!(kinds, ["user", "tool", "echo", "a1pa", "user", "user"]);
    assert!(
        v["messages"][0]["date"]
            .as_str()
            .is_some_and(|d| d.contains('T'))
    );
    let words = exported(&engine, &meta.id, Format::Markdown, false, 4).await;
    assert!(
        !words.contains("parser.rs") && words.contains("Renamed."),
        "{words}"
    );
    // A branch cut before the last message, its own words after the parent's past.
    let last = v["messages"][5]["id"].as_u64().unwrap();
    let branch = engine
        .branch(&meta.id, last, Some("Now the docs".into()))
        .unwrap();
    let words = exported(&engine, &branch.id, Format::Markdown, false, 4).await;
    assert!(
        words.contains("Rename the parser") && words.contains("Now the docs"),
        "{words}"
    );
    assert!(!words.contains("Now the tests"), "{words}");
    engine.shutdown();
}

/// A title becomes a file's name: what a file system refuses goes, never an empty name.
#[test]
fn a_title_makes_a_file_name() {
    assert_eq!(file_name("Plan: v2 / v3?", Format::Json), "Plan v2 v3.json");
    assert_eq!(file_name("Notes.", Format::Markdown), "Notes.md");
    assert!(file_name("...", Format::Markdown).len() > ".md".len());
    assert_eq!(file_name("Nul", Format::Markdown), "a1pa Nul.md");
    assert_eq!(file_name("com3.v2", Format::Json), "a1pa com3.v2.json");
    let long = file_name(&"é".repeat(200), Format::Markdown);
    assert!(long.len() <= 120 + ".md".len(), "{long}");
}

#[test]
fn every_word_has_the_same_holes_in_both_languages() {
    let holes = |s: &'static str| -> Vec<&'static str> {
        s.split('{')
            .skip(1)
            .filter_map(|r| r.split('}').next())
            .collect()
    };
    for (name, fr, en) in super::said::ALL {
        assert_eq!(holes(fr), holes(en), "{name}");
    }
    // Every kind has a name of its own, the phone's table holding those it lends.
    for kind in [Kind::Ai, Kind::Note, Kind::Work] {
        assert!(!said::who(kind).contains("_kind"), "{kind:?}");
    }
}
