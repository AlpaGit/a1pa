//! Work lists (`alpaa_engine::worklists`): a list that runs gets a chat for each free item, two at
//! a time, in rank and after what each waits for; an item marked done is reviewed by a fresh
//! reviewer, then verified (at once when the review found nothing, after its holder's answer
//! otherwise); the items' reports wait quietly in the coordinator's journal; a question an item's
//! agent asks is a card in the coordinator, whose answer goes back to that agent; a list that ran
//! goes on after a restart.

use crate::common;
use std::time::{Duration, Instant};

use alpaa_core::{Answer, Kind};
use alpaa_engine::config::ConnectorKind;
use alpaa_engine::worklists::{NewItem, State};
use alpaa_engine::{Engine, EngineEvent};
use common::*;
use futures::FutureExt;
use serde_json::json;

const WITHIN: Duration = Duration::from_secs(20);
/// The mail's quiet, as the other tests of this binary set it: what must arrive is delivered here.
const QUIET: Duration = Duration::from_secs(3_600);

/// Every block of a call's input, joined: what the agent read.
fn all_text(ask: &alpaa_core::Ask) -> String {
    ask.blocks
        .iter()
        .map(|b| b.text.as_str())
        .collect::<Vec<_>>()
        .join("\n")
}

/// The number of the item an executor works on: as its turn's state says it after the view
/// ("you hold item 3,"), else as its task names it ("Item 3 of work list").
fn item_of(text: &str) -> Option<u64> {
    let number = |at: usize, head: &str| {
        text[at + head.len()..]
            .split(|c: char| !c.is_ascii_digit())
            .next()?
            .parse()
            .ok()
    };
    if let Some(at) = text.find("you hold item ") {
        return number(at, "you hold item ");
    }
    let at = text.find("Item ")?;
    number(at, "Item ")
}

/// An item's agent: it edits a file, notes it, and marks its item done; item 3 asks the user
/// first. A reviewer finds a missing test in item 1's work and nothing in the others'.
fn agents() -> std::sync::Arc<Fake> {
    Fake::new(move |c: Call| {
        async move {
            let text = all_text(&c.ask);
            let turn = turn_text(&c.ask);
            let tools = c.ask.tools.clone().unwrap();
            let log = |kind, text: &str| {
                let _ = c.events.send(alpaa_core::Event::Entry {
                    kind,
                    text: text.to_string(),
                });
            };
            if turn.contains("Review, adversarially") {
                return match turn.contains("Item 1 of work list") {
                    true => reply(&c.events, "1. A test is missing."),
                    false => reply(&c.events, "No findings."),
                };
            }
            if turn.contains("reviewed the work of your last turn") {
                log(Kind::Tool, r#"Edit {"file_path":"t.rs","old_string":"a","new_string":"b"}"#);
                log(Kind::Echo, "The file t.rs has been updated.");
                return reply(&c.events, "Added the test.");
            }
            if turn.contains("Answers to your questions") {
                return reply(&c.events, "Thanks.");
            }
            let holds = text.contains("You hold this item") || text.contains("you hold item ");
            let Some(n) = item_of(&text).filter(|_| holds) else {
                return reply(&c.events, "noted");
            };
            if n == 3 {
                let asked = tools
                    .call(
                        "ask_user".into(),
                        json!({ "question": "Keep the old name?", "options": [{"label": "Yes", "recommended": true}, {"label": "No"}] }),
                    )
                    .await;
                assert!(asked.text.contains("not answered yet"), "{}", asked.text);
            }
            log(
                Kind::Tool,
                &format!(r#"Edit {{"file_path":"src/{n}.rs","old_string":"a","new_string":"b"}}"#),
            );
            log(Kind::Echo, &format!("The file src/{n}.rs has been updated."));
            let note = tools
                .call(
                    "update_item".into(),
                    json!({ "item": n, "state": "done", "note": "Done, tests pass." }),
                )
                .await;
            assert!(note.text.contains("marked done"), "{}", note.text);
            reply(&c.events, &format!("Did item {n}."))
        }
        .boxed()
    })
}

/// Waits until list `list` holds as `done` says, delivering the mail its items' chats wait for.
async fn until_list(
    engine: &Engine,
    list: &str,
    done: impl Fn(&alpaa_engine::worklists::List) -> bool,
) {
    let end = Instant::now() + WITHIN;
    loop {
        let lists = engine.worklists();
        let l = lists.iter().find(|l| l.id == list).expect("the list");
        if done(l) {
            return;
        }
        // A review's findings wait in their item's chat: delivered (the quiet is long here).
        for m in engine.conversations() {
            if m.mail
                .iter()
                .any(|x| x.at.is_none() && x.text.contains("reviewed the work"))
            {
                alpaa_engine::subchats::tests_deliver(engine, &m.id);
            }
        }
        assert!(Instant::now() < end, "the list as asked: {l:#?}");
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
}

fn add(engine: &Engine, list: &str, title: &str, after: &[u32]) -> u32 {
    engine
        .worklist_add(
            list,
            NewItem {
                title: title.into(),
                what: format!("{title} the input."),
                done_when: "Its tests pass.".into(),
                after: after.to_vec(),
            },
        )
        .expect("added")
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_list_is_worked_two_at_a_time_and_each_item_reviewed() {
    alpaa_engine::subchats::tests_quiet(QUIET);
    let dir = tempfile::tempdir().unwrap();
    let work = tempfile::tempdir().unwrap();
    let fake = agents();
    let (engine, mut rx) = engine(
        dir.path(),
        vec![("a", ConnectorKind::AnthropicApi, fake.clone())],
    );
    let coordinator = engine.create_in(vec![work.path().to_path_buf()]);
    let list = engine.worklist_new(Some(work.path().to_path_buf()), "Parser".into());
    let one = add(&engine, &list, "Read", &[]);
    let two = add(&engine, &list, "Write", &[one]);
    let three = add(&engine, &list, "Docs", &[]);
    engine.worklist_run(&list, true, Some(coordinator.id.clone()));

    // Item 3 asks the user: its card waits in the coordinator.
    let end = Instant::now() + WITHIN;
    let n = loop {
        let m = engine
            .conversations()
            .into_iter()
            .find(|m| m.id == coordinator.id)
            .unwrap();
        if let Some(s) = m.questions.iter().find(|s| s.from.is_some()) {
            assert_eq!(s.questions[0].question.head, "Docs");
            break s.n;
        }
        assert!(Instant::now() < end, "the card of item {three}'s question");
        tokio::time::sleep(Duration::from_millis(5)).await;
    };
    until_list(&engine, &list, |l| {
        l.items.iter().all(|i| i.state == State::Verified)
    })
    .await;
    // Never more than two at work at once, and item 2 only once item 1 was done.
    while let Ok(ev) = rx.try_recv() {
        if let EngineEvent::Worklists(lists) = ev
            && let Some(l) = lists.first()
        {
            let doing = l.items.iter().filter(|i| i.state == State::Doing).count();
            assert!(doing <= 2, "{doing} at work at once");
            let state = |n: u32| l.item(n).map(|i| i.state);
            if state(two) == Some(State::Doing) {
                assert!(matches!(state(one), Some(State::Done | State::Verified)));
            }
        }
    }
    // The answer goes back to the agent that asked, as the user's message.
    engine.answer_question(&coordinator.id, n, 0, Answer::Picked(vec![0]));
    let asker = engine.worklists()[0]
        .item(three)
        .unwrap()
        .holder
        .clone()
        .unwrap();
    until(&mut rx, WITHIN, |e| {
        matches!(e, EngineEvent::Logged { id, roots } if *id == asker
            && roots.iter().any(|r| r.kind == Kind::User && r.text.contains("Keep the old name?\nYes")))
    })
    .await;
    let l = &engine.worklists()[0];
    assert_eq!(
        l.item(three).unwrap().asked[0].answer.as_deref(),
        Some("Yes")
    );

    // Each item had its own chat, a child of the coordinator, and one reviewer.
    let convs = engine.conversations();
    let holders: Vec<&str> = l
        .items
        .iter()
        .map(|i| i.holder.as_deref().unwrap())
        .collect();
    for h in &holders {
        let m = convs.iter().find(|m| m.id == *h).unwrap();
        assert_eq!(m.launched_by.as_deref(), Some(coordinator.id.as_str()));
        assert_eq!(m.folders, vec![work.path().to_path_buf()]);
        let reviewers = convs
            .iter()
            .filter(|r| r.reviewer && r.launched_by.as_deref() == Some(*h))
            .count();
        assert_eq!(reviewers, 1, "one review of {h}'s work");
    }
    // Item 2 waited for item 1: its chat came once item 1 was done; never more than two at once.
    let created = |id: &str| convs.iter().find(|m| m.id == id).unwrap().created;
    assert!(created(holders[1]) >= created(holders[0]));
    assert!(created(holders[1]) >= created(holders[2]));
    let mut distinct = holders.clone();
    distinct.sort_unstable();
    distinct.dedup();
    assert_eq!(distinct.len(), 3, "a chat of its own for each item");
    let asks = fake.turn_asks();
    // Each reviewer read its item, its "done when" among it.
    let review = asks
        .iter()
        .map(turn_text)
        .find(|t| t.contains("Review, adversarially"))
        .unwrap();
    assert!(review.contains("Done when:\nIts tests pass."), "{review}");
    // The items' reports reached the coordinator without a turn of its own.
    assert!(
        asks.iter()
            .all(|a| !turn_text(a).contains("finished its turn")),
        "no turn of the coordinator for its items' reports"
    );
    // The turns of an item's chat read their item after the view.
    let state = asks
        .iter()
        .find(|a| turn_text(a).contains(&format!("Item {two} of work list")))
        .map(all_text)
        .unwrap();
    assert!(state.contains(&format!("you hold item {two}")), "{state}");
    engine.shutdown();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_list_that_ran_goes_on_after_a_restart() {
    alpaa_engine::subchats::tests_quiet(QUIET);
    let dir = tempfile::tempdir().unwrap();
    let work = tempfile::tempdir().unwrap();
    // The first run's agent never answers: the app closes while it works.
    let stuck = Fake::new(move |c: Call| {
        async move {
            c.stop.cancelled().await;
            alpaa_core::End::ok("")
        }
        .boxed()
    });
    let (engine, _rx) = engine(
        dir.path(),
        vec![("a", ConnectorKind::AnthropicApi, stuck.clone())],
    );
    let coordinator = engine.create_in(vec![work.path().to_path_buf()]);
    let list = engine.worklist_new(Some(work.path().to_path_buf()), "Parser".into());
    add(&engine, &list, "Read", &[]);
    engine.worklist_edit(&list, alpaa_engine::worklists::Edit::Parallel(1));
    engine.worklist_run(&list, true, Some(coordinator.id.clone()));
    let end = Instant::now() + WITHIN;
    let waits = alpaa_engine::config::Paths::in_dir(dir.path())
        .data
        .join("waits.json");
    while !std::fs::read_to_string(&waits).is_ok_and(|t| t.contains(r#""cut":true"#)) {
        assert!(Instant::now() < end, "its item's chat at work");
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    // A crash: the next run starts on what it left (kept apart, the crashed run holds its locks).
    let after = tempfile::tempdir().unwrap();
    copy_unlocked(dir.path(), after.path());
    let crashed = engine;

    // The next run: the list is read back, its item's chat resumes, the work goes on.
    let fake = agents();
    let (engine, _rx) =
        common::engine(after.path(), vec![("a", ConnectorKind::AnthropicApi, fake)]);
    let two = add(&engine, &list, "Write", &[]);
    until_list(&engine, &list, |l| {
        l.items.iter().all(|i| i.state == State::Verified)
    })
    .await;
    assert_eq!(
        engine.worklists()[0].item(two).unwrap().state,
        State::Verified
    );
    engine.shutdown();
    crashed.shutdown();
}

/// Waits until `done` holds of the engine.
async fn until_true(what: &str, done: impl Fn() -> bool) {
    let end = Instant::now() + WITHIN;
    while !done() {
        assert!(Instant::now() < end, "{what}");
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
}

/// The user's gestures on an item at work: its new texts reach its agent; taken back, then given
/// back (the Undo); its agent's chat to the trash frees it; the coordinator's leaves it as it is.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_users_gestures_reach_an_item_at_work() {
    alpaa_engine::subchats::tests_quiet(QUIET);
    let dir = tempfile::tempdir().unwrap();
    let work = tempfile::tempdir().unwrap();
    // The agent works until stopped.
    let busy = Fake::new(move |c: Call| {
        async move {
            c.stop.cancelled().await;
            alpaa_core::End::ok("")
        }
        .boxed()
    });
    let (engine, _rx) = engine(dir.path(), vec![("a", ConnectorKind::AnthropicApi, busy)]);
    let coordinator = engine.create_in(vec![work.path().to_path_buf()]);
    let list = engine.worklist_new(Some(work.path().to_path_buf()), "Parser".into());
    let n = add(&engine, &list, "Read", &[]);
    engine.worklist_run(&list, true, Some(coordinator.id.clone()));
    let item = |engine: &Engine| engine.worklists()[0].item(n).cloned().unwrap();
    until_true("its chat at work", || item(&engine).state == State::Doing).await;
    let holder = item(&engine).holder.unwrap();
    let from = item(&engine).from;

    // New texts: its agent reads them, as they are now.
    engine.worklist_edit(
        &list,
        alpaa_engine::worklists::Edit::Texts {
            item: n,
            title: "Read twice".into(),
            what: "Read the input twice.".into(),
            done_when: "Both reads agree.".into(),
        },
    );
    let told = |engine: &Engine| {
        engine
            .conversations()
            .iter()
            .find(|m| m.id == holder)
            .is_some_and(|m| {
                m.mail.iter().any(|x| {
                    x.text.contains("The user changed item") && x.text.contains("Both reads agree.")
                })
            })
    };
    until_true("its agent told", || told(&engine)).await;

    // Paused, taken back, then given back: the same chat holds it again.
    engine.worklist_run(&list, false, None);
    engine.worklist_edit(&list, alpaa_engine::worklists::Edit::Release { item: n });
    assert_eq!(item(&engine).holder, None);
    assert!(engine.worklist_edit(
        &list,
        alpaa_engine::worklists::Edit::Hold {
            item: n,
            by: holder.clone(),
            from,
        },
    ));
    assert_eq!(item(&engine).holder.as_deref(), Some(holder.as_str()));

    // The coordinator to the trash: the work stays as it was, for an Undo to bring back.
    engine.trash(&coordinator.id);
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert_eq!(item(&engine).holder.as_deref(), Some(holder.as_str()));
    engine.restore(&coordinator.id);
    // Its agent's chat to the trash: the item is free again, to do.
    engine.trash(&holder);
    until_true("the item freed", || item(&engine).holder.is_none()).await;
    assert_eq!(item(&engine).state, State::Todo);
    engine.shutdown();
}
