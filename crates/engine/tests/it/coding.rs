//! A conversation linked to folders, on an account connector (a CLI's coding agent): what the
//! connector is handed (folders, mode, a cache key), the approvals it asks and their answers,
//! the mode it could not work in.

use crate::common;
use std::sync::Arc;
use std::time::Duration;

use alpaa_core::{Approval, Decision, Mode, Need, Work};
use alpaa_engine::EngineEvent;
use alpaa_engine::config::ConnectorKind;
use common::*;
use futures::FutureExt;

fn approval(id: &str) -> Approval {
    Approval {
        id: id.into(),
        need: Need::Command,
        tool: "Bash".into(),
        what: "echo hi".into(),
        why: Some("Bash needs approval".into()),
        input: serde_json::json!({"command": "echo hi"}),
        covers: Default::default(),
    }
}

/// Asks once, and replies with the user's answer.
fn asking() -> Arc<Fake> {
    Fake::new(|c: Call| {
        async move {
            let tools = c.ask.tools.clone().expect("our tools");
            let decision = tools.approve(approval("p1")).await;
            reply(&c.events, &format!("{decision:?}"))
        }
        .boxed()
    })
}

#[tokio::test]
async fn an_approval_goes_to_the_user_and_the_first_answer_wins() {
    let dir = tempfile::tempdir().unwrap();
    let project = dir.path().join("proj");
    std::fs::create_dir_all(&project).unwrap();
    let fake = asking();
    let (engine, mut rx) = engine(
        dir.path(),
        vec![("acct", ConnectorKind::AnthropicAccount, fake.clone())],
    );
    let meta = engine.create_in(vec![project.clone()]);
    engine.set_mode(&meta.id, Some(Mode::Supervised));
    engine.send(&meta.id, "hi".into());
    let seen = until(&mut rx, Duration::from_secs(20), |e| {
        matches!(e, EngineEvent::Approval { .. })
    })
    .await;
    let Some(EngineEvent::Approval { id, approval }) = seen.last() else {
        unreachable!()
    };
    assert_eq!(id, &meta.id);
    assert_eq!(approval.what, "echo hi");
    engine.answer(&meta.id, "p1", Decision::AllowTurn);
    engine.answer(&meta.id, "p1", Decision::Deny);
    let seen = until(&mut rx, Duration::from_secs(20), replied).await;
    let resolved: Vec<_> = seen
        .iter()
        .filter_map(|e| match e {
            EngineEvent::Approved {
                approval, decision, ..
            } => Some((approval.clone(), *decision)),
            _ => None,
        })
        .collect();
    assert_eq!(
        resolved,
        [("p1".to_string(), Some(Decision::AllowTurn))],
        "resolved once, by the first answer"
    );
    let ask = &fake.turn_asks()[0];
    let tools = ask.tools.clone().unwrap();
    // Told where the files of messages are kept, to read them without asking.
    let kept = alpaa_engine::config::Paths::in_dir(dir.path())
        .data
        .join("files");
    let work = tools.work().expect("a coding conversation's work");
    // a1pa's skills come with it, in a plugin folder its CLI loads.
    let skills = work.skills().expect("a1pa's skills").to_path_buf();
    assert!(skills.join("skills").is_dir(), "{}", skills.display());
    assert_eq!(
        Some(work),
        Work::new(vec![project.clone()], Mode::Supervised).map(|w| w
            .reading(kept)
            .with_skills(skills.clone())
            .of_conversation(meta.id.clone()))
    );
    assert_eq!(tools.conversation(), Some(meta.id.clone()));
    assert!(engine.skills(Some(&meta.id)).reaches);
    // The adversarial review goes as a skill, on by default; the conversation's choice wins
    // over the setting, and back to the setting it follows it.
    assert!(skills.join("skills/adversarial-review/SKILL.md").is_file());
    let review = |engine: &alpaa_engine::Engine| {
        engine
            .skills(Some(&meta.id))
            .list
            .iter()
            .find(|s| s.name == "adversarial-review")
            .map(|s| s.state)
    };
    use alpaa_engine::skills::State;
    engine.set_review(&meta.id, Some(false));
    assert_eq!(review(&engine), Some(State::Absent));
    engine.apply_setting(alpaa_engine::setting_list::Change::Review(false));
    engine.set_review(&meta.id, Some(true));
    assert_eq!(review(&engine), Some(State::Present), "its own choice");
    engine.set_review(&meta.id, None);
    assert_eq!(review(&engine), Some(State::Absent), "the setting's");
    assert!(
        !engine.skills(None).reaches,
        "a conversation with no folder"
    );
    let state = &ask.blocks[ask.blocks.len() - 2].text;
    assert!(state.starts_with("Now: "), "{state}");
    assert!(
        state.contains(&format!("Folders: {}", project.display())),
        "{state}"
    );
    assert!(state.contains("Mode: supervised"), "{state}");
}

#[tokio::test]
async fn a_request_taken_back_resolves_with_no_answer() {
    let dir = tempfile::tempdir().unwrap();
    let project = dir.path().join("proj");
    std::fs::create_dir_all(&project).unwrap();
    let fake = Fake::new(|c: Call| {
        async move {
            let tools = c.ask.tools.clone().expect("our tools");
            // Asked, then taken back before any answer.
            drop(tools.approve(approval("p2")));
            reply(&c.events, "done")
        }
        .boxed()
    });
    let (engine, mut rx) = engine(
        dir.path(),
        vec![("acct", ConnectorKind::ChatgptAccount, fake)],
    );
    let meta = engine.create_in(vec![project]);
    engine.send(&meta.id, "hi".into());
    let seen = until(&mut rx, Duration::from_secs(20), replied).await;
    assert!(seen.iter().any(|e| matches!(
        e,
        EngineEvent::Approved { approval, decision: None, .. } if approval == "p2"
    )));
}

/// A message the user sends while a card waits answers it: the request is declined for it, the
/// message reaches the same call (in its inbox before the decision), and it goes at once,
/// never behind the card in the queue.
#[tokio::test]
async fn a_message_sent_while_a_card_waits_answers_it() {
    let dir = tempfile::tempdir().unwrap();
    let project = dir.path().join("proj");
    std::fs::create_dir_all(&project).unwrap();
    let fake = Fake::new(|mut c: Call| {
        async move {
            let tools = c.ask.tools.clone().expect("our tools");
            let decision = tools.approve(approval("p1")).await;
            let said = c.inbox.try_recv().map(|s| s.text).unwrap_or_default();
            reply(&c.events, &format!("{decision:?}: {said}"))
        }
        .boxed()
    });
    let (engine, mut rx) = engine(
        dir.path(),
        vec![("acct", ConnectorKind::AnthropicAccount, fake.clone())],
    );
    let meta = engine.create_in(vec![project]);
    engine.set_mode(&meta.id, Some(Mode::Supervised));
    engine.send(&meta.id, "clean the build".into());
    until(&mut rx, Duration::from_secs(20), |e| {
        matches!(e, EngineEvent::Approval { .. })
    })
    .await;
    answer_with(&engine, &meta.id, "keep the logs");
    let seen = until(&mut rx, Duration::from_secs(20), replied).await;
    assert!(seen.iter().any(|e| matches!(
        e,
        EngineEvent::Approved { approval, decision: Some(Decision::Answered), .. } if approval == "p1"
    )));
    let replies: Vec<&str> = seen
        .iter()
        .filter_map(|e| match e {
            EngineEvent::Logged { roots, .. } => {
                roots.iter().find(|r| r.kind == alpaa_core::Kind::Agent)
            }
            _ => None,
        })
        .map(|r| r.text.as_str())
        .collect();
    assert_eq!(replies, ["Answered: keep the logs"], "in the same call");
    assert_eq!(fake.turn_asks().len(), 1);
    assert!(engine.conversations().iter().all(|m| m.queue.is_empty()));
}

/// The user's words as the answer of card `p1` (`Going::Answer`), as an interface sends them
/// once the card takes a message.
fn answer_with(engine: &alpaa_engine::Engine, id: &str, text: &str) {
    engine.send_to_models(
        id,
        alpaa_engine::conversations::Out::text(text.into()),
        Vec::new(),
        alpaa_engine::Going::Answer(vec!["p1".into()]),
    );
}

/// A message that names no card (the user typed through its coming: AGENTS.md §3, "Focus";
/// or it came from an outbox, a queue) waits in the queue, and the card keeps waiting.
#[tokio::test]
async fn a_message_that_names_no_card_leaves_it_waiting() {
    let dir = tempfile::tempdir().unwrap();
    let project = dir.path().join("proj");
    std::fs::create_dir_all(&project).unwrap();
    let fake = Fake::new(|c: Call| {
        async move {
            let tools = c.ask.tools.clone().expect("our tools");
            let decision = tools.approve(approval("p1")).await;
            reply(&c.events, &format!("{decision:?}"))
        }
        .boxed()
    });
    let (engine, mut rx) = engine(
        dir.path(),
        vec![("acct", ConnectorKind::AnthropicAccount, fake.clone())],
    );
    let meta = engine.create_in(vec![project]);
    engine.set_mode(&meta.id, Some(Mode::Supervised));
    engine.send(&meta.id, "clean the build".into());
    until(&mut rx, Duration::from_secs(20), |e| {
        matches!(e, EngineEvent::Approval { .. })
    })
    .await;
    engine.send(&meta.id, "and the docs".into());
    let queued = |engine: &alpaa_engine::Engine| {
        engine
            .conversations()
            .iter()
            .any(|m| m.id == meta.id && m.queue.iter().any(|q| q.text == "and the docs"))
    };
    assert!(queued(&engine), "it waits in the queue");
    engine.answer(&meta.id, "p1", Decision::Allow);
    let seen = until(&mut rx, Duration::from_secs(20), replied).await;
    assert!(seen.iter().any(|e| matches!(
        e,
        EngineEvent::Approved { approval, decision: Some(Decision::Allow), .. } if approval == "p1"
    )));
}

/// A call that takes no message while it works still has its card answered by the user's
/// message: the call goes on, and the message reaches the next one.
#[tokio::test]
async fn a_message_answers_the_cards_of_a_call_that_takes_none() {
    let dir = tempfile::tempdir().unwrap();
    let project = dir.path().join("proj");
    std::fs::create_dir_all(&project).unwrap();
    let fake = Fake::new(|c: Call| {
        async move {
            c.inbox.close();
            let tools = c.ask.tools.clone().expect("our tools");
            if c.ask
                .blocks
                .iter()
                .any(|b| b.text.contains("keep the logs"))
            {
                return reply(&c.events, "next");
            }
            let decision = tools.approve(approval("p1")).await;
            reply(&c.events, &format!("{decision:?}"))
        }
        .boxed()
    });
    let (engine, mut rx) = engine(
        dir.path(),
        vec![("acct", ConnectorKind::AnthropicAccount, fake.clone())],
    );
    let meta = engine.create_in(vec![project]);
    engine.set_mode(&meta.id, Some(Mode::Supervised));
    engine.send(&meta.id, "clean the build".into());
    until(&mut rx, Duration::from_secs(20), |e| {
        matches!(e, EngineEvent::Approval { .. })
    })
    .await;
    answer_with(&engine, &meta.id, "keep the logs");
    let seen = until(&mut rx, Duration::from_secs(20), |e| {
        matches!(e, EngineEvent::Logged { roots, .. }
            if roots.iter().any(|r| r.kind == alpaa_core::Kind::Agent && r.text == "next"))
    })
    .await;
    assert!(seen.iter().any(|e| matches!(
        e,
        EngineEvent::Approved { approval, decision: Some(Decision::Answered), .. } if approval == "p1"
    )));
}

#[tokio::test]
async fn a_mode_the_cli_could_not_take_switches_the_conversation() {
    let dir = tempfile::tempdir().unwrap();
    let project = dir.path().join("proj");
    std::fs::create_dir_all(&project).unwrap();
    let fake = Fake::new(|c: Call| {
        async move {
            let tools = c.ask.tools.clone().expect("our tools");
            assert_eq!(
                tools.work().map(|w| w.mode),
                Some(Mode::Full),
                "the default"
            );
            tools.ran_in(Mode::Auto);
            reply(&c.events, "done")
        }
        .boxed()
    });
    let (engine, mut rx) = engine(
        dir.path(),
        vec![("acct", ConnectorKind::AnthropicAccount, fake)],
    );
    let meta = engine.create_in(vec![project]);
    engine.send(&meta.id, "hi".into());
    let seen = until(&mut rx, Duration::from_secs(20), replied).await;
    assert!(seen.iter().any(|e| matches!(
        e,
        EngineEvent::RanIn { id, mode: Mode::Auto } if *id == meta.id
    )));
    let now = engine.conversations();
    let m = now.iter().find(|m| m.id == meta.id).unwrap();
    assert_eq!(m.mode, Some(Mode::Auto), "kept for the next turns");
}

/// An agent with no Auto mode runs a conversation in Auto as Edits: the agent, the model told
/// and the conversation all say Edits.
#[tokio::test]
async fn a_mode_the_agent_does_not_offer_becomes_the_nearest_it_does() {
    let dir = tempfile::tempdir().unwrap();
    let project = dir.path().join("proj");
    std::fs::create_dir_all(&project).unwrap();
    let fake = Fake::new(|c: Call| {
        async move {
            let tools = c.ask.tools.clone().expect("our tools");
            assert_eq!(tools.work().map(|w| w.mode), Some(Mode::Edits));
            // An agent of the user's own does not load a1pa's skills: none read for it.
            assert_eq!(tools.work().and_then(|w| w.skills().map(|_| ())), None);
            let told: String = c.ask.blocks.iter().map(|b| b.text.as_str()).collect();
            assert!(told.contains("Mode: edits accepted"), "{told}");
            reply(&c.events, "done")
        }
        .boxed()
    });
    fake.no_auto
        .store(true, std::sync::atomic::Ordering::SeqCst);
    let (engine, mut rx) = engine(dir.path(), vec![("agent", ConnectorKind::Agent, fake)]);
    let meta = engine.create_in(vec![project]);
    engine.set_mode(&meta.id, Some(Mode::Auto));
    engine.send(&meta.id, "hi".into());
    let seen = until(&mut rx, Duration::from_secs(20), replied).await;
    assert!(seen.iter().any(|e| matches!(
        e,
        EngineEvent::RanIn { id, mode: Mode::Edits } if *id == meta.id
    )));
    assert!(
        engine.skills(Some(&meta.id)).reaches,
        "its agent reads them in each turn's block, and loads one by the local MCP server"
    );
}

#[tokio::test]
async fn a_chat_or_an_api_connector_has_no_work() {
    let dir = tempfile::tempdir().unwrap();
    let project = dir.path().join("proj");
    std::fs::create_dir_all(&project).unwrap();
    let account = Fake::new(ok("a"));
    let api = Fake::new(ok("b"));
    let (engine, mut rx) = engine(
        dir.path(),
        vec![
            ("acct", ConnectorKind::AnthropicAccount, account.clone()),
            ("api", ConnectorKind::AnthropicApi, api.clone()),
        ],
    );
    // The front ends offer modes on the coding agent's connector only.
    let views = engine.connectors();
    let modes = |id: &str| {
        views
            .iter()
            .find(|v| v.config.id == id)
            .unwrap()
            .modes
            .clone()
    };
    assert_eq!(modes("acct"), Mode::ALL);
    assert_eq!(modes("api"), []);
    // No folder: a chat, with the conversation's key all the same.
    let chat = engine.create();
    engine.send(&chat.id, "hi".into());
    until(&mut rx, Duration::from_secs(20), replied).await;
    let tools = account.turn_asks()[0].tools.clone().unwrap();
    assert_eq!(tools.work(), None);
    assert_eq!(tools.conversation(), Some(chat.id.clone()));
    // An API connector: our tools only, in folders or not.
    let coding = engine.create_in(vec![project]);
    engine.set_pick(&coding.id, pick("api", "m"));
    engine.send(&coding.id, "hi".into());
    until(&mut rx, Duration::from_secs(20), replied).await;
    let tools = api.turn_asks()[0].tools.clone().unwrap();
    assert_eq!(tools.work(), None);
    assert_eq!(tools.conversation(), None);
}

#[tokio::test]
async fn a_branch_keeps_the_mode_and_the_cache_key_of_its_root() {
    let dir = tempfile::tempdir().unwrap();
    let project = dir.path().join("proj");
    std::fs::create_dir_all(&project).unwrap();
    let fake = Fake::new(ok("a"));
    let (engine, mut rx) = engine(
        dir.path(),
        vec![("acct", ConnectorKind::AnthropicAccount, fake.clone())],
    );
    let meta = engine.create_in(vec![project]);
    engine.set_mode(&meta.id, Some(Mode::Edits));
    engine.send(&meta.id, "one".into());
    until(&mut rx, Duration::from_secs(20), replied).await;
    let branch = engine.branch(&meta.id, 1, Some("two".into())).unwrap();
    assert_eq!(branch.mode, Some(Mode::Edits));
    until(&mut rx, Duration::from_secs(20), replied).await;
    let asks = fake.turn_asks();
    let tools = asks.last().unwrap().tools.clone().unwrap();
    assert_eq!(
        tools.conversation(),
        Some(meta.id.clone()),
        "its root's key"
    );
    assert_eq!(tools.work().map(|w| w.mode), Some(Mode::Edits));
}

#[tokio::test]
async fn the_default_mode_comes_from_the_settings() {
    let dir = tempfile::tempdir().unwrap();
    let project = dir.path().join("proj");
    std::fs::create_dir_all(&project).unwrap();
    let fake = Fake::new(ok("a"));
    let (engine, mut rx) = engine(
        dir.path(),
        vec![("acct", ConnectorKind::AnthropicAccount, fake.clone())],
    );
    engine.set_config(|c| c.default_mode = Mode::Auto);
    let meta = engine.create_in(vec![project]);
    assert_eq!(meta.mode, None, "nothing written for the default");
    engine.send(&meta.id, "hi".into());
    until(&mut rx, Duration::from_secs(20), replied).await;
    let tools = fake.turn_asks()[0].tools.clone().unwrap();
    assert_eq!(tools.work().map(|w| w.mode), Some(Mode::Auto));
}

#[tokio::test]
async fn a_mode_the_user_picked_during_the_call_stands() {
    let dir = tempfile::tempdir().unwrap();
    let project = dir.path().join("proj");
    std::fs::create_dir_all(&project).unwrap();
    let go = Arc::new(tokio::sync::Notify::new());
    let began = Arc::new(tokio::sync::Notify::new());
    let (wait, tell) = (go.clone(), began.clone());
    let fake = Fake::new(move |c: Call| {
        let (wait, tell) = (wait.clone(), tell.clone());
        async move {
            let tools = c.ask.tools.clone().expect("our tools");
            tell.notify_one();
            wait.notified().await;
            // Full could not be had, but the user chose Supervised meanwhile.
            tools.ran_in(Mode::Auto);
            reply(&c.events, "done")
        }
        .boxed()
    });
    let (engine, mut rx) = engine(
        dir.path(),
        vec![("acct", ConnectorKind::AnthropicAccount, fake)],
    );
    let meta = engine.create_in(vec![project]);
    engine.send(&meta.id, "hi".into());
    tokio::time::timeout(Duration::from_secs(20), began.notified())
        .await
        .expect("the turn asked the provider");
    engine.set_mode(&meta.id, Some(Mode::Supervised));
    go.notify_one();
    let seen = until(&mut rx, Duration::from_secs(20), replied).await;
    assert!(
        !seen.iter().any(|e| matches!(e, EngineEvent::RanIn { .. })),
        "nothing to say"
    );
    let now = engine.conversations();
    let m = now.iter().find(|m| m.id == meta.id).unwrap();
    assert_eq!(m.mode, Some(Mode::Supervised));
}
