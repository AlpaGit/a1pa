use std::sync::Arc;
use std::time::Duration;

use alpaa_core::Kind;
use alpaa_memory::NewMsg;

use super::*;
use crate::config::Paths;
use crate::{Options, demo};

fn rt() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap()
}

const FIRST: &str = "Comment éviter que l'interface se fige quand un calcul lourd tourne ?";

/// An engine, with the demo connector or none, and a conversation of one exchange named by its
/// first line.
fn setup(rt: &tokio::runtime::Runtime, dir: &std::path::Path, connector: bool) -> (Engine, String) {
    let (e, _rx) = Engine::start_on(
        rt.handle().clone(),
        Options {
            paths: Paths::in_dir(dir),
            factory: demo::factory(Duration::ZERO, None),
            pricer: Arc::new(|_, _| 0),
        },
    );
    if connector {
        e.add_connector(demo::connector());
    }
    let id = e.create().id;
    e.seed(
        &id,
        vec![
            NewMsg::new(Kind::User, FIRST),
            NewMsg::new(Kind::Agent, "Un exécuteur dédié garde l'interface fluide."),
        ],
    );
    let first_line = |m: &mut crate::conversations::Meta| m.title = title_from(FIRST);
    e.inner.convs.lock().update(&id, first_line);
    // Seeded on the engine's runtime: the exchange is there once the conversation holds it
    // (in milliseconds; the bound is for a machine under load).
    let seeded = (0..1000).any(|_| {
        let there = e.message_count(&id) == Some(2);
        if !there {
            std::thread::sleep(Duration::from_millis(20));
        }
        there
    });
    assert!(seeded, "the exchange never came");
    (e, id)
}

fn title(e: &Engine, id: &str) -> String {
    e.conversations()
        .into_iter()
        .find(|m| m.id == id)
        .map(|m| m.title)
        .unwrap_or_default()
}

/// Waits for the title to differ from `was` (20 s at most, for a machine under load).
fn settled(e: &Engine, id: &str, was: &str) -> String {
    for _ in 0..400 {
        let now = title(e, id);
        if now != was {
            return now;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    title(e, id)
}

/// After the first exchange, a conversation named by its first line gets a short title.
#[test]
fn a_new_conversation_gets_a_short_title() {
    let rt = rt();
    let dir = tempfile::tempdir().unwrap();
    let (e, id) = setup(&rt, dir.path(), true);
    let was = title(&e, &id);
    e.title_after_turn(&id);
    let now = settled(&e, &id, &was);
    assert_ne!(now, was);
    assert!(now.split_whitespace().count() <= 6, "{now}");
}

/// A title the user gave is never replaced on its own; the palette's regenerate does, as asked.
#[test]
fn a_title_given_by_the_user_stays() {
    let rt = rt();
    let dir = tempfile::tempdir().unwrap();
    let (e, id) = setup(&rt, dir.path(), true);
    e.rename(&id, "Mon sujet".into());
    e.title_after_turn(&id);
    std::thread::sleep(Duration::from_millis(400));
    assert_eq!(title(&e, &id), "Mon sujet");
    let said = rt.block_on(e.regenerate_title(&id));
    assert!(matches!(said, Retitled::Titled(_)), "{said:?}");
    assert_ne!(settled(&e, &id, "Mon sujet"), "Mon sujet");
}

/// A title an agent gave stays: no model is asked for one after it, and one asked before comes
/// too late. So does the first line's, once the user wrote it themselves.
#[test]
fn a_title_given_by_an_agent_stays() {
    let rt = rt();
    let dir = tempfile::tempdir().unwrap();
    let (e, id) = setup(&rt, dir.path(), true);
    let input = serde_json::json!({ "title": "Interface figée" });
    let said = rt.block_on(e.inner.subchat_tool(&id, "rename_chat", &input));
    assert!(said.contains("is now called \"Interface figée\""), "{said}");
    let asked = || tried().lock().unwrap().contains(&id);
    title_if_first_line(&e.inner, &id);
    set_if_unchanged(&e.inner, &id, &title_from(FIRST), "Du modèle".into());
    assert!(!asked());
    assert_eq!(title(&e, &id), "Interface figée");
    e.rename(&id, title_from(FIRST));
    title_if_first_line(&e.inner, &id);
    assert!(!asked());
}

/// Without a connector, the first line stays.
#[test]
fn without_a_connector_the_first_line_stays() {
    let rt = rt();
    let dir = tempfile::tempdir().unwrap();
    let (e, id) = setup(&rt, dir.path(), false);
    e.title_after_turn(&id);
    std::thread::sleep(Duration::from_millis(400));
    assert_eq!(title(&e, &id), title_from(FIRST));
    // Asked anyway, it says why none came.
    assert_eq!(rt.block_on(e.regenerate_title(&id)), Retitled::NoModel);
}

#[test]
fn a_title_comes_on_one_line_without_its_wrapping() {
    assert_eq!(
        clean("\"Rendu fluide sans blocage.\"\n"),
        "Rendu fluide sans blocage"
    );
    assert_eq!(
        clean("\n\n**Plan de migration**\nmore"),
        "Plan de migration"
    );
    assert_eq!(clean("« Idées pour Lyon »"), "Idées pour Lyon");
    assert_eq!(
        clean("The user asks about Lyon.\n<title>Balades à Lyon</title>"),
        "Balades à Lyon"
    );
}
