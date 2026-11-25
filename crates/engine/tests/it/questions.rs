//! The agent's questions to the user (`alpaa_engine::questions`): a1pa's `ask` answers at once and
//! leaves the questions with the conversation, whose answers go together as one message of the
//! user's, taken by a turn at work at its next admission; the Auto mode takes the recommended
//! choice at once, and a changed answer says what it replaces; a CLI's own questions hold its
//! call until answered, and a call that ends first leaves them, their answers then going as a
//! message.

use crate::common;
use std::time::Duration;

use alpaa_core::{Answer, Choice, End, Kind, Question, Questions, Stop};
use alpaa_engine::EngineEvent;
use alpaa_engine::config::ConnectorKind;
use alpaa_engine::questions::prompt::ANSWERS;
use common::*;
use futures::FutureExt;
use serde_json::json;

const WITHIN: Duration = Duration::from_secs(20);

/// A turn's script: "Decide" asks two questions (the first blocks) and says what comes next,
/// "Ask me" asks as a CLI's own tool does and says the answer, "Ask and go" asks so and ends its
/// call before any answer; the answers' message is acknowledged, anything else noted.
fn asker() -> std::sync::Arc<Fake> {
    Fake::new(move |c: Call| {
        async move {
            let text = turn_text(&c.ask);
            let tools = c.ask.tools.clone().unwrap();
            if text.ends_with("Decide") {
                assert!(
                    tools.specs().iter().any(|s| s.name == "ask"),
                    "a new conversation's turns take the tool"
                );
                let input = json!({
                    "questions": [
                        {"question": "Publish now?", "blocks": true,
                         "options": [{"label": "Wait"}, {"label": "Publish", "recommended": true}]},
                        {"question": "Remove skin 1?",
                         "options": [{"label": "Remove", "recommended": true}, {"label": "Keep"}]}
                    ],
                    "next": "run the tests"
                });
                let said = tools.call("ask".into(), input).await;
                reply(&c.events, &said.text)
            } else if text.ends_with("Ask me")
                || text.ends_with("Ask and go")
                || text.ends_with("Ask closed")
            {
                let asked = Questions {
                    id: "q1".into(),
                    questions: vec![Question {
                        head: "Tabs".into(),
                        text: "Tabs or spaces?".into(),
                        context: String::new(),
                        choices: vec![choice("Tabs", false), choice("Spaces", true)],
                        multi: false,
                        blocks: true,
                        secret: false,
                        closed: text.ends_with("Ask closed"),
                    }],
                };
                let answers = tools.ask_user(asked);
                if text.ends_with("Ask and go") {
                    drop(answers);
                    return reply(&c.events, "went");
                }
                let words = match answers.await {
                    Some(a) => format!("{a:?}"),
                    None => "nobody".into(),
                };
                reply(&c.events, &format!("answered {words}"))
            } else if text.contains(ANSWERS) {
                reply(&c.events, "got the answers")
            } else {
                reply(&c.events, "noted")
            }
        }
        .boxed()
    })
}

/// A turn's script for answers given while it runs: "Decide and listen" asks the two questions of
/// "Decide", then waits for what the turn is handed and says it; "Decide and work" asks them, then
/// works until `gate` lets it end (or a Stop), taking nothing it is handed; the answers' message
/// is acknowledged, anything else noted.
fn steered(gate: std::sync::Arc<tokio::sync::Semaphore>) -> std::sync::Arc<Fake> {
    Fake::new(move |mut c: Call| {
        let gate = std::sync::Arc::clone(&gate);
        async move {
            let text = turn_text(&c.ask);
            let tools = c.ask.tools.clone().unwrap();
            if text.ends_with("Decide and listen") || text.ends_with("Decide and work") {
                let input = json!({
                    "questions": [
                        {"question": "Publish now?", "blocks": true,
                         "options": [{"label": "Wait"}, {"label": "Publish", "recommended": true}]},
                        {"question": "Remove skin 1?",
                         "options": [{"label": "Remove", "recommended": true}, {"label": "Keep"}]}
                    ]
                });
                tools.call("ask".into(), input).await;
                if text.ends_with("Decide and work") {
                    return tokio::select! {
                        _ = gate.acquire() => reply(&c.events, "worked"),
                        _ = c.stop.cancelled() => End::failed(Stop::Lost, "stopped"),
                    };
                }
                let heard = tokio::time::timeout(WITHIN, c.inbox.recv()).await;
                let heard = heard.ok().flatten().map(|s| s.text).unwrap_or_default();
                reply(&c.events, &format!("heard {heard}"))
            } else if text.contains(ANSWERS) {
                reply(&c.events, "got the answers")
            } else {
                reply(&c.events, "noted")
            }
        }
        .boxed()
    })
}

/// Whether `e` tells the list with conversation `id`'s questions in it.
fn asked(e: &EngineEvent, id: &str) -> bool {
    matches!(e, EngineEvent::Conversations(list)
        if list.iter().any(|m| m.id == id && !m.questions.is_empty()))
}

/// The answers' message for "Publish now?" answered "Wait" and "Remove skin 1?" "Remove".
fn both_answers() -> String {
    format!("{ANSWERS}1. Publish now?\nWait\n\n2. Remove skin 1?\nRemove")
}

fn choice(label: &str, recommended: bool) -> Choice {
    Choice {
        label: label.into(),
        detail: String::new(),
        recommended,
    }
}

fn said(e: &EngineEvent, start: &str) -> bool {
    matches!(e, EngineEvent::Logged { roots, .. }
        if roots.iter().any(|r| r.kind == Kind::Agent && r.text.starts_with(start)))
}

/// The user's messages logged among `evs`.
fn user_messages(evs: &[EngineEvent]) -> Vec<String> {
    evs.iter()
        .filter_map(|e| match e {
            EngineEvent::Logged { roots, .. } => Some(roots),
            _ => None,
        })
        .flatten()
        .filter(|r| r.kind == Kind::User)
        .map(|r| r.text.clone())
        .collect()
}

fn sets(engine: &alpaa_engine::Engine, id: &str) -> Vec<alpaa_engine::questions::Set> {
    engine
        .conversations()
        .into_iter()
        .find(|m| m.id == id)
        .map(|m| m.questions)
        .unwrap_or_default()
}

/// `ask` answers at once with what the agent does meanwhile; the questions wait with the
/// conversation; one answered alone sends nothing, and once none waits, the answers go together
/// as one message of the user's, which opens the next turn and takes the questions away.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_answers_go_together_as_one_message_once_none_waits() {
    let dir = tempfile::tempdir().unwrap();
    let (engine, mut rx) = engine(
        dir.path(),
        vec![("a", ConnectorKind::AnthropicApi, asker())],
    );
    let id = engine.create().id;
    engine.send(&id, "Decide".into());
    let evs = until(&mut rx, WITHIN, |e| said(e, "Asked 2 questions")).await;
    let reply = evs
        .iter()
        .find_map(|e| match e {
            EngineEvent::Logged { roots, .. } => roots.iter().find(|r| r.kind == Kind::Agent),
            _ => None,
        })
        .map(|r| r.text.clone())
        .unwrap();
    assert!(reply.contains("1. \"Publish now?\": waits for the user's answer."));
    assert!(reply.contains("Apply your recommendation (Remove)"));
    let s = sets(&engine, &id);
    assert_eq!(s.len(), 1);
    assert_eq!(alpaa_engine::questions::open(&s), 2);
    assert_eq!(s[0].next.as_deref(), Some("run the tests"));
    // The recommended choice first, as the card shows it.
    assert_eq!(s[0].questions[0].question.choices[0].label, "Publish");
    until(&mut rx, WITHIN, idle).await;
    let n = sets(&engine, &id)[0].n;
    engine.answer_question(&id, n, 0, Answer::Picked(vec![1]));
    assert_eq!(alpaa_engine::questions::open(&sets(&engine, &id)), 1);
    let shown: Vec<u32> = sets(&engine, &id).iter().map(|s| s.n).collect();
    engine.accept_questions(&id, &shown);
    let evs = until(&mut rx, WITHIN, |e| said(e, "got the answers")).await;
    let sent = user_messages(&evs);
    assert_eq!(
        sent,
        [format!(
            "{ANSWERS}1. Publish now?\nWait\n\n2. Remove skin 1?\nRemove"
        )]
    );
    until(&mut rx, WITHIN, idle).await;
    // Sent, they stay as quiet lines ("Change", "Always") until the user writes.
    let s = sets(&engine, &id);
    assert!(
        s[0].questions
            .iter()
            .all(|q| q.answer.as_ref().is_some_and(|t| t.told)),
        "{s:?}"
    );
    // "Always" in a conversation tied to a folder: a rule in its AGENTS.md, taken back by Undo.
    let folder = tempfile::tempdir().unwrap();
    engine.set_folders(&id, vec![folder.path().to_path_buf()]);
    let rule = engine.always(&id, s[0].n, 0).await.unwrap();
    assert_eq!(rule.file(), "AGENTS.md");
    let written = std::fs::read_to_string(folder.path().join("AGENTS.md")).unwrap();
    assert!(
        written.contains("- When asked \"Publish now?\": Wait."),
        "{written}"
    );
    assert!(engine.always_undo(rule).await);
    assert!(!folder.path().join("AGENTS.md").exists());
    engine.send(&id, "Thanks".into());
    until(&mut rx, WITHIN, |e| said(e, "noted")).await;
    assert!(sets(&engine, &id).is_empty(), "the user wrote: they go");
    shut_down(engine).await;
}

/// Answers given while a turn runs steer it: once the set is answered whole (one answer alone
/// sends nothing), the running call takes them at its next admission, as a message sent now,
/// logged where they entered the turn; no turn of their own follows.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn answers_given_during_a_turn_reach_it_at_its_next_admission() {
    let dir = tempfile::tempdir().unwrap();
    let gate = std::sync::Arc::new(tokio::sync::Semaphore::new(0));
    let a = steered(gate);
    let (engine, mut rx) = engine(
        dir.path(),
        vec![("a", ConnectorKind::AnthropicApi, a.clone())],
    );
    let id = engine.create().id;
    engine.send(&id, "Decide and listen".into());
    until(&mut rx, WITHIN, |e| asked(e, &id)).await;
    let n = sets(&engine, &id)[0].n;
    engine.answer_question(&id, n, 0, Answer::Picked(vec![1]));
    engine.answer_question(&id, n, 1, Answer::Picked(vec![0]));
    let evs = until(&mut rx, WITHIN, |e| said(e, "heard")).await;
    // Logged once, whole, before the reply that read it: no message for the first answer alone.
    assert_eq!(user_messages(&evs), [both_answers()]);
    assert!(
        evs.iter()
            .any(|e| said(e, &format!("heard {}", both_answers()))),
        "the running call took them: {evs:#?}"
    );
    until(&mut rx, WITHIN, idle).await;
    assert_eq!(a.calls.load(std::sync::atomic::Ordering::SeqCst), 1);
    let s = sets(&engine, &id);
    assert!(
        s[0].questions
            .iter()
            .all(|q| q.answer.as_ref().is_some_and(|t| t.told)),
        "{s:?}"
    );
    shut_down(engine).await;
}

/// A call that takes no message while it runs (a connector that cannot) leaves the answers given
/// meanwhile to its turn's end, which sends them as before.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_call_that_takes_no_message_leaves_the_answers_to_its_turns_end() {
    let dir = tempfile::tempdir().unwrap();
    let gate = std::sync::Arc::new(tokio::sync::Semaphore::new(0));
    let a = steered(std::sync::Arc::clone(&gate));
    let (engine, mut rx) = engine(
        dir.path(),
        vec![("a", ConnectorKind::AnthropicApi, a.clone())],
    );
    let id = engine.create().id;
    engine.send(&id, "Decide and work".into());
    until(&mut rx, WITHIN, |e| asked(e, &id)).await;
    let n = sets(&engine, &id)[0].n;
    engine.answer_question(&id, n, 0, Answer::Picked(vec![1]));
    engine.answer_question(&id, n, 1, Answer::Picked(vec![0]));
    gate.add_permits(1);
    let evs = until(&mut rx, WITHIN, |e| said(e, "got the answers")).await;
    assert_eq!(user_messages(&evs), [both_answers()]);
    let worked = evs.iter().position(|e| said(e, "worked")).unwrap();
    let sent = evs
        .iter()
        .position(|e| !user_messages(std::slice::from_ref(e)).is_empty())
        .unwrap();
    assert!(worked < sent, "sent once the turn ended");
    assert_eq!(a.calls.load(std::sync::atomic::Ordering::SeqCst), 2);
    shut_down(engine).await;
}

/// A Stop before the running call admits the answers leaves them to the user, as anything no
/// model received: kept with their questions, untold, and nothing put in the draft or the queue.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_stop_before_admission_leaves_the_answers_to_the_user() {
    let dir = tempfile::tempdir().unwrap();
    let gate = std::sync::Arc::new(tokio::sync::Semaphore::new(0));
    let (engine, mut rx) = engine(
        dir.path(),
        vec![("a", ConnectorKind::AnthropicApi, steered(gate))],
    );
    let id = engine.create().id;
    engine.send(&id, "Decide and work".into());
    until(&mut rx, WITHIN, |e| asked(e, &id)).await;
    let shown: Vec<u32> = sets(&engine, &id).iter().map(|s| s.n).collect();
    engine.accept_questions(&id, &shown);
    engine.stop(&id);
    let evs = until(&mut rx, WITHIN, idle).await;
    assert!(user_messages(&evs).is_empty(), "{evs:#?}");
    let m = engine
        .conversations()
        .into_iter()
        .find(|m| m.id == id)
        .unwrap();
    assert!(
        m.questions[0]
            .questions
            .iter()
            .all(|q| q.answer.as_ref().is_some_and(|t| !t.told)),
        "{:?}",
        m.questions
    );
    assert!(m.draft.is_empty() && m.queue.is_empty());
    assert!(m.sending.iter().all(|s| !s.out.text.starts_with(ANSWERS)));
    shut_down(engine).await;
}

/// The Auto mode answers at once with the recommended choice, as the user would; "Change" opens
/// it again, and the new answer goes as the user's message, saying what it replaces; what the
/// user writes then takes the answered questions away.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn auto_takes_the_recommendation_and_a_change_says_what_it_replaces() {
    let dir = tempfile::tempdir().unwrap();
    let (engine, mut rx) = engine(
        dir.path(),
        vec![("a", ConnectorKind::AnthropicApi, asker())],
    );
    let id = engine.create().id;
    engine.set_auto_answers(&id, Some(true));
    engine.send(&id, "Decide".into());
    let evs = until(&mut rx, WITHIN, |e| said(e, "Asked 2 questions")).await;
    assert!(evs.iter().any(|e| said(e, "Asked 2 questions")
        && matches!(e, EngineEvent::Logged { roots, .. }
            if roots.iter().any(|r| r.text.contains("1. \"Publish now?\": the user's answer: Publish.")))));
    until(&mut rx, WITHIN, idle).await;
    let s = sets(&engine, &id);
    assert_eq!(alpaa_engine::questions::open(&s), 0, "both taken");
    assert!(
        s[0].questions
            .iter()
            .all(|q| q.answer.as_ref().unwrap().auto)
    );
    let n = s[0].n;
    engine.change_question(&id, n, 1);
    assert_eq!(alpaa_engine::questions::open(&sets(&engine, &id)), 1);
    engine.answer_question(&id, n, 1, Answer::Picked(vec![1]));
    let evs = until(&mut rx, WITHIN, |e| said(e, "got the answers")).await;
    assert_eq!(
        user_messages(&evs),
        [format!(
            "{ANSWERS}1. Remove skin 1?\nKeep (my answer changes: it was Remove)"
        )]
    );
    shut_down(engine).await;
}

/// A CLI's own question holds its call until the user answers, and the call gets the answer;
/// one whose call ended first stays, and its answer goes as the user's message.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_clis_question_holds_its_call_and_outlives_it() {
    let dir = tempfile::tempdir().unwrap();
    let (engine, mut rx) = engine(
        dir.path(),
        vec![("a", ConnectorKind::AnthropicAccount, asker())],
    );
    let id = engine.create().id;
    engine.send(&id, "Ask me".into());
    // The list that shows the question, told to the interfaces.
    until(&mut rx, WITHIN, |e| {
        matches!(e, EngineEvent::Conversations(list)
            if list.iter().any(|m| m.id == id && !m.questions.is_empty()))
    })
    .await;
    let first = sets(&engine, &id);
    assert!(first[0].cli);
    engine.answer_question(&id, first[0].n, 0, Answer::Own("both".into()));
    until(&mut rx, WITHIN, |e| said(e, "answered [Own(\"both\")]")).await;
    until(&mut rx, WITHIN, idle).await;
    // Told through its call: shown answered until the user writes.
    let s = sets(&engine, &id);
    assert!(s[0].questions[0].answer.as_ref().unwrap().told);
    engine.send(&id, "Ask and go".into());
    let evs = until(&mut rx, WITHIN, |e| said(e, "went")).await;
    assert!(
        user_messages(&evs).iter().all(|m| !m.starts_with(ANSWERS)),
        "nothing told by message for the first"
    );
    until(&mut rx, WITHIN, idle).await;
    let s = sets(&engine, &id);
    assert_eq!(
        s.len(),
        1,
        "the first went with the user's message; the second stays"
    );
    let n = s[0].n;
    engine.answer_question(&id, n, 0, Answer::Picked(vec![1]));
    let evs = until(&mut rx, WITHIN, |e| said(e, "got the answers")).await;
    assert_eq!(
        user_messages(&evs),
        [format!("{ANSWERS}1. Tabs or spaces?\nSpaces")]
    );
    shut_down(engine).await;
}

/// A message the user sends while a CLI's call waits on its question answers it, as their own
/// words: the call goes on with it, and nothing else is sent.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_message_answers_the_question_a_call_waits_on() {
    let dir = tempfile::tempdir().unwrap();
    let (engine, mut rx) = engine(
        dir.path(),
        vec![("a", ConnectorKind::AnthropicAccount, asker())],
    );
    let id = engine.create().id;
    engine.send(&id, "Ask me".into());
    until(&mut rx, WITHIN, |e| {
        matches!(e, EngineEvent::Conversations(list)
            if list.iter().any(|m| m.id == id && !m.questions.is_empty()))
    })
    .await;
    engine.send(&id, "both".into());
    let evs = until(&mut rx, WITHIN, |e| said(e, "answered [Own(\"both\")]")).await;
    assert!(
        user_messages(&evs).iter().all(|m| m != "both"),
        "the message answered the question, it was not sent on its own"
    );
    until(&mut rx, WITHIN, idle).await;
    let queued = engine
        .conversations()
        .into_iter()
        .find(|m| m.id == id)
        .map(|m| m.queue.len());
    assert_eq!(queued, Some(0), "nothing left waiting in the queue");
    shut_down(engine).await;
}

/// Words of the user's own to a CLI's question that takes only its choices do not stay with its
/// call (its connector gives the call none of them): they go as the user's message once the turn
/// ends.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn own_words_a_question_does_not_take_go_as_a_message() {
    let dir = tempfile::tempdir().unwrap();
    let (engine, mut rx) = engine(
        dir.path(),
        vec![("a", ConnectorKind::AnthropicAccount, asker())],
    );
    let id = engine.create().id;
    engine.send(&id, "Ask closed".into());
    until(&mut rx, WITHIN, |e| {
        matches!(e, EngineEvent::Conversations(list)
            if list.iter().any(|m| m.id == id && !m.questions.is_empty()))
    })
    .await;
    let n = sets(&engine, &id)[0].n;
    engine.answer_question(&id, n, 0, Answer::Own("both".into()));
    let evs = until(&mut rx, WITHIN, |e| said(e, "got the answers")).await;
    assert_eq!(
        user_messages(&evs),
        [format!(
            "{ANSWERS}1. Tabs or spaces?\nIn my own words: both"
        )]
    );
    shut_down(engine).await;
}
