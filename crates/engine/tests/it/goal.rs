//! A conversation's goal (`alpaa_engine::goal`): set by the user or the agent, told after the
//! view, reviewed when a turn ends, relaunched by a logged report until it is met; paused by a
//! stop, by the user's limit; blocked until the user writes; never told a budget.

use crate::common;
use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use alpaa_core::{End, Kind};
use alpaa_engine::EngineEvent;
use alpaa_engine::config::ConnectorKind;
use alpaa_engine::goal::{By, GoalState, Limit};
use common::*;
use futures::FutureExt;
use parking_lot::Mutex;

const WITHIN: Duration = Duration::from_secs(20);

/// A provider whose turns reply "working", and whose reviewer answers the given replies in turn
/// (the last one again once they run out); compactions get a short line.
fn reviewed(replies: &[&'static str]) -> (Arc<Fake>, Arc<Mutex<usize>>) {
    let left: Arc<Mutex<VecDeque<&'static str>>> =
        Arc::new(Mutex::new(replies.iter().copied().collect()));
    let asked = Arc::new(Mutex::new(0usize));
    let counted = Arc::clone(&asked);
    let fake = Fake::compacting(ok("working"), move |c: Call| {
        let review = c
            .ask
            .blocks
            .iter()
            .any(|b| b.text.starts_with("Goal review: this call"));
        let reply = if review {
            *counted.lock() += 1;
            let mut l = left.lock();
            if l.len() > 1 {
                l.pop_front().unwrap()
            } else {
                l.front().copied().unwrap_or("")
            }
        } else {
            "a short summary line"
        };
        async move { End::ok(reply) }.boxed()
    });
    (fake, asked)
}

const CONTINUE: &str =
    r#"{"verdict":"continue","reason":"no test yet","next_step":"write the test"}"#;
const DONE: &str = r#"{"verdict":"done","reason":"the test passes"}"#;
const BLOCKED: &str = r#"{"verdict":"blocked","reason":"needs the API key"}"#;

/// A report of the reviewer logged, starting with `start`.
fn work(e: &EngineEvent, start: &str) -> bool {
    matches!(e, EngineEvent::Logged { roots, .. }
        if roots.iter().any(|r| r.kind == Kind::Work && r.text.starts_with(start)))
}

/// The reports logged among `evs`.
fn reports(evs: &[EngineEvent]) -> Vec<String> {
    evs.iter()
        .filter_map(|e| match e {
            EngineEvent::Logged { roots, .. } => Some(roots),
            _ => None,
        })
        .flatten()
        .filter(|r| r.kind == Kind::Work)
        .map(|r| r.text.clone())
        .collect()
}

fn goal_state(engine: &alpaa_engine::Engine, id: &str) -> Option<GoalState> {
    engine
        .conversations()
        .into_iter()
        .find(|m| m.id == id)
        .and_then(|m| m.goal)
        .map(|g| g.state)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_users_goal_goes_after_the_view_and_its_words_to_the_journal() {
    let dir = tempfile::tempdir().unwrap();
    let (a, _) = reviewed(&[DONE]);
    let (engine, mut rx) = engine(
        dir.path(),
        vec![("a", ConnectorKind::AnthropicApi, a.clone())],
    );
    let meta = engine.create();
    engine.goal(&meta.id, "make the tests pass".into());
    until(&mut rx, WITHIN, idle).await;
    let ask = a.turn_asks().remove(0);
    // The user's words, as typed.
    assert!(turn_text(&ask).ends_with("/goal make the tests pass"));
    // The goal in the turn's state, after the view; never in the system prompt.
    let state = &ask.blocks[ask.blocks.len() - 2].text;
    assert!(
        state.contains("<objective>\nmake the tests pass\n</objective>"),
        "{state}"
    );
    assert!(state.contains("Goal (set by the user)"));
    assert!(!ask.system.contains("make the tests pass"));
    // An API turn whose model takes tools has the goal tool (the user's choice): no plain
    // sentence in its place.
    assert!(!state.contains("Say plainly once every requirement is proven"));
    let specs = ask.tools.as_ref().unwrap().specs();
    assert!(specs.iter().any(|s| s.name == "goal"));
    engine.shutdown();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_reviewer_asks_for_more_until_the_goal_is_met() {
    let dir = tempfile::tempdir().unwrap();
    let (a, asked) = reviewed(&[CONTINUE, DONE]);
    let (engine, mut rx) = engine(
        dir.path(),
        vec![("a", ConnectorKind::AnthropicApi, a.clone())],
    );
    let meta = engine.create();
    engine.goal(&meta.id, "add a test".into());
    // Met: its report logged, and nothing more asked.
    let evs = until(&mut rx, WITHIN, |e| work(e, "[Goal] Met:")).await;
    // Met is logged without a turn: none more was asked.
    let turns = a.turn_asks();
    assert_eq!(turns.len(), 2, "the user's turn, then the relaunch");
    // The relaunch: the reviewer's report, kind work, as the second turn's message.
    assert!(
        turn_text(&turns[1])
            .ends_with("[Goal] Not met yet: no test yet\nNext step: write the test"),
        "{}",
        turn_text(&turns[1])
    );
    assert_eq!(*asked.lock(), 2);
    // The reviewer is the middle model its connector's catalog declares.
    let reviewers: Vec<String> = a
        .asks
        .lock()
        .iter()
        .filter(|k| {
            k.blocks
                .iter()
                .any(|b| b.text.starts_with("Goal review: this call"))
        })
        .map(|k| k.pick.model.clone())
        .collect();
    assert_eq!(reviewers, ["claude-sonnet-5-5", "claude-sonnet-5-5"]);
    // The latest messages, each as the view shows a message and apart: the reviewer tells the
    // user's words and a report from the agent's own (a real reviewer, handed them glued end to
    // end with no kind, once answered as a compactor).
    let latest: Vec<String> = a
        .asks
        .lock()
        .iter()
        .filter_map(|k| {
            k.blocks
                .iter()
                .find(|b| b.text.starts_with("Goal review: the chat's"))
                .map(|b| b.text.clone())
        })
        .collect();
    assert_eq!(
        latest,
        [
            "Goal review: the chat's latest messages, whole:\n\nuser: /goal add a test\n\na1pa: working",
            "Goal review: the chat's latest messages, whole:\n\nwork: [Goal] Not met yet: no test yet\nNext step: write the test\n\na1pa: working",
        ]
    );
    let said = reports(&evs);
    assert_eq!(
        said,
        [
            "[Goal] Not met yet: no test yet\nNext step: write the test",
            "[Goal] Met: the test passes"
        ],
        "one relaunch for one round"
    );
    engine.shutdown();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_blocked_goal_waits_for_the_users_next_message() {
    let dir = tempfile::tempdir().unwrap();
    let (a, asked) = reviewed(&[BLOCKED, DONE]);
    let (engine, mut rx) = engine(
        dir.path(),
        vec![("a", ConnectorKind::AnthropicApi, a.clone())],
    );
    let meta = engine.create();
    engine.goal(&meta.id, "deploy it".into());
    until(&mut rx, WITHIN, |e| {
        work(e, "[Goal] Blocked: needs the API key")
    })
    .await;
    // Blocked is logged without a turn.
    assert_eq!(goal_state(&engine, &meta.id), Some(GoalState::Blocked));
    assert_eq!(
        a.turn_asks().len(),
        1,
        "nothing goes on its own while blocked"
    );
    // The user's message resumes it: the turn, then a review.
    engine.send(&meta.id, "here is the key".into());
    until(&mut rx, WITHIN, |e| {
        matches!(e, EngineEvent::Conversations(list)
            if list.iter().any(|m| m.goal.as_ref().is_some_and(|g| g.state == GoalState::Done)))
    })
    .await;
    assert_eq!(*asked.lock(), 2);
    engine.shutdown();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_stop_pauses_the_goal_and_resume_starts_a_turn() {
    let dir = tempfile::tempdir().unwrap();
    // A turn that waits until it is stopped, then replies.
    let a = Fake::compacting(
        |c: Call| {
            async move {
                if c.n == 1 {
                    c.stop.cancelled().await;
                    return End::failed(alpaa_core::Stop::Lost, "stopped");
                }
                reply(&c.events, "back at it")
            }
            .boxed()
        },
        |_| async { End::ok(DONE) }.boxed(),
    );
    let (engine, mut rx) = engine(
        dir.path(),
        vec![("a", ConnectorKind::AnthropicApi, a.clone())],
    );
    let meta = engine.create();
    engine.goal(&meta.id, "refactor".into());
    until(&mut rx, WITHIN, running).await;
    engine.stop(&meta.id);
    until(&mut rx, WITHIN, idle).await;
    assert_eq!(goal_state(&engine, &meta.id), Some(GoalState::Paused));
    engine.goal(&meta.id, "resume".into());
    until(&mut rx, WITHIN, replied).await;
    let turns = a.turn_asks();
    assert!(turn_text(&turns[1]).ends_with("[Goal] The user resumed the goal."));
    // The goal's words never come back to the draft.
    assert!(engine.conversations()[0].draft.is_empty());
    engine.shutdown();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_users_limit_pauses_the_goal_and_is_never_told_to_the_agent() {
    let dir = tempfile::tempdir().unwrap();
    let (a, _) = reviewed(&[CONTINUE]);
    let (engine, mut rx) = engine(
        dir.path(),
        vec![("a", ConnectorKind::AnthropicApi, a.clone())],
    );
    let meta = engine.create();
    engine.goal(&meta.id, "polish".into());
    engine.goal_limit(
        &meta.id,
        Some(Limit {
            rounds: Some(2),
            minutes: None,
        }),
    );
    until(&mut rx, WITHIN, |e| {
        matches!(e, EngineEvent::Conversations(list)
            if list.iter().any(|m| m.goal.as_ref().is_some_and(|g| g.limited)))
    })
    .await;
    assert_eq!(goal_state(&engine, &meta.id), Some(GoalState::Paused));
    let turns = a.turn_asks();
    assert_eq!(turns.len(), 3, "the user's turn and two rounds");
    for ask in &turns {
        // The skills' block aside: its texts are the skills', the same in every conversation.
        let all: String = ask
            .blocks
            .iter()
            .filter(|b| !b.text.starts_with("Skills:"))
            .map(|b| b.text.as_str())
            .collect();
        for word in ["round", "Round", "limit", "token", "minute"] {
            assert!(!all.contains(word), "{word} told to the agent");
        }
    }
    engine.shutdown();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_reviewer_never_readable_leaves_the_agents_word() {
    let dir = tempfile::tempdir().unwrap();
    let asked = Arc::new(Mutex::new(0usize));
    let counted = Arc::clone(&asked);
    // The agent says it is met, through its tool; the reviewer never answers JSON.
    let a = Fake::compacting(
        |c: Call| {
            async move {
                let tools = c.ask.tools.clone().unwrap();
                tools
                    .call(
                        "goal".into(),
                        serde_json::json!({"status": "complete", "reason": "tests pass"}),
                    )
                    .await;
                reply(&c.events, "done")
            }
            .boxed()
        },
        move |c: Call| {
            let review = c
                .ask
                .blocks
                .iter()
                .any(|b| b.text.starts_with("Goal review: this call"));
            if review {
                *counted.lock() += 1;
            }
            async move { End::ok("I think it is fine.") }.boxed()
        },
    );
    let (engine, mut rx) = engine(
        dir.path(),
        vec![("a", ConnectorKind::AnthropicApi, a.clone())],
    );
    let meta = engine.create();
    engine.goal(&meta.id, "ship".into());
    until(&mut rx, WITHIN, |e| {
        matches!(e, EngineEvent::Conversations(list)
            if list.iter().any(|m| m.goal.as_ref().is_some_and(|g| g.state == GoalState::Done)))
    })
    .await;
    // Five tries of each reviewer (the connector's middle model, then the conversation's), the
    // later ones with the note.
    assert_eq!(*asked.lock(), 10);
    let review = a
        .asks
        .lock()
        .iter()
        .rev()
        .find(|a| {
            a.tools.is_none()
                && a.blocks
                    .iter()
                    .any(|b| b.text.starts_with("Your last reply"))
        })
        .cloned();
    assert!(review.is_some(), "a retry carries the note");
    engine.shutdown();
}

/// A branch keeps its parent's goal; a message of the user stops a review under way, and the
/// turn it starts is reviewed at its end.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_message_of_the_user_comes_before_a_review_and_a_branch_keeps_the_goal() {
    let dir = tempfile::tempdir().unwrap();
    // Told once a review reaches the reviewer: its goal says "checking" a moment before.
    let review_asked = Arc::new(tokio::sync::Notify::new());
    let told = Arc::clone(&review_asked);
    // The reviewer never answers: a review ends only when something takes its place.
    let a = Fake::compacting(ok("working"), move |c: Call| {
        let review = c
            .ask
            .blocks
            .iter()
            .any(|b| b.text.starts_with("Goal review: this call"));
        if review {
            told.notify_one();
        }
        async move {
            if !review {
                return End::ok("a short summary line");
            }
            c.stop.cancelled().await;
            End::failed(alpaa_core::Stop::Lost, "stopped")
        }
        .boxed()
    });
    let (engine, mut rx) = engine(
        dir.path(),
        vec![("a", ConnectorKind::AnthropicApi, a.clone())],
    );
    let meta = engine.create();
    engine.goal(&meta.id, "keep going".into());
    until(&mut rx, WITHIN, |e| {
        matches!(e, EngineEvent::Conversations(list)
            if list.iter().any(|m| m.goal.as_ref().is_some_and(|g| g.checking)))
    })
    .await;
    engine.send(&meta.id, "one more thing".into());
    // The first review gives way to the user's turn (no longer checking), and that turn's end
    // is reviewed anew.
    let checking = |e: &EngineEvent, on: bool| {
        matches!(e, EngineEvent::Conversations(list)
            if list.iter().any(|m| m.goal.as_ref().is_some_and(|g| g.checking == on)))
    };
    until(&mut rx, WITHIN, |e| checking(e, false)).await;
    until(&mut rx, WITHIN, idle).await;
    until(&mut rx, WITHIN, |e| checking(e, true)).await;
    tokio::time::timeout(WITHIN, review_asked.notified())
        .await
        .expect("a review reached the reviewer");
    assert_eq!(
        a.turn_asks().len(),
        2,
        "the user's message went, no relaunch"
    );
    let branch = engine.branch(&meta.id, 0, None).unwrap();
    let kept = engine
        .conversations()
        .into_iter()
        .find(|m| m.id == branch.id)
        .and_then(|m| m.goal);
    assert!(kept.is_some_and(|g| g.text == "keep going" && !g.checking));
    engine.shutdown();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_agent_sets_a_goal_through_its_tool() {
    let dir = tempfile::tempdir().unwrap();
    let a = Fake::compacting(
        |c: Call| {
            async move {
                if c.n == 1 {
                    let tools = c.ask.tools.clone().unwrap();
                    let said = tools
                        .call(
                            "goal".into(),
                            serde_json::json!({"objective": "every test green"}),
                        )
                        .await;
                    assert!(said.text.starts_with("Goal set."));
                }
                reply(&c.events, "on it")
            }
            .boxed()
        },
        |_| async { End::ok(DONE) }.boxed(),
    );
    let (engine, mut rx) = engine(
        dir.path(),
        vec![("a", ConnectorKind::AnthropicApi, a.clone())],
    );
    let meta = engine.create();
    engine.send(&meta.id, "make it a goal: every test green".into());
    until(&mut rx, WITHIN, |e| {
        matches!(e, EngineEvent::Conversations(list)
            if list.iter().any(|m| m.goal.as_ref().is_some_and(|g| g.by == By::Agent)))
    })
    .await;
    let specs = a.turn_asks()[0].tools.as_ref().unwrap().specs();
    assert!(specs.iter().any(|s| s.name == "goal"));
    assert!(a.calls.load(Ordering::SeqCst) >= 1);
    engine.shutdown();
}
