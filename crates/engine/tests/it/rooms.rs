//! Rooms (`alpaa_engine::rooms`): two conversations of one project are in its room, made at the
//! first post; a post that names a member reaches it by its mail and starts its turn, and is
//! logged in the room's thread; a disconnected member gets nothing and can't post; the user's
//! words in the room reach the members they name, and start no turn in the room.

use crate::common;
use std::time::{Duration, Instant};

use alpaa_core::Kind;
use alpaa_engine::EngineEvent;
use alpaa_engine::config::ConnectorKind;
use alpaa_engine::rooms::Change;
use common::*;
use futures::FutureExt;
use serde_json::json;

const WITHIN: Duration = Duration::from_secs(20);

/// Conversation `id`'s mail delivered once `n` messages wait in it (the quiet of this binary is
/// the subchats tests' long one).
async fn deliver(engine: &alpaa_engine::Engine, id: &str, n: usize) {
    let end = Instant::now() + WITHIN;
    loop {
        let waiting = engine
            .conversations()
            .iter()
            .find(|m| m.id == id)
            .map_or(0, |m| m.mail.iter().filter(|x| x.at.is_none()).count());
        if waiting >= n {
            alpaa_engine::subchats::tests_deliver(engine, id);
            return;
        }
        assert!(Instant::now() < end, "{n} mail for {id}, {waiting} so far");
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
}

/// A turn's script: "Post <words>" posts them in the room and says the tool's answer; "Who"
/// says who is there; a mention from the room is acknowledged; anything else noted.
fn member() -> std::sync::Arc<Fake> {
    Fake::new(move |c: Call| {
        async move {
            let text = turn_text(&c.ask);
            let tools = c.ask.tools.clone().unwrap();
            let last = text.lines().last().unwrap_or("").to_string();
            if let Some(words) = last.strip_prefix("Post ") {
                let said = tools
                    .call("room_post".into(), json!({ "text": words }))
                    .await;
                reply(&c.events, &format!("posted: {}", said.text))
            } else if last == "Who" {
                let said = tools.call("room_members".into(), json!({})).await;
                reply(&c.events, &format!("members: {}", said.text))
            } else if text.contains("in your room") {
                reply(&c.events, "heard the room")
            } else {
                reply(&c.events, "noted")
            }
        }
        .boxed()
    })
}

fn said(e: &EngineEvent, id: &str, start: &str) -> bool {
    matches!(e, EngineEvent::Logged { id: of, roots }
        if of == id && roots.iter().any(|r| r.kind == Kind::Agent && r.text.starts_with(start)))
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_room_carries_mentions_between_its_members() {
    let dir = tempfile::tempdir().unwrap();
    let folder = tempfile::tempdir().unwrap();
    let (engine, mut rx) = engine(
        dir.path(),
        vec![("a", ConnectorKind::AnthropicApi, member())],
    );
    let alpha = engine.create().id;
    let beta = engine.create().id;
    for (id, title) in [(&alpha, "Alpha"), (&beta, "Beta")] {
        engine.rename(id, title.into());
        engine.set_folders(id, vec![folder.path().to_path_buf()]);
    }
    // Before any post, no room is made: the tools say so.
    engine.send(&alpha, "Who".into());
    until(&mut rx, WITHIN, |e| {
        said(e, &alpha, "members: Nothing was posted in your room yet")
    })
    .await;

    // Alpha names Beta: the room is made at this first post, the post is in its thread, and
    // Beta's turn takes it.
    engine.send(&alpha, "Post @beta can you review the parser?".into());
    let evs = until(&mut rx, WITHIN, |e| {
        said(e, &alpha, "posted: Posted in room")
    })
    .await;
    let room = engine.room_open(&alpha).expect("their project's room");
    assert_eq!(engine.room_open(&beta).as_deref(), Some(room.as_str()));
    let head = format!("[Alpha] Chat {alpha} says in the room:\n\n@beta can you");
    assert!(
        evs.iter().any(|e| matches!(e, EngineEvent::Logged { id, roots }
            if *id == room && roots.iter().any(|r| r.kind == Kind::Work && r.text.starts_with(&head)))),
        "the post in the room's thread"
    );
    deliver(&engine, &beta, 1).await;
    until(&mut rx, WITHIN, |e| said(e, &beta, "heard the room")).await;

    // Beta disconnected: Alpha's post does not reach it, and Beta can't use the room.
    engine.room_change(
        &room,
        Change::Connect {
            id: beta.clone(),
            on: false,
        },
    );
    until(&mut rx, WITHIN, idle).await;
    engine.send(&alpha, "Post @beta again?".into());
    let evs = until(&mut rx, WITHIN, |e| said(e, &alpha, "posted:")).await;
    assert!(
        evs.iter().any(|e| said(e, &alpha, "posted: Posted in room")
            && format!("{e:?}").contains("@beta disconnected")),
        "{evs:?}"
    );
    engine.send(&beta, "Who".into());
    until(&mut rx, WITHIN, |e| {
        said(e, &beta, "members: This chat is disconnected")
    })
    .await;

    // The user's words in the room reach Alpha, and start no turn in the room.
    engine.send(&room, "@alpha please sum up".into());
    deliver(&engine, &alpha, 1).await;
    let evs = until(&mut rx, WITHIN, |e| said(e, &alpha, "heard the room")).await;
    assert!(
        !evs.iter()
            .any(|e| matches!(e, EngineEvent::Logged { id, roots }
            if *id == room && roots.iter().any(|r| r.kind == Kind::Agent))),
        "no turn in the room"
    );
    shut_down(engine).await;
}

/// A conversation another one started is in that one's room, whatever its folder, and the user
/// takes it out of it like any other member.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_launched_conversation_joins_its_launchers_room() {
    let dir = tempfile::tempdir().unwrap();
    let (here, there) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (engine, _rx) = engine(
        dir.path(),
        vec![("a", ConnectorKind::AnthropicApi, member())],
    );
    let lead = engine.create().id;
    let front = engine.create().id;
    engine.set_folders(&lead, vec![here.path().to_path_buf()]);
    engine.set_folders(&front, vec![there.path().to_path_buf()]);
    engine.reattach(&front, &lead);

    let room = engine.room_open(&front).expect("its launcher's room, made");
    assert_eq!(engine.room_open(&lead).as_deref(), Some(room.as_str()));
    engine.room_change(&room, Change::Remove { id: front.clone() });
    assert_eq!(engine.room_open(&front), None, "taken out, it is in none");
    assert_eq!(engine.room_open(&lead).as_deref(), Some(room.as_str()));
    shut_down(engine).await;
}
