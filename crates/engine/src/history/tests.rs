//! The composer's history on temporary data folders: no network, no provider.

use std::sync::Arc;
use std::time::{Duration, Instant};

use alpaa_core::Kind;
use alpaa_memory::NewMsg;

use super::*;
use crate::config::Paths;
use crate::saver::Saver;
use crate::search::Sent;
use crate::{Engine, Options};

/// A text cleared is kept once it holds enough to recall, the same text once (its newest), across
/// a restart; past the bound, the oldest go.
#[test]
fn a_text_cleared_is_kept_once_and_the_oldest_go() {
    let dir = tempfile::tempdir().unwrap();
    let c = Cleared::load(dir.path(), Saver::inline());
    c.keep("too short to keep".into());
    assert!(c.texts().is_empty());
    assert!(
        !dir.path().join("cleared.json").exists(),
        "none kept: no byte"
    );
    c.keep("a long question I took back".into());
    c.keep("another long question to recall".into());
    c.keep("a long question I took back".into());
    let back = Cleared::load(dir.path(), Saver::inline());
    let texts: Vec<String> = back
        .texts()
        .into_iter()
        .map(|(_, t)| t.to_string())
        .collect();
    assert_eq!(
        texts,
        [
            "another long question to recall",
            "a long question I took back"
        ],
        "kept once, its newest last"
    );
    for k in 0..60 {
        back.keep(format!("a cleared text number {k:03}"));
    }
    let texts = back.texts();
    assert_eq!(texts.len(), 50);
    assert_eq!(&*texts[0].1, "a cleared text number 010");
}

fn sent(conversation: &str, date: i64, text: &str) -> Sent {
    Sent {
        conversation: conversation.into(),
        date,
        text: text.into(),
    }
}

/// A look shows each text's own words (a message's files left out, its first line's indent
/// kept), each text once at its newest, the newest first, sent and cleared together; a cleared
/// text holds every word typed.
#[test]
fn a_look_shows_words_once_the_newest_first() {
    let file = "Deploy the worker please\n\nnotes.txt:\n```file\nthe staging host\n```";
    let looked = |typed: &str| {
        merged(
            vec![
                sent("a", 30, file),
                sent("b", 20, "Deploy the worker please"),
                sent("b", 10, "What about the staging host?"),
                sent("b", 8, "\n    let x = worker();\n"),
            ],
            vec![(5, "a draft about the worker I took back".into())],
            typed,
            LIMIT,
        )
    };
    let all = looked("");
    let texts: Vec<&str> = all.iter().map(|r| r.text.as_str()).collect();
    assert_eq!(
        texts,
        [
            "Deploy the worker please",
            "What about the staging host?",
            "    let x = worker();",
            "a draft about the worker I took back",
        ]
    );
    assert_eq!((all[0].date, all[0].from.as_deref()), (30, Some("a")));
    assert_eq!(all[3].from, None, "cleared from a field");
    // Words typed: shown in the excerpt; a cleared text without them is left out.
    let worker = looked("work");
    assert_eq!(&worker[0].snippet[worker[0].found[0].clone()], "worker");
    assert!(looked("staging").iter().all(|r| r.from.is_some()));
}

/// A text that comes back goes after what the field holds, never over it.
#[test]
fn a_text_back_keeps_the_field() {
    assert_eq!(joined("", "mis de côté"), "mis de côté");
    assert_eq!(joined("  \n", "mis de côté"), "mis de côté");
    assert_eq!(joined("en cours", "mis de côté"), "en cours\n\nmis de côté");
}

/// The texts a1pa wrote for a gesture are not the user's to recall.
#[test]
fn a_plan_carried_out_is_no_message_of_the_user() {
    assert!(by_a1pa(
        "Exécute le plan que tu viens de proposer (message 41)."
    ));
    assert!(by_a1pa("Carry out the plan you just proposed (message 3)."));
    assert!(!by_a1pa(
        "Carry out the plan you just proposed (message ?)."
    ));
    assert!(!by_a1pa("Carry out the plan"));
}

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

/// The look once the index caught up and it shows `n` texts (or the last one, at the deadline).
async fn recalled(engine: &Engine, typed: &str, n: usize) -> Recall {
    let start = Instant::now();
    loop {
        let r = engine.recall(typed, LIMIT).await;
        if (!r.partial && r.items.len() == n) || start.elapsed() > Duration::from_secs(20) {
            return r;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

/// The user's messages come back from every conversation, never the agent's replies; with
/// nothing typed, the latest; a text cleared from a field comes back with them.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_users_messages_come_back_from_any_conversation() {
    let (_dir, engine) = start();
    let one = engine.create();
    let two = engine.create();
    engine.seed(
        &one.id,
        vec![
            NewMsg::new(Kind::User, "Rename the parser module"),
            NewMsg::new(Kind::Agent, "The parser module is renamed."),
        ],
    );
    engine.seed(
        &two.id,
        vec![
            NewMsg::new(Kind::User, "Write the tests of the parser"),
            NewMsg::new(Kind::Agent, "Done: three tests of the parser."),
            // Found by its file alone, and a plan carried out: neither comes back.
            NewMsg::new(
                Kind::User,
                "Look at this\n\nnotes.txt:\n```file\nthe parser host\n```",
            ),
            NewMsg::new(
                Kind::User,
                "Carry out the plan you just proposed (message 1).",
            ),
        ],
    );
    let found = recalled(&engine, "parser", 2).await;
    let mut texts: Vec<&str> = found.items.iter().map(|r| r.text.as_str()).collect();
    texts.sort();
    assert_eq!(
        texts,
        ["Rename the parser module", "Write the tests of the parser"],
        "{found:?}"
    );
    assert!(found.items.iter().all(|r| r.from.is_some()));
    engine.keep_cleared("the parser should keep its comments".into());
    let latest = recalled(&engine, "", 4).await;
    assert_eq!(latest.items.len(), 4, "{latest:?}");
    assert_eq!(latest.items[0].text, "the parser should keep its comments");
    assert!(latest.items.iter().all(|r| !r.text.starts_with("Done")));
    assert!(latest.items.iter().all(|r| !r.text.starts_with("Carry")));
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
