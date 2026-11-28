//! A message sent to several models: the conversation answers it on its own model, each other
//! model anew on a branch cut right after it, so the versions show on the reply.

use std::sync::Arc;
use std::time::Duration;

use alpaa_core::{End, Kind, Stop};
use alpaa_engine::EngineEvent;
use alpaa_engine::config::ConnectorKind;
use alpaa_engine::conversations::Out;
use futures::FutureExt;
use tokio::sync::Notify;

use crate::common::*;

/// Answers with its name and the last line of the turn's messages; the first call waits for
/// `gate` when one is given.
fn answering(
    name: &'static str,
    gate: Option<Arc<tokio::sync::Notify>>,
) -> impl Fn(Call) -> futures::future::BoxFuture<'static, End> + Send + Sync {
    move |c: Call| {
        let gate = gate.clone();
        let said = format!("{name}: {}", turn_text(&c.ask).lines().last().unwrap_or(""));
        async move {
            if let Some(gate) = gate.filter(|_| c.n == 1) {
                tokio::select! {
                    biased;
                    _ = c.stop.cancelled() => return End::failed(Stop::Lost, "stopped"),
                    _ = gate.notified() => {}
                }
            }
            reply(&c.events, &said)
        }
        .boxed()
    }
}

fn logged(evs: &[EngineEvent], id: &str) -> Vec<String> {
    evs.iter()
        .filter_map(|e| match e {
            EngineEvent::Logged { id: of, roots } if of == id => Some(roots),
            _ => None,
        })
        .flatten()
        .filter(|r| r.kind == Kind::Agent)
        .map(|r| r.text.clone())
        .collect()
}

/// Events until `n` conversations have ended a turn.
async fn until_idle_in(
    rx: &mut tokio::sync::mpsc::UnboundedReceiver<EngineEvent>,
    n: usize,
) -> Vec<EngineEvent> {
    let mut evs = Vec::new();
    let mut ended = std::collections::HashSet::new();
    while ended.len() < n {
        let more = until(rx, Duration::from_secs(20), idle).await;
        if let Some(EngineEvent::Turn { id, .. }) = more.last() {
            ended.insert(id.clone());
        }
        evs.extend(more);
    }
    evs
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn each_other_model_answers_anew_on_a_branch_cut_after_the_message() {
    let dir = tempfile::tempdir().unwrap();
    let (engine, mut rx) = engine(
        dir.path(),
        vec![
            (
                "a",
                ConnectorKind::AnthropicApi,
                Fake::new(answering("a", None)),
            ),
            (
                "b",
                ConnectorKind::AnthropicApi,
                Fake::new(answering("b", None)),
            ),
            (
                "c",
                ConnectorKind::AnthropicApi,
                Fake::new(answering("c", None)),
            ),
        ],
    );
    let meta = engine.create();
    engine.send(&meta.id, "first".into());
    until(&mut rx, Duration::from_secs(20), idle).await;
    // The conversation's own model among the others goes once.
    engine.send_to_models(
        &meta.id,
        Out::text("second".into()),
        vec![
            pick("b", "m"),
            pick("a", "m"),
            pick("c", "m"),
            pick("b", "m"),
        ],
        alpaa_engine::Going::Send,
    );
    let evs = until_idle_in(&mut rx, 3).await;
    let list = engine.conversations();
    let branches: Vec<_> = list
        .iter()
        .filter(|m| m.parent.as_ref().is_some_and(|p| p.id == meta.id))
        .collect();
    assert_eq!(branches.len(), 2);
    for b in &branches {
        // Cut after the message: its answer is a version of the conversation's.
        assert_eq!(b.parent.as_ref().unwrap().at, 3);
        let on = &b.pick.as_ref().unwrap().connector;
        assert_eq!(logged(&evs, &b.id), vec![format!("{on}: second")]);
        // Where its model changed, said in its thread, before its answer.
        assert_eq!(b.marks.len(), 1);
        assert_eq!((b.marks[0].at, b.marks[0].from.0.as_str()), (3, "a"));
        assert_eq!(&b.marks[0].to.0, on);
        assert!(b.marks[0].asks_again());
    }
    let mut on: Vec<&str> = branches
        .iter()
        .map(|b| b.pick.as_ref().unwrap().connector.as_str())
        .collect();
    on.sort();
    assert_eq!(on, ["b", "c"]);
    assert_eq!(logged(&evs, &meta.id), vec!["a: second"]);
    let kept = list.iter().find(|m| m.id == meta.id).unwrap();
    assert_eq!(kept.pick.as_ref().unwrap().connector, "a");
    assert!(kept.marks.is_empty());
    engine.shutdown();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn trashing_the_original_lets_the_other_model_finish_on_its_branch() {
    for redo in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let entered = Arc::new(Notify::new());
        let finish = Arc::new(Notify::new());
        let b = Fake::new({
            let entered = Arc::clone(&entered);
            let answer = answering("b", Some(Arc::clone(&finish)));
            move |call| {
                entered.notify_one();
                answer(call)
            }
        });
        let (engine, mut rx) = engine(
            dir.path(),
            vec![
                (
                    "a",
                    ConnectorKind::AnthropicApi,
                    Fake::new(answering("a", None)),
                ),
                ("b", ConnectorKind::AnthropicApi, b),
            ],
        );
        let original = engine.create().id;
        let with = redo.then(|| {
            assert!(engine.trash(&original));
            let with = engine.trashed_with(&original);
            engine.restore(&original);
            with
        });
        engine.send_to_models(
            &original,
            Out::text("question".into()),
            vec![pick("b", "m")],
            alpaa_engine::Going::Send,
        );
        tokio::time::timeout(Duration::from_secs(20), entered.notified())
            .await
            .expect("the branch's model did not receive the question");
        let branch = engine
            .conversations()
            .into_iter()
            .find(|m| m.parent.as_ref().is_some_and(|p| p.id == original))
            .expect("the other model answers on a branch")
            .id;
        if let Some(with) = &with {
            assert!(engine.trash_again(&original, with));
        } else {
            assert!(engine.trash(&original));
        }
        assert!(!engine.trash(&original));
        assert!(!engine.trash_again(&original, &[]));
        let list = engine.conversations();
        assert!(list.iter().any(|m| m.id == original && m.trashed.is_some()));
        assert!(list.iter().any(|m| m.id == branch && m.trashed.is_none()));
        finish.notify_one();
        let evs = until(&mut rx, Duration::from_secs(20), |e| {
            matches!(e, EngineEvent::Turn { id, .. } if id == &branch) && idle(e)
        })
        .await;
        assert_eq!(logged(&evs, &branch), ["b: question"]);

        engine.load(&branch, 0, 2);
        let page = until(
            &mut rx,
            Duration::from_secs(20),
            |e| matches!(e, EngineEvent::Messages { id, .. } if id == &branch),
        )
        .await;
        let Some(EngineEvent::Messages { roots, .. }) = page.last() else {
            unreachable!("the branch's page matched")
        };
        let history: Vec<_> = roots.iter().map(|r| (r.kind, r.text.as_str())).collect();
        assert_eq!(
            history,
            [(Kind::User, "question"), (Kind::Agent, "b: question")]
        );
        engine.restore(&original);
        assert!(
            engine
                .conversations()
                .iter()
                .any(|m| m.id == original && m.trashed.is_none())
        );
        engine.shutdown();
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_message_queued_during_a_turn_branches_where_it_lands_and_a_stop_stops_its_branches() {
    let dir = tempfile::tempdir().unwrap();
    let gate = Arc::new(tokio::sync::Notify::new());
    let b_gate = Arc::new(tokio::sync::Notify::new());
    let b = Fake::new(answering("b", Some(b_gate.clone())));
    let (engine, mut rx) = engine(
        dir.path(),
        vec![
            (
                "a",
                ConnectorKind::AnthropicApi,
                Fake::new(answering("a", Some(gate.clone()))),
            ),
            ("b", ConnectorKind::AnthropicApi, b.clone()),
        ],
    );
    let meta = engine.create();
    engine.send(&meta.id, "first".into());
    until(&mut rx, Duration::from_secs(20), running).await;
    // Queued behind the turn at work: its branch is cut once that turn has ended.
    engine.send_to_models(
        &meta.id,
        Out::text("second".into()),
        vec![pick("b", "m")],
        alpaa_engine::Going::Send,
    );
    assert!(engine.conversations().iter().all(|m| m.parent.is_none()));
    gate.notify_one();
    // Until the other model's answer has begun (its call waits at its gate): sounded, at most
    // 20 s.
    let started = tokio::time::Instant::now();
    while b.calls.load(std::sync::atomic::Ordering::SeqCst) == 0 {
        assert!(
            started.elapsed() < Duration::from_secs(20),
            "no answer began"
        );
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    let branch = engine
        .conversations()
        .into_iter()
        .find(|m| m.parent.is_some())
        .unwrap();
    assert_eq!(branch.parent.as_ref().unwrap().at, 3);
    assert_eq!(branch.pick.as_ref().unwrap().connector, "b");
    // One stop of the conversation stops its other model's answer too.
    engine.stop(&meta.id);
    until(
        &mut rx,
        Duration::from_secs(20),
        |e| matches!(e, EngineEvent::Turn { id, state: alpaa_engine::TurnState::Idle, .. } if *id == branch.id),
    )
    .await;
    engine.shutdown();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_queued_message_taken_back_goes_to_no_other_model() {
    let dir = tempfile::tempdir().unwrap();
    let gate = Arc::new(tokio::sync::Notify::new());
    let (engine, mut rx) = engine(
        dir.path(),
        vec![
            (
                "a",
                ConnectorKind::AnthropicApi,
                Fake::new(answering("a", Some(gate.clone()))),
            ),
            (
                "b",
                ConnectorKind::AnthropicApi,
                Fake::new(answering("b", None)),
            ),
        ],
    );
    let meta = engine.create();
    engine.send(&meta.id, "first".into());
    until(&mut rx, Duration::from_secs(20), running).await;
    // An identical message without other models queued first: the one that has them is not
    // mistaken for it.
    engine.send(&meta.id, "second".into());
    engine.send_to_models(
        &meta.id,
        Out::text("second".into()),
        vec![pick("b", "m")],
        alpaa_engine::Going::Send,
    );
    let queue = engine
        .conversations()
        .into_iter()
        .find(|m| m.id == meta.id)
        .unwrap()
        .queue;
    assert_eq!(queue.len(), 2);
    assert!(engine.unqueue(&meta.id, queue[1].id).is_some());
    gate.notify_one();
    until(&mut rx, Duration::from_secs(20), idle).await;
    until(&mut rx, Duration::from_secs(20), idle).await;
    assert!(engine.conversations().iter().all(|m| m.parent.is_none()));
    engine.shutdown();
}
