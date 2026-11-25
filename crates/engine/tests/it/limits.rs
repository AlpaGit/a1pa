//! Usage limits as the turns meet them (docs/CONNECTORS.md §4): a limit sets aside only what it
//! binds, lifts as soon as the provider says there is room again, and never keeps the user from
//! trying (AGENTS.md §3, principle zero).

use crate::common;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Duration;

use alpaa_core::{BoxFuture, End, Event, Stop};
use alpaa_engine::config::{ConnectorConfig, ConnectorKind, Paths};
use alpaa_engine::connect::{PlanLimits, PlanReader};
use alpaa_engine::{EngineEvent, FailureKind, TurnState};
use common::*;
use futures::FutureExt;

fn waiting_on_limit(e: &EngineEvent) -> bool {
    matches!(
        e,
        EngineEvent::Turn {
            state: TurnState::Waiting { limit: true, .. },
            ..
        }
    )
}

/// Turns on `limited` end at the limit Claude Code says for a model family (the window it
/// rejects, and its words); turns on any other model answer.
fn family_limit(limited: &'static str) -> impl Fn(Call) -> BoxFuture<'static, End> + Send + Sync {
    move |c: Call| {
        async move {
            if c.ask.pick.model != limited {
                return reply(&c.events, "from another model");
            }
            let _ = c.events.send(Event::Window {
                name: "five_hour".into(),
                used: 0.3,
                resets_in: Some(4 * 3600),
            });
            let _ = c.events.send(Event::Window {
                name: format!("seven_day_{limited}"),
                used: 1.0,
                resets_in: Some(3 * 86_400),
            });
            End::failed(
                Stop::Limit,
                format!("You've hit your {} limit, resets Mon 9am", capital(limited)),
            )
        }
        .boxed()
    }
}

fn capital(word: &str) -> String {
    let mut c = word.chars();
    c.next()
        .map(|f| f.to_uppercase().chain(c).collect())
        .unwrap_or_default()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_model_family_limit_leaves_the_accounts_other_models_usable() {
    let dir = tempfile::tempdir().unwrap();
    let acct = Fake::new(family_limit("opus"));
    let (engine, mut rx) = engine(
        dir.path(),
        vec![("acct", ConnectorKind::AnthropicAccount, acct.clone())],
    );
    engine.set_config(|c| c.default_pick = Some(pick("acct", "opus")));
    let meta = engine.create();
    engine.send(&meta.id, "hello".into());
    until(&mut rx, Duration::from_secs(20), waiting_on_limit).await;
    let view = engine.connectors().remove(0);
    assert_eq!(view.limited, None, "the account itself is not at its limit");
    // The gauge shows the account's windows: Opus's own is not the account's.
    let now = chrono::Utc::now().timestamp_millis();
    assert_eq!(
        view.usage.top_window(now).map(|(n, _)| n),
        Some("five_hour")
    );
    // Sonnet, on the same account, answers at once: nothing waits for Opus's reset.
    engine.set_pick(&meta.id, pick("acct", "sonnet"));
    until(&mut rx, Duration::from_secs(5), replied).await;
    let asks = acct.turn_asks();
    assert_eq!(asks.last().map(|a| a.pick.model.as_str()), Some("sonnet"));
    assert!(turn_text(asks.last().unwrap()).ends_with("hello"));
    engine.shutdown();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_limit_told_for_one_model_sets_aside_only_that_model() {
    let dir = tempfile::tempdir().unwrap();
    // Codex's words for a model's own limit, its reset read from them (`reset.rs`'s window).
    let gpt = Fake::new(|c: Call| {
        async move {
            if c.ask.pick.model != "gpt-6.1-sol" {
                return reply(&c.events, "from terra");
            }
            let _ = c.events.send(Event::Window {
                name: "limit".into(),
                used: 1.0,
                resets_in: Some(2 * 3600),
            });
            End::failed(
                Stop::Limit,
                "You've hit your usage limit for gpt-6.1-sol. Switch to another model now, or try again at 8:30 PM.",
            )
        }
        .boxed()
    });
    let (engine, mut rx) = engine(
        dir.path(),
        vec![("gpt", ConnectorKind::ChatgptAccount, gpt.clone())],
    );
    engine.set_config(|c| c.default_pick = Some(pick("gpt", "gpt-6.1-sol")));
    let meta = engine.create();
    engine.send(&meta.id, "hello".into());
    until(&mut rx, Duration::from_secs(20), waiting_on_limit).await;
    let view = engine.connectors().remove(0);
    assert_eq!(view.limited, None, "the account itself is not at its limit");
    let now = chrono::Utc::now().timestamp_millis();
    assert!(
        view.usage.top_window(now).is_none(),
        "the model's limit is not the account's gauge: {:?}",
        view.usage.windows
    );
    engine.set_pick(&meta.id, pick("gpt", "gpt-6.1-terra"));
    until(&mut rx, Duration::from_secs(5), replied).await;
    engine.shutdown();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_switch_leaves_a_model_at_its_limit_for_the_same_model_elsewhere() {
    let dir = tempfile::tempdir().unwrap();
    let acct = Fake::new(family_limit("opus"));
    let api = Fake::new(ok("from the api"));
    let (engine, mut rx) = engine(
        dir.path(),
        vec![
            ("acct", ConnectorKind::AnthropicAccount, acct.clone()),
            ("api", ConnectorKind::AnthropicApi, api.clone()),
        ],
    );
    engine.set_config(|c| {
        c.default_pick = Some(pick("acct", "opus"));
        c.switch.enabled = true;
        // The user's order; keys let in, as the last resort.
        c.switch.strategy = alpaa_engine::Strategy::MyOrder;
        c.switch.order = vec!["acct".into(), "api".into()];
        c.switch.paid = c.switch.order.clone();
    });
    let opus = engine.create();
    engine.send(&opus.id, "hello".into());
    until(&mut rx, Duration::from_secs(20), replied).await;
    assert_eq!(api.turn_asks()[0].pick.model, "claude-opus-5-5");
    // A conversation on Sonnet stays on the account: its model is not at its limit.
    engine.set_config(|c| c.default_pick = Some(pick("acct", "sonnet")));
    let sonnet = engine.create();
    engine.send(&sonnet.id, "and you?".into());
    let evs = until(
        &mut rx,
        Duration::from_secs(20),
        |e| matches!(e, EngineEvent::Logged { id, roots } if *id == sonnet.id && roots.iter().any(|r| r.kind == alpaa_core::Kind::Agent)),
    )
    .await;
    assert!(
        !evs.iter()
            .any(|e| matches!(e, EngineEvent::Switched { id, .. } if *id == sonnet.id)),
        "{evs:#?}"
    );
    assert_eq!(acct.turn_asks().last().unwrap().pick.model, "sonnet");
    engine.shutdown();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_account_window_used_up_sets_aside_every_model() {
    let dir = tempfile::tempdir().unwrap();
    let acct = Fake::new(at_limit(3600));
    let (engine, mut rx) = engine(
        dir.path(),
        vec![("acct", ConnectorKind::AnthropicAccount, acct.clone())],
    );
    engine.set_config(|c| c.default_pick = Some(pick("acct", "opus")));
    let meta = engine.create();
    engine.send(&meta.id, "hello".into());
    until(&mut rx, Duration::from_secs(20), waiting_on_limit).await;
    assert!(engine.connectors()[0].limited.is_some());
    // Another model of the account waits too: the five hours bind them all.
    engine.set_pick(&meta.id, pick("acct", "sonnet"));
    until(&mut rx, Duration::from_secs(20), waiting_on_limit).await;
    during(&mut rx, Duration::from_millis(300)).await;
    // Picking asks once (a refused request costs nothing), then waits.
    assert!(acct.calls.load(Ordering::SeqCst) <= 2);
    engine.shutdown();
}

/// A reader of the account's windows that tells the five hours `used`, resetting in an hour, and
/// counts its reads.
fn reader(reads: Arc<AtomicUsize>, used: f32) -> PlanReader {
    Arc::new(move |_: &ConnectorConfig, _: &Paths, _: Duration| {
        reads.fetch_add(1, Ordering::SeqCst);
        Box::pin(async move {
            Some(Ok(PlanLimits {
                plan: Some("max".into()),
                windows: vec![Event::Window {
                    name: "five_hour".into(),
                    used,
                    resets_in: Some(3600),
                }],
                offer: None,
                resets: None,
            }))
        })
    })
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn fresh_windows_with_room_lift_the_limit_and_what_waited_goes() {
    let dir = tempfile::tempdir().unwrap();
    // Refused at its limit, then the provider reset the window early: the account answers.
    let acct = Fake::new(|c: Call| {
        async move {
            if c.n == 1 {
                at_limit(3600)(c).await
            } else {
                reply(&c.events, "after the early reset")
            }
        }
        .boxed()
    });
    let (engine, mut rx) = engine(
        dir.path(),
        vec![("acct", ConnectorKind::AnthropicAccount, acct.clone())],
    );
    let reads = Arc::new(AtomicUsize::new(0));
    engine.read_plans(reader(reads.clone(), 0.2));
    let meta = engine.create();
    engine.send(&meta.id, "hello".into());
    // Read again at once after the refusal: the five hours show room, so it goes now, not in
    // an hour (a loaded machine may take seconds to get there: 20 s at most, as every wait).
    until(&mut rx, Duration::from_secs(20), replied).await;
    assert!(reads.load(Ordering::SeqCst) >= 1);
    until(&mut rx, Duration::from_secs(20), idle).await;
    assert_eq!(engine.connectors()[0].limited, None);
    engine.shutdown();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn windows_that_disagree_with_the_refusal_never_make_it_ask_in_a_loop() {
    let dir = tempfile::tempdir().unwrap();
    // The calls say the five hours are used up; the reads say they have room.
    let acct = Fake::new(at_limit(3600));
    let (engine, mut rx) = engine(
        dir.path(),
        vec![("acct", ConnectorKind::AnthropicAccount, acct.clone())],
    );
    let reads = Arc::new(AtomicUsize::new(0));
    engine.read_plans(reader(reads.clone(), 0.2));
    let meta = engine.create();
    engine.send(&meta.id, "hello".into());
    // From the first refusal on (a loaded machine may take longer than the window to get there).
    until(&mut rx, Duration::from_secs(20), waiting_on_limit).await;
    during(&mut rx, Duration::from_millis(1500)).await;
    let calls = acct.calls.load(Ordering::SeqCst);
    assert!(
        calls <= 2,
        "asked {calls} times: the reads with room lift a limit once, not again and again"
    );
    assert!(engine.connectors()[0].limited.is_some());
    engine.shutdown();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_limit_read_from_the_message_gives_way_to_the_windows_read_after() {
    let dir = tempfile::tempdir().unwrap();
    // No window told with the refusal: only its words say when it lifts.
    let acct = Fake::new(|c: Call| {
        async move {
            let _ = c.events.send(Event::Window {
                name: "limit".into(),
                used: 1.0,
                resets_in: Some(3 * 3600),
            });
            End::failed(Stop::Limit, "Claude AI usage limit reached|1794500000")
        }
        .boxed()
    });
    let (engine, mut rx) = engine(
        dir.path(),
        vec![("acct", ConnectorKind::AnthropicAccount, acct.clone())],
    );
    // The account, read at once after the refusal: its five hours are used up, resetting in an
    // hour.
    let reads = Arc::new(AtomicUsize::new(0));
    engine.read_plans(reader(reads.clone(), 1.0));
    let meta = engine.create();
    engine.send(&meta.id, "hello".into());
    let first = until(&mut rx, Duration::from_secs(20), waiting_on_limit).await;
    // Read, then waited for: the window's reset, in an hour, not the message's, in three.
    let deadline = std::time::Instant::now() + Duration::from_secs(20);
    let in_an_hour = |at: i64| at - chrono::Utc::now().timestamp_millis() < 3_700_000;
    // The message's guess says nothing more once the account told its windows.
    let guessing = |view: &alpaa_engine::ConnectorView| {
        let now = chrono::Utc::now().timestamp_millis();
        view.usage
            .windows
            .get("limit")
            .is_some_and(|w| w.used > 0.0 && w.resets_at.is_none_or(|r| r > now))
    };
    let view = loop {
        let view = engine.connectors().remove(0);
        if (!guessing(&view) && view.limited.is_some_and(in_an_hour))
            || std::time::Instant::now() > deadline
        {
            break view;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    };
    assert!(!guessing(&view), "{:?}", view.usage.windows);
    // The gauge and the wait say the same reset: the window's, in an hour.
    let now = chrono::Utc::now().timestamp_millis();
    let (name, w) = view.usage.top_window(now).expect("the five hours");
    assert_eq!(name, "five_hour");
    let back = view.limited.expect("at its limit");
    assert!((w.resets_at.unwrap() - back).abs() < 2_000, "{w:?} {back}");
    assert!(
        (3_500_000..=3_600_000).contains(&(back - now)),
        "{}",
        back - now
    );
    // So does the conversation's "back in": said once the windows were read, or already in its
    // first wait when they were read before the refusal came.
    let told = |e: &EngineEvent| {
        matches!(
            e,
            EngineEvent::Turn {
                state: TurnState::Waiting { limit: true, until: Some(at), .. },
                ..
            } if (at - back).abs() < 2_000
        )
    };
    if !first.last().is_some_and(told) {
        until(&mut rx, Duration::from_secs(5), told).await;
    }
    assert_eq!(
        acct.calls.load(Ordering::SeqCst),
        1,
        "it waits: never asked again"
    );
    engine.shutdown();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_message_sent_while_the_account_waits_is_tried_at_once() {
    let dir = tempfile::tempdir().unwrap();
    // At its limit, then the user bought extra usage: nothing the windows tell knows it.
    let acct = Fake::new(|c: Call| {
        async move {
            if c.n == 1 {
                at_limit(3600)(c).await
            } else {
                reply(&c.events, "with the usage bought")
            }
        }
        .boxed()
    });
    let (engine, mut rx) = engine(
        dir.path(),
        vec![("acct", ConnectorKind::AnthropicAccount, acct.clone())],
    );
    let meta = engine.create();
    engine.send(&meta.id, "hello".into());
    until(&mut rx, Duration::from_secs(20), waiting_on_limit).await;
    engine.send(&meta.id, "again".into());
    until(&mut rx, Duration::from_secs(5), replied).await;
    let last = turn_text(acct.turn_asks().last().unwrap());
    assert!(last.contains("hello") && last.contains("again"), "{last}");
    assert!(last.find("hello") < last.find("again"));
    // It answered: the account is not at its limit any more.
    until(&mut rx, Duration::from_secs(5), idle).await;
    assert_eq!(engine.connectors()[0].limited, None);
    assert!(engine.conversations()[0].queue.is_empty());
    engine.shutdown();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_message_tried_at_the_limit_and_refused_waits_again_once() {
    let dir = tempfile::tempdir().unwrap();
    let acct = Fake::new(at_limit(3600));
    let (engine, mut rx) = engine(
        dir.path(),
        vec![("acct", ConnectorKind::AnthropicAccount, acct.clone())],
    );
    let meta = engine.create();
    engine.send(&meta.id, "hello".into());
    until(&mut rx, Duration::from_secs(20), waiting_on_limit).await;
    engine.send(&meta.id, "again".into());
    let evs = until(&mut rx, Duration::from_secs(20), waiting_on_limit).await;
    assert!(evs.iter().any(|e| failure(e, FailureKind::Limit)));
    during(&mut rx, Duration::from_millis(500)).await;
    assert_eq!(
        acct.calls.load(Ordering::SeqCst),
        2,
        "tried once, not in a loop"
    );
    // Both wait, in order, for the reset.
    let last = turn_text(acct.turn_asks().last().unwrap());
    assert!(last.contains("hello") && last.contains("again"), "{last}");
    engine.shutdown();
}

// On the paused clock: the memory's pauses between tries and the turn's checks pass at once,
// in their order.
#[tokio::test(start_paused = true)]
async fn a_message_sent_while_a_summary_waits_on_the_limit_tries_it_once() {
    let dir = tempfile::tempdir().unwrap();
    // One account, no other compactor: the summaries are refused at the limit (the first one
    // while the first turn answers, which proves the account free again; then the next
    // message's, and its one try at the limit); then the user bought usage, which no window
    // tells, right before the last message. A switch, not a count of calls: how many summaries
    // are tried before that message depends on timing (a count made the last one's try a
    // refused third call now and then).
    let bought = Arc::new(AtomicBool::new(false));
    let paid = Arc::clone(&bought);
    let acct = Fake::compacting(ok("answered"), move |c: Call| {
        let paid = paid.load(Ordering::SeqCst);
        async move {
            if paid {
                End::ok("a short summary line")
            } else {
                at_limit(3600)(c).await
            }
        }
        .boxed()
    });
    let (engine, mut rx) = engine(
        dir.path(),
        vec![("acct", ConnectorKind::AnthropicAccount, acct.clone())],
    );
    let meta = engine.create();
    engine.send(&meta.id, "a long question about the plan ".repeat(40));
    until(&mut rx, Duration::from_secs(20), idle).await;
    engine.send(&meta.id, "and then?".into());
    // The turn waits on that summary, at the limit.
    until(&mut rx, Duration::from_secs(20), waiting_on_limit).await;
    assert!(engine.connectors()[0].limited.is_some());
    let compactions = acct.compacted.load(Ordering::SeqCst);
    // The user bought usage and writes again: the summary is asked once, written, and the turn
    // answers.
    bought.store(true, Ordering::SeqCst);
    engine.send(&meta.id, "still there?".into());
    until(&mut rx, Duration::from_secs(20), replied).await;
    assert!(acct.compacted.load(Ordering::SeqCst) > compactions);
    let last = turn_text(acct.turn_asks().last().unwrap());
    assert!(
        last.contains("and then?") && last.contains("still there?"),
        "{last}"
    );
    shut_down(engine).await;
}

// On the paused clock: the memory's pauses between tries and the turn's checks pass at once,
// in their order.
#[tokio::test(start_paused = true)]
async fn a_summary_tried_once_at_the_limit_and_refused_waits_again() {
    let dir = tempfile::tempdir().unwrap();
    let acct = Fake::compacting(ok("answered"), at_limit(3600));
    let (engine, mut rx) = engine(
        dir.path(),
        vec![("acct", ConnectorKind::AnthropicAccount, acct.clone())],
    );
    let meta = engine.create();
    engine.send(&meta.id, "a long question about the plan ".repeat(40));
    until(&mut rx, Duration::from_secs(20), idle).await;
    engine.send(&meta.id, "and then?".into());
    until(&mut rx, Duration::from_secs(20), waiting_on_limit).await;
    let before = acct.compacted.load(Ordering::SeqCst);
    engine.send(&meta.id, "still there?".into());
    until(&mut rx, Duration::from_secs(20), waiting_on_limit).await;
    // A loop shows at once: tries again without a pause come within milliseconds, and the next
    // paced one only seconds later.
    during(&mut rx, Duration::from_millis(1000)).await;
    let tried = acct.compacted.load(Ordering::SeqCst) - before;
    assert_eq!(tried, 1, "one try, not a loop of refused summaries");
    assert_eq!(
        acct.calls.load(Ordering::SeqCst),
        1,
        "the turn itself never asked"
    );
    shut_down(engine).await;
}
