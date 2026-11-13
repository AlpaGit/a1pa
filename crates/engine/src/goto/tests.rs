//! Going to a message, on temporary data folders: no network, no provider.

use std::sync::Arc;
use std::time::{Duration, Instant};

use alpaa_core::Kind;
use alpaa_memory::NewMsg;

use super::*;
use crate::config::Paths;
use crate::{Engine, Options};

fn start() -> (tempfile::TempDir, Engine) {
    let dir = tempfile::tempdir().unwrap();
    let (engine, _rx) = Engine::start_on(
        tokio::runtime::Handle::current(),
        Options {
            paths: Paths::in_dir(dir.path()),
            factory: Arc::new(|_, _| None),
            pricer: Arc::new(|_, _| 0),
            features: Default::default(),
        },
    );
    (dir, engine)
}

/// The look once it shows `n` messages and the index caught up (or the last one, at the
/// deadline).
async fn looked(engine: &Engine, id: &str, typed: &str, n: usize) -> Sents {
    let start = Instant::now();
    loop {
        let s = engine.sent_in(id, typed, LIMIT).await;
        if (!s.partial && s.items.len() == n) || start.elapsed() > Duration::from_secs(20) {
            return s;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

fn texts(s: &Sents) -> Vec<String> {
    s.items.iter().map(|m| said::row(m).into_owned()).collect()
}

/// The user's messages of the conversation, the newest first, each at its first page with its
/// text as logged: never the agent's, nor one a1pa wrote for a gesture; a message of files alone
/// by their names. With words, those holding every one of them in their own words.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_conversation_lists_the_users_messages_the_newest_first() {
    let (_dir, engine) = start();
    let one = engine.create();
    let file = "Look at this\n\nnotes.txt:\n```file\nthe parser host\n```";
    engine.seed(
        &one.id,
        vec![
            NewMsg::new(Kind::User, "Rename the parser module"),
            NewMsg::new(Kind::Agent, "The parser module is renamed."),
            NewMsg::new(Kind::User, file),
            NewMsg::new(Kind::Tool, "read parser.rs"),
            NewMsg::new(
                Kind::User,
                "Carry out the plan you just proposed (message 1).",
            ),
            NewMsg::new(Kind::User, "\n\nnotes.txt:\n```file\nonly a file\n```"),
            NewMsg::new(Kind::User, "Write the tests of the parser"),
        ],
    );
    let all = looked(&engine, &one.id, "", 4).await;
    assert_eq!(
        texts(&all),
        [
            "Write the tests of the parser",
            "Files: notes.txt",
            "Look at this",
            "Rename the parser module",
        ],
        "{all:?}"
    );
    assert_eq!(all.items[0].first, 6);
    assert_eq!(all.items[2].files, ["notes.txt"]);
    assert_eq!(
        engine
            .sent_text(&one.id, all.items[2].first)
            .await
            .as_deref(),
        Some(file),
        "copied and edited as logged"
    );
    assert_eq!(
        engine.sent_text(&one.id, 1).await,
        None,
        "not one of the user's"
    );
    assert!(!all.older, "the whole conversation was read");

    // Words: in its own words only (the file's are not), each word marked.
    let parser = looked(&engine, &one.id, "parser", 2).await;
    assert_eq!(
        texts(&parser),
        ["Write the tests of the parser", "Rename the parser module"],
        "{parser:?}"
    );
    let marked = &parser.items[0];
    assert_eq!(&marked.snippet[marked.found[0].clone()], "parser");
    engine.shutdown();
}

/// A branch lists its parent's messages before its cut, then its own; never those after the cut.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_branch_lists_its_parents_past_before_its_cut() {
    let (_dir, engine) = start();
    let one = engine.create();
    engine.seed(
        &one.id,
        vec![
            NewMsg::new(Kind::User, "First question about the cache"),
            NewMsg::new(Kind::Agent, "An answer."),
            NewMsg::new(Kind::User, "Second question about the cache"),
            NewMsg::new(Kind::Agent, "Another answer."),
        ],
    );
    looked(&engine, &one.id, "", 2).await;
    let branch = engine
        .branch(&one.id, 2, Some("Edited question about the cache".into()))
        .expect("a branch");
    let all = looked(&engine, &branch.id, "", 2).await;
    assert_eq!(
        texts(&all),
        [
            "Edited question about the cache",
            "First question about the cache"
        ],
        "{all:?}"
    );
    let found = looked(&engine, &branch.id, "cache", 2).await;
    assert_eq!(
        texts(&found),
        [
            "Edited question about the cache",
            "First question about the cache"
        ],
        "{found:?}"
    );
    engine.shutdown();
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
}
