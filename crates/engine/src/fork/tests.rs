use std::sync::Arc;

use alpaa_core::Kind;
use alpaa_memory::NewMsg;
use serde_json::json;

use crate::conversations::{Parent, Session};

fn runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .enable_all()
        .build()
        .unwrap()
}

fn engine(rt: &tokio::runtime::Runtime, dir: &std::path::Path) -> crate::Engine {
    crate::saver::tests_without_disk_flush();
    let (e, _rx) = crate::Engine::start_on(
        rt.handle().clone(),
        crate::Options {
            paths: crate::config::Paths::in_dir(dir),
            factory: Arc::new(|_, _| None),
            pricer: Arc::new(|_, _| 0),
        },
    );
    e.inner.search.close();
    e.add_connector(crate::demo::connector());
    e
}

/// A conversation of four messages, the second one on two pages, with the agent's session that
/// took part in all of them.
fn talked(rt: &tokio::runtime::Runtime, e: &crate::Engine, folder: &std::path::Path) -> String {
    let id = e.create_in(vec![folder.to_path_buf()]).id;
    let chat = rt.block_on(e.inner.chat(&id)).unwrap();
    chat.logged(|mem| {
        mem.push(vec![
            NewMsg::new(Kind::User, "one"),
            NewMsg::new(Kind::Agent, "x".repeat(40_000)),
            NewMsg::new(Kind::User, "three"),
            NewMsg::new(Kind::Agent, "four"),
        ])
    })
    .unwrap();
    e.inner.convs.lock().update(&id, |m| {
        m.title = "Plan".into();
        m.sessions.session = Some(Session {
            connector: "demo".into(),
            id: "s-1".into(),
            upto: 5,
            folder: String::new(),
        });
    });
    id
}

/// The user's fork of a conversation as it stands: a conversation of its own in the same
/// folders, on the same model, its draft empty, reading its whole past in the original's
/// journal (nothing copied), going on from a copy of the agent's session; what each writes
/// after stays its own.
#[test]
fn a_fork_reads_its_past_in_the_original_and_goes_on_beside_it() {
    let rt = runtime();
    let dir = tempfile::tempdir().unwrap();
    let e = engine(&rt, dir.path());
    let folder = dir.path().join("project");
    let id = talked(&rt, &e, &folder);
    e.set_draft(&id, "half typed".into());
    let fork = rt.block_on(e.fork(&id, None)).expect("forked");
    assert_eq!(
        fork.forked,
        Some(Parent {
            id: id.clone(),
            at: 5
        })
    );
    assert_eq!(
        fork.parent, None,
        "a conversation of its own, no branch of its family"
    );
    assert_eq!(fork.title, super::said::named("Plan"));
    assert_eq!(fork.folders, [folder]);
    assert_eq!(fork.pick, e.inner.convs.lock().get(&id).unwrap().pick);
    assert!(fork.draft.is_empty());
    assert!(fork.sessions.fork);
    assert_eq!(
        fork.sessions.session.as_ref().map(|s| s.id.as_str()),
        Some("s-1")
    );
    let journal = e.inner.paths.conversations().join(&fork.id);
    let chat = rt.block_on(e.inner.chat(&fork.id)).unwrap();
    assert_eq!(alpaa_memory::base_of(&journal).unwrap(), Some(5));
    assert_eq!(chat.mem.count(), 5);
    assert_eq!(
        chat.mem.say(0, 5).0.len(),
        "one".len() + 40_000 + "threefour".len()
    );
    chat.logged(|mem| mem.push(vec![NewMsg::new(Kind::User, "the fork's own")]))
        .unwrap();
    let original = rt.block_on(e.inner.chat(&id)).unwrap();
    assert_eq!(original.mem.count(), 5);
    assert_eq!(chat.mem.message(5).unwrap().text, "the fork's own");
    e.shutdown();
}

/// Forked through a message: its last page included, nothing after it; the agent's session,
/// which took part after it, stays with the original (the fork starts its own).
#[test]
fn a_fork_through_a_message_keeps_it_whole_and_no_later_session() {
    let rt = runtime();
    let dir = tempfile::tempdir().unwrap();
    let e = engine(&rt, dir.path());
    let id = talked(&rt, &e, &dir.path().join("project"));
    // Message 1 is pages 1 and 2.
    let fork = rt.block_on(e.fork(&id, Some(1))).expect("forked");
    assert_eq!(fork.forked.map(|p| p.at), Some(3));
    assert_eq!((fork.sessions.session, fork.sessions.fork), (None, false));
    let chat = rt.block_on(e.inner.chat(&fork.id)).unwrap();
    assert_eq!(chat.mem.count(), 3);
    assert_eq!(chat.mem.message(2).unwrap().text.len() + 30_000, 40_000);
    e.shutdown();
}

/// An agent forks its own conversation: the fork is its child, reports to it, starts in Full
/// access with its task, and knows all that came before; a room cannot fork.
#[test]
fn an_agent_forks_its_conversation_into_a_child_that_reports_to_it() {
    let rt = runtime();
    let dir = tempfile::tempdir().unwrap();
    let e = engine(&rt, dir.path());
    let id = talked(&rt, &e, &dir.path().join("project"));
    let input = json!({ "title": "Other path", "task": "Try the other way." });
    let said = rt.block_on(
        e.inner
            .subchat_tool(&id, crate::subchats::prompt::FORK, &input),
    );
    let fork = e
        .conversations()
        .into_iter()
        .find(|m| m.launched_by.as_deref() == Some(id.as_str()))
        .expect("the fork, a child of the conversation");
    assert!(
        said.starts_with(&format!("Forked this chat into chat {}", fork.id)),
        "{said}"
    );
    assert_eq!(fork.title, "Other path");
    assert_eq!(fork.forked.as_ref().map(|p| p.at), Some(5));
    assert_eq!(fork.mode, Some(alpaa_core::Mode::Full));
    // Its task, logged as it arrives (at once: nothing to gather before it).
    let chat = rt.block_on(e.inner.chat(&fork.id)).unwrap();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
    let task = loop {
        if let Some(r) = chat.mem.message(5) {
            break r.text;
        }
        assert!(std::time::Instant::now() < deadline, "its task never came");
        std::thread::sleep(std::time::Duration::from_millis(2));
    };
    assert!(
        task.starts_with(&format!("[Plan] Chat {id} forked this chat"))
            && task.ends_with("Try the other way."),
        "{task}"
    );
    let missing = rt.block_on(e.inner.subchat_tool(
        &id,
        crate::subchats::prompt::FORK,
        &json!({ "title": "x" }),
    ));
    assert_eq!(missing, crate::subchats::prompt::NEEDS_FORK);
    // A room holds no turn: nothing forks it.
    let room = e.create().id;
    e.inner
        .convs
        .lock()
        .update(&room, |m| m.room = Some(crate::rooms::Room::default()));
    assert!(rt.block_on(e.fork(&room, None)).is_none());
    e.shutdown();
}

/// After a restart, a fork opens on its original's journal alone: the original wakes nothing (no
/// conversation of it opens), and opening it later takes that same journal.
#[test]
fn a_fork_reopened_reads_its_original_without_opening_it() {
    let rt = runtime();
    let dir = tempfile::tempdir().unwrap();
    let e = engine(&rt, dir.path());
    let id = talked(&rt, &e, &dir.path().join("project"));
    let fork = rt.block_on(e.fork(&id, None)).expect("forked");
    assert!(rt.block_on(e.inner.chat(&fork.id)).is_some());
    e.shutdown();
    drop(e);
    let e = engine(&rt, dir.path());
    let chat = rt.block_on(e.inner.chat(&fork.id)).expect("the fork opens");
    assert_eq!(chat.mem.message(0).map(|r| r.text).as_deref(), Some("one"));
    assert!(
        !e.inner.chats.lock().contains_key(&id),
        "its original wakes nothing"
    );
    let original = rt.block_on(e.inner.chat(&id)).expect("the original opens");
    assert_eq!(original.mem.count(), 5);
    assert!(
        e.inner.pasts.lock().is_empty(),
        "the journal taken by its conversation"
    );
    e.shutdown();
}
