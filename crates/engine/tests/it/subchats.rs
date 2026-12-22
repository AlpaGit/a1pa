//! Conversations that launch conversations (`alpaa_engine::subchats`): a child started as a
//! ready-made agent or a preset, reports in the quiet gathered into one turn, a report after the
//! user's Stop waiting for the user's next message, and mail an earlier run left logged once.

use crate::common;
use std::sync::Arc;
use std::time::{Duration, Instant};

use alpaa_core::{End, Kind, Mode, Stop};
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
            } else if text.contains("launched this chat for the work below") {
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

/// The end of work a coding agent left in the background opens a turn even after the user's Stop
/// (Escape at rest stops too): that Stop never stopped the work.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_background_report_after_the_users_stop_still_opens_a_turn() {
    alpaa_engine::subchats::tests_quiet(QUIET);
    let dir = tempfile::tempdir().unwrap();
    let a = family(&[], None);
    a.works.store(true, std::sync::atomic::Ordering::SeqCst);
    let (engine, mut rx) = engine(
        dir.path(),
        vec![("a", ConnectorKind::AnthropicAccount, a.clone())],
    );
    let conv = engine.create();
    engine.send(&conv.id, "Run the tests in the background".into());
    until(&mut rx, WITHIN, |e| said(e, &conv.id, "noted")).await;
    until(&mut rx, WITHIN, |e| matches!(e, EngineEvent::Turn { id, state: alpaa_engine::TurnState::Idle, .. } if *id == conv.id)).await;
    engine.stop(&conv.id);
    let tools = a.turn_asks()[0].tools.clone().unwrap();
    let report = "[Background] A command you left running in the background when your turn \
                  ended finished: npm test.";
    tools.job_ended(report.into());
    deliver(&engine, &conv.id, 1).await;
    until(&mut rx, WITHIN, |e| said(e, &conv.id, "noted")).await;
    let asks = a.turn_asks();
    assert_eq!(asks.len(), 2, "one turn for the report");
    assert!(
        turn_text(&asks[1]).contains(report),
        "{}",
        turn_text(&asks[1])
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

/// A conversation that started a chat leads work through others: it gets the orchestrator's
/// skill in every task while it holds that chat, and the chat it started does not. Detached by
/// the user, the chat is no longer its own.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_conversation_that_started_a_chat_gets_the_orchestrators_skill() {
    use alpaa_engine::skills::State;
    alpaa_engine::subchats::tests_quiet(QUIET);
    let dir = tempfile::tempdir().unwrap();
    let a = family(&["One"], None);
    let (engine, mut rx) = engine(dir.path(), vec![("a", ConnectorKind::AnthropicApi, a)]);
    let parent = engine.create();
    let orchestrator = |id: &str| {
        engine
            .skills(Some(id))
            .list
            .iter()
            .find(|s| s.name == "orchestrator")
            .map(|s| s.state)
    };
    assert_eq!(orchestrator(&parent.id), Some(State::Offered));
    engine.send(&parent.id, "Start them".into());
    until(&mut rx, WITHIN, |e| said(e, &parent.id, "started")).await;
    assert_eq!(orchestrator(&parent.id), Some(State::Present));
    let child = engine
        .conversations()
        .into_iter()
        .find(|m| m.launched_by.as_deref() == Some(parent.id.as_str()))
        .expect("the chat it started");
    assert_eq!(orchestrator(&child.id), Some(State::Offered));
    engine.detach(&child.id);
    assert_eq!(orchestrator(&parent.id), Some(State::Offered));
    engine.reattach(&child.id, &parent.id);
    assert_eq!(orchestrator(&parent.id), Some(State::Present));
    engine.shutdown();
}

/// Which of the user's accounts of a provider runs a child is a1pa's choice, the switch on or
/// off: the one with room whose week ends first, whether the child was asked on an account
/// with a longer week or on one out of usage, and its parent is told there is nothing to fix.
/// A run of a task the parent scheduled starts the same way. Once the switch goes by the user's
/// own order, the first ready account of that order.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_child_starts_on_the_account_with_room_whose_week_ends_first() {
    alpaa_engine::subchats::tests_quiet(QUIET);
    let dir = tempfile::tempdir().unwrap();
    let now = chrono::Utc::now().timestamp_millis();
    let told = |short: f32, week: f32, week_ends: i64| {
        let w = |used: f32, hours: i64| json!({ "used": used, "resets_at": now + hours * 3_600_000, "seen_at": now });
        json!({ "windows": { "five_hour": w(short, 3), "seven_day": w(week, week_ends) } })
    };
    // The week of `c` ends first, but its five hours are spent.
    let book = json!({
        "a": told(0.1, 0.1, 150),
        "b": told(0.2, 0.4, 20),
        "c": told(1.0, 0.4, 5),
    });
    std::fs::create_dir_all(dir.path().join("data")).unwrap();
    let usage = dir.path().join("data").join("usage.json");
    std::fs::write(usage, serde_json::to_vec(&book).unwrap()).unwrap();
    // "Ask a c, takes b": a child asked on each account named, each one told to be on the last.
    let key = Fake::new(move |c: Call| {
        async move {
            let text = turn_text(&c.ask);
            let asked = text
                .rsplit_once("Ask ")
                .and_then(|(_, t)| t.split_once(", takes "));
            let Some((asked, taken)) = asked else {
                return reply(&c.events, "noted");
            };
            let tools = c.ask.tools.clone().unwrap();
            // Where it reads the accounts, it reads that the choice among them is not its own.
            let listed = tools.call("list_models".into(), json!({})).await.text;
            assert!(listed.contains("a1pa takes the account itself"), "{listed}");
            for on in asked.split(' ') {
                let input =
                    json!({ "title": format!("Asked on {on}"), "task": "Work.", "connector": on });
                let said = tools.call("start_chat".into(), input).await.text;
                assert!(said.starts_with("Started chat "), "{said}");
                assert!(said.contains(&format!(" on {taken} ")), "{said}");
                assert!(said.contains("a1pa takes the account itself"), "{said}");
            }
            // A task it schedules on the first of them: its runs are children too.
            let on = asked.split(' ').next().unwrap_or_default();
            let plan = json!({ "name": "sweep", "every": "1d", "task": "Look.", "connector": on });
            let planned = tools.call("schedule_chat".into(), plan).await.text;
            assert!(planned.starts_with("Scheduled \"sweep\""), "{planned}");
            reply(&c.events, &format!("started on {taken}"))
        }
        .boxed()
    });
    let account = ConnectorKind::AnthropicAccount;
    let (engine, mut rx) = engine(
        dir.path(),
        vec![
            ("key", ConnectorKind::AnthropicApi, key),
            ("a", account, Fake::new(ok("done"))),
            ("b", account, Fake::new(ok("done"))),
            ("c", account, Fake::new(ok("done"))),
        ],
    );
    let parent = engine.create();
    engine.send(&parent.id, "Ask a c, takes b".into());
    until(&mut rx, WITHIN, |e| said(e, &parent.id, "started on b")).await;
    // A run of the task the parent scheduled on `a` starts as its children did.
    let task = engine.schedules().into_iter().find(|t| t.by.is_some());
    let run = engine.run_schedule(&task.unwrap().id).unwrap();
    assert_eq!(run.pick.unwrap().connector, "b", "a scheduled run");
    // Check each launch under the policy that picked it. A later policy change
    // can reassign a child still preparing its first call.
    let check_child = |asked: &str, taken: &str| {
        let title = format!("Asked on {asked}");
        let child = engine
            .conversations()
            .into_iter()
            .find(|m| m.title == title && m.launched_by.as_deref() == Some(parent.id.as_str()))
            .unwrap_or_else(|| panic!("{title}"));
        assert_eq!(child.pick.unwrap().connector, taken, "{title}");
    };
    check_child("a", "b");
    check_child("c", "b");
    // The user's own order: its first account is ready, though its week is the last to end.
    engine.set_config(|c| {
        c.switch.enabled = true;
        c.switch.strategy = alpaa_engine::Strategy::MyOrder;
        c.switch.order = vec!["a".into(), "b".into(), "c".into()];
    });
    engine.send(&parent.id, "Ask b, takes a".into());
    until(&mut rx, WITHIN, |e| said(e, &parent.id, "started on a")).await;
    check_child("b", "a");
    engine.shutdown();
}

/// Mail to a conversation whose account another one took to its limit starts a turn that never
/// reaches the provider: it waits for the reset, out of usage, and says the limit as a refused
/// turn does, so every list marks it as waiting for the user rather than at work.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_turn_that_starts_out_of_usage_says_the_limit() {
    use alpaa_engine::FailureKind;
    use std::sync::atomic::Ordering;
    alpaa_engine::subchats::tests_quiet(QUIET);
    let dir = tempfile::tempdir().unwrap();
    let acct = Fake::new(at_limit(3600));
    let (engine, mut rx) = engine(
        dir.path(),
        vec![
            ("m", ConnectorKind::AnthropicApi, family(&[], None)),
            ("acct", ConnectorKind::AnthropicAccount, acct.clone()),
        ],
    );
    // Made before the account is picked: a new conversation starts on the last choice.
    let (writer, first, idle) = (engine.create(), engine.create(), engine.create());
    let waits = |e: &EngineEvent, on: &str| matches!(e, EngineEvent::Turn { id, state, .. } if id == on && state.out_of_usage());
    engine.set_pick(&idle.id, pick("acct", "opus"));
    engine.set_pick(&first.id, pick("acct", "opus"));
    engine.send(&first.id, "hello".into());
    until(&mut rx, WITHIN, |e| waits(e, &first.id)).await;
    let asked = acct.calls.load(Ordering::SeqCst);
    engine.send(&writer.id, format!("Write to {}", idle.id));
    until(&mut rx, WITHIN, |e| said(e, &writer.id, "written")).await;
    deliver(&engine, &idle.id, 1).await;
    let seen = until(&mut rx, WITHIN, |e| waits(e, &idle.id)).await;
    let limit = seen.iter().any(|e| {
        matches!(e, EngineEvent::Failure { id, failure }
            if *id == idle.id && failure.kind == FailureKind::Limit)
    });
    assert!(limit, "the limit is said");
    assert_eq!(acct.calls.load(Ordering::SeqCst), asked, "never asked");
    engine.shutdown();
}

/// A child whose connector is signed out stops on it at each try again (every look at the
/// accounts asks it again): its parent is told once, and hears from it next when it goes on.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_child_signed_out_is_reported_once_however_often_it_tries_again() {
    use std::sync::atomic::{AtomicBool, Ordering};
    alpaa_engine::subchats::tests_quiet(QUIET);
    let dir = tempfile::tempdir().unwrap();
    let online = Arc::new(AtomicBool::new(false));
    let on = Arc::clone(&online);
    let acct = Fake::new(move |c: Call| {
        let on = Arc::clone(&on);
        async move {
            let text = turn_text(&c.ask);
            if text.ends_with("Start them") {
                let input = json!({ "title": "One", "task": "Do One." });
                let said = c.ask.tools.unwrap().call("start_chat".into(), input).await;
                assert!(said.text.starts_with("Started chat "), "{}", said.text);
                reply(&c.events, "started")
            } else if !text.contains("launched this chat") {
                reply(&c.events, "noted")
            } else if on.load(Ordering::SeqCst) {
                reply(&c.events, "done")
            } else {
                End::failed(Stop::Auth, "Please log in.")
            }
        }
        .boxed()
    });
    let (engine, mut rx) = engine(
        dir.path(),
        vec![("acct", ConnectorKind::AnthropicApi, acct)],
    );
    let parent = engine.create();
    engine.send(&parent.id, "Start them".into());
    let child = |e: &EngineEvent| match e {
        EngineEvent::Failure { id, .. } if *id != parent.id => Some(id.clone()),
        _ => None,
    };
    let seen = until(&mut rx, WITHIN, |e| child(e).is_some()).await;
    let child = seen.iter().find_map(child).unwrap();
    let rests = |e: &EngineEvent| matches!(e, EngineEvent::Turn { id, state: alpaa_engine::TurnState::Idle, .. } if *id == child);
    until(&mut rx, WITHIN, rests).await;
    // Twice more on the same stop, as two looks at the accounts make it try again.
    for _ in 0..2 {
        engine.reconnected("acct");
        until(
            &mut rx,
            WITHIN,
            |e| matches!(e, EngineEvent::Failure { id, .. } if *id == child),
        )
        .await;
        until(&mut rx, WITHIN, rests).await;
    }
    online.store(true, Ordering::SeqCst);
    engine.reconnected("acct");
    // Its turns go one after the other: once its answer is reported, every stop before it is.
    let mail = |engine: &alpaa_engine::Engine| -> Vec<String> {
        let metas = engine.conversations();
        let m = metas.iter().find(|m| m.id == parent.id).unwrap();
        m.mail.iter().map(|x| x.text.clone()).collect()
    };
    let end = Instant::now() + WITHIN;
    while !mail(&engine)
        .iter()
        .any(|t| t.contains("finished its turn"))
    {
        assert!(
            Instant::now() < end,
            "no answer reported: {:?}",
            mail(&engine)
        );
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    let mail = mail(&engine);
    let stops = mail.iter().filter(|t| t.contains("is signed out")).count();
    assert_eq!((stops, mail.len()), (1, 2), "{mail:#?}");
    engine.shutdown();
}
