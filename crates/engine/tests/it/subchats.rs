//! Conversations that launch conversations (`alpaa_engine::subchats`): a child started by a tool,
//! its parent's folders and execution permissions, its report back to its parent as a `work`
//! message, reports in the quiet gathered into one turn, the trash taking the children with their
//! parent, a report after the user's Stop waiting for the user's next message, and mail an
//! earlier run left logged once.

use crate::common;
use std::sync::Arc;
use std::time::{Duration, Instant};

use alpaa_core::{Kind, Mode};
use alpaa_engine::EngineEvent;
use alpaa_engine::config::{ConnectorKind, Paths};
use common::*;
use futures::FutureExt;
use serde_json::json;

const WITHIN: Duration = Duration::from_secs(20);
/// The quiet mail waits for, in every test of this binary (one value: they run side by side): it
/// never ends by itself, each test delivers once it has seen what it waits for (`deliver`).
const QUIET: Duration = Duration::from_secs(3_600);

/// Conversation `id`'s mail delivered once `n` messages wait in it.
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

/// A turn's script: "Start them" starts the children `titles`, "Write to <id>" writes to that
/// conversation, a child answers its task, and anything else is noted.
fn family(titles: &'static [&'static str], gate: Option<Arc<tokio::sync::Barrier>>) -> Arc<Fake> {
    Fake::new(move |c: Call| {
        let gate = gate.clone();
        async move {
            let text = turn_text(&c.ask);
            let tools = c.ask.tools.clone().unwrap();
            if text.ends_with("Start them") {
                for title in titles {
                    // Asked freer than its parent: it gets its parent's mode.
                    let input =
                        json!({ "title": title, "task": format!("Do {title}."), "mode": "full" });
                    let said = tools.call("start_chat".into(), input).await;
                    assert!(said.text.starts_with("Started chat "), "{}", said.text);
                }
                reply(&c.events, "started")
            } else if let Some(to) = text
                .lines()
                .last()
                .and_then(|l| l.strip_prefix("Write to "))
            {
                let input = json!({ "id": to.trim(), "text": "logged" });
                let said = tools.call("message_chat".into(), input).await;
                assert!(said.text.starts_with("Sent to chat "), "{}", said.text);
                reply(&c.events, "written")
            } else if text.contains("This is a turn, not a compaction") {
                if let Some(gate) = gate {
                    gate.wait().await;
                }
                let task = text.lines().last().unwrap_or("").to_string();
                reply(&c.events, &format!("done: {task}"))
            } else {
                reply(&c.events, "noted")
            }
        }
        .boxed()
    })
}

/// The `work` messages logged in conversation `id` among `evs`.
fn reports(evs: &[EngineEvent], id: &str) -> Vec<String> {
    evs.iter()
        .filter_map(|e| match e {
            EngineEvent::Logged { id: at, roots } if at == id => Some(roots),
            _ => None,
        })
        .flatten()
        .filter(|r| r.kind == Kind::Work)
        .map(|r| r.text.clone())
        .collect()
}

/// Conversation `id` logged `text` as a reply.
fn said(e: &EngineEvent, id: &str, text: &str) -> bool {
    matches!(e, EngineEvent::Logged { id: at, roots }
        if at == id && roots.iter().any(|r| r.kind == Kind::Agent && r.text == text))
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_child_works_like_its_parent_and_reports_back() {
    alpaa_engine::subchats::tests_quiet(QUIET);
    let dir = tempfile::tempdir().unwrap();
    let work = tempfile::tempdir().unwrap();
    let a = family(&["Review"], None);
    let (engine, mut rx) = engine(
        dir.path(),
        vec![("a", ConnectorKind::AnthropicApi, a.clone())],
    );
    let parent = engine.create_in(vec![work.path().to_path_buf()]);
    engine.set_mode(&parent.id, Some(Mode::Plan));
    engine.send(&parent.id, "Start them".into());
    let mut evs = until(&mut rx, WITHIN, |e| said(e, &parent.id, "started")).await;
    deliver(&engine, &parent.id, 1).await;
    evs.extend(until(&mut rx, WITHIN, |e| said(e, &parent.id, "noted")).await);
    let child = engine
        .conversations()
        .into_iter()
        .find(|m| m.launched_by.as_deref() == Some(parent.id.as_str()))
        .expect("a child");
    // The planning coordinator delegates execution with approvals, under the requested title.
    assert_eq!(child.title, "Review");
    assert_eq!(child.folders, vec![work.path().to_path_buf()]);
    assert_eq!(child.mode, Some(Mode::Full));
    // Its task is its first message, from its parent; its last reply goes back whole and opens
    // the parent's next turn.
    let task = reports(&evs, &child.id);
    let from = format!("[Start them] Chat {} launched this chat", parent.id);
    assert!(task[0].starts_with(&from), "{task:?}");
    // It reaches the child's model as a turn's new message, saying where it comes from and that
    // it is no compaction, the work whole after it.
    let head = alpaa_engine::subchats::prompt::TASK;
    let asked: Vec<String> = a.turn_asks().iter().map(turn_text).collect();
    assert!(
        asked
            .iter()
            .any(|t| t.ends_with(&format!("[Start them] Chat {} {head}Do Review.", parent.id))),
        "{asked:?}"
    );
    let back = format!(
        "[Review] Chat {} finished its turn. Its last reply:\n\ndone: Do Review.",
        child.id
    );
    assert_eq!(reports(&evs, &parent.id), vec![back.clone()]);
    assert!(
        a.turn_asks()
            .iter()
            .any(|ask| turn_text(ask).ends_with(&back))
    );
    // To the trash with its parent, and back with it.
    let trashed = |e: &alpaa_engine::Engine| {
        let list = e.conversations();
        list.into_iter().find(|m| m.id == child.id).unwrap().trashed
    };
    engine.trash(&parent.id);
    assert!(trashed(&engine).is_some());
    engine.restore(&parent.id);
    assert!(trashed(&engine).is_none());
    // Successful completion archived the child while retaining its parentage. Bring it back
    // before exercising manual tidying and its Undo.
    assert!(
        engine
            .conversations()
            .iter()
            .find(|m| m.id == child.id)
            .unwrap()
            .settled
    );
    engine.untidy(&parent.id, vec![child.id.clone()]);
    let tidied = engine.tidy(&parent.id);
    assert_eq!(tidied, vec![child.id.clone()]);
    let kept = |e: &alpaa_engine::Engine| {
        let m = e
            .conversations()
            .into_iter()
            .find(|m| m.id == child.id)
            .unwrap();
        (m.settled, m.launched_by)
    };
    assert_eq!(kept(&engine), (true, Some(parent.id.clone())));
    engine.untidy(&parent.id, tidied);
    assert_eq!(kept(&engine), (false, Some(parent.id.clone())));
    engine.shutdown();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn reports_that_come_together_make_one_turn() {
    alpaa_engine::subchats::tests_quiet(QUIET);
    let dir = tempfile::tempdir().unwrap();
    // Both children finish at the same moment.
    let gate = Arc::new(tokio::sync::Barrier::new(2));
    let a = family(&["One", "Two"], Some(gate));
    let (engine, mut rx) = engine(
        dir.path(),
        vec![("a", ConnectorKind::AnthropicApi, a.clone())],
    );
    let parent = engine.create();
    engine.send(&parent.id, "Start them".into());
    deliver(&engine, &parent.id, 2).await;
    until(&mut rx, WITHIN, |e| said(e, &parent.id, "noted")).await;
    let read: Vec<String> = a
        .turn_asks()
        .iter()
        .map(turn_text)
        .filter(|t| t.contains("finished its turn"))
        .collect();
    assert_eq!(read.len(), 1, "one turn of the parent: {read:#?}");
    assert!(read[0].contains("done: Do One.") && read[0].contains("done: Do Two."));
    engine.shutdown();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn mail_an_earlier_run_left_is_logged_once() {
    alpaa_engine::subchats::tests_quiet(QUIET);
    let dir = tempfile::tempdir().unwrap();
    let a = family(&[], None);
    let (engine, mut rx) = engine(
        dir.path(),
        vec![("a", ConnectorKind::AnthropicApi, a.clone())],
    );
    let to = engine.create();
    let from = engine.create();
    engine.send(&from.id, format!("Write to {}", to.id));
    deliver(&engine, &to.id, 1).await;
    let evs = until(&mut rx, WITHIN, |e| said(e, &to.id, "noted")).await;
    let logged = reports(&evs, &to.id);
    assert_eq!(logged.len(), 1);
    // Its turn over: nothing of it is left for the next run to take up.
    until(&mut rx, WITHIN, |e| matches!(e, EngineEvent::Turn { id, state: alpaa_engine::TurnState::Idle, .. } if *id == to.id)).await;
    engine.shutdown();
    // As a crash between the journal and the meta leaves it: that message still on its way to
    // the journal's start, which holds it; and one more, never logged.
    let next = tempfile::tempdir().unwrap();
    copy_unlocked(dir.path(), next.path());
    let dir = next;
    let meta = Paths::in_dir(dir.path())
        .conversations()
        .join(&to.id)
        .join("meta.json");
    let mut m: serde_json::Value = serde_json::from_slice(&std::fs::read(&meta).unwrap()).unwrap();
    let again = format!("[x] Chat {} writes to you:\n\nagain", from.id);
    m["mail"] = json!([[0, &logged[0]], [null, &again]]);
    std::fs::write(&meta, serde_json::to_vec(&m).unwrap()).unwrap();
    let (engine, mut rx) = start(dir.path(), &[("a", a.clone())]);
    let evs = until(&mut rx, WITHIN, |e| {
        !reports(std::slice::from_ref(e), &to.id).is_empty()
    })
    .await;
    assert_eq!(reports(&evs, &to.id), vec![again]);
    engine.shutdown();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_report_after_the_users_stop_waits_for_their_next_message() {
    alpaa_engine::subchats::tests_quiet(QUIET);
    let dir = tempfile::tempdir().unwrap();
    let gate = Arc::new(tokio::sync::Barrier::new(2));
    let a = family(&["Long"], Some(Arc::clone(&gate)));
    let (engine, mut rx) = engine(
        dir.path(),
        vec![("a", ConnectorKind::AnthropicApi, a.clone())],
    );
    let parent = engine.create();
    engine.send(&parent.id, "Start them".into());
    until(&mut rx, WITHIN, |e| said(e, &parent.id, "started")).await;
    engine.stop(&parent.id);
    // The child finishes; its report reaches the journal and starts nothing.
    gate.wait().await;
    deliver(&engine, &parent.id, 1).await;
    until(&mut rx, WITHIN, |e| {
        !reports(std::slice::from_ref(e), &parent.id).is_empty()
    })
    .await;
    // Handed to the conversation's turns, not only logged, before the user writes.
    let end = Instant::now() + WITHIN;
    while alpaa_engine::subchats::tests_delivering(&engine, &parent.id) {
        assert!(Instant::now() < end, "the report never handed");
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    engine.send(&parent.id, "Go on".into());
    until(&mut rx, WITHIN, |e| said(e, &parent.id, "noted")).await;
    let read: Vec<String> = a
        .turn_asks()
        .iter()
        .map(turn_text)
        .filter(|t| t.contains("finished its turn"))
        .collect();
    assert_eq!(read.len(), 1, "{read:#?}");
    assert!(
        read[0].contains("done: Do Long.") && read[0].ends_with("Go on"),
        "{read:#?}"
    );
    engine.shutdown();
}

/// A child started as a ready-made agent runs on what its rule finds, in its mode, never freer
/// than its parent, what is passed beside it winning; a preset named as an agent is the preset.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_child_starts_as_a_ready_made_agent_or_a_preset() {
    alpaa_engine::subchats::tests_quiet(QUIET);
    let dir = tempfile::tempdir().unwrap();
    let work = tempfile::tempdir().unwrap();
    let a = Fake::new(move |c: Call| {
        async move {
            if turn_text(&c.ask).ends_with("Start them") {
                let tools = c.ask.tools.clone().unwrap();
                for input in [
                    json!({ "title": "Look", "task": "Look.", "agent": "explorer" }),
                    json!({ "title": "Free", "task": "Free.", "agent": "explorer", "mode": "full" }),
                    json!({ "title": "Mine", "task": "Mine.", "agent": "planner" }),
                ] {
                    let said = tools.call("start_chat".into(), input).await;
                    assert!(said.text.starts_with("Started chat "), "{}", said.text);
                }
                let gone = json!({ "title": "Gone", "task": "Gone.", "agent": "nobody" });
                let said = tools.call("start_chat".into(), gone).await;
                assert!(said.text.starts_with("No agent nobody"), "{}", said.text);
                reply(&c.events, "started")
            } else {
                reply(&c.events, "noted")
            }
        }
        .boxed()
    });
    let (engine, mut rx) = engine(dir.path(), vec![("a", ConnectorKind::AnthropicApi, a)]);
    let parent = engine.create_in(vec![work.path().to_path_buf()]);
    engine.set_mode(&parent.id, Some(Mode::Full));
    // The user's preset named as the Planner: theirs, not a1pa's.
    let saved = engine.save_preset(Some(&parent.id)).unwrap();
    engine.edit_preset(&saved, "planner".into(), String::new());
    engine.send(&parent.id, "Start them".into());
    until(&mut rx, WITHIN, |e| said(e, &parent.id, "started")).await;
    let child = |title: &str| {
        engine
            .conversations()
            .into_iter()
            .find(|m| m.title == title && m.launched_by.as_deref() == Some(parent.id.as_str()))
            .unwrap_or_else(|| panic!("{title}"))
    };
    let look = child("Look");
    assert_eq!(look.pick.unwrap().model, "claude-haiku-5-5");
    assert_eq!(look.mode, Some(Mode::Full));
    assert_eq!(child("Free").mode, Some(Mode::Full));
    let mine = child("Mine");
    assert_eq!(mine.mode, Some(Mode::Full));
    assert_eq!(mine.pick.unwrap().effort, None);
    engine.shutdown();
}
