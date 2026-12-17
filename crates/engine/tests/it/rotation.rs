//! The automatic switch's strategies as turns meet them: the most room by default, a
//! project's account taken and preferred, the day's moves kept (docs/CONNECTORS.md §4).

use crate::common;
use std::sync::atomic::Ordering;
use std::time::Duration;

use alpaa_core::End;
use alpaa_engine::EngineEvent;
use alpaa_engine::config::ConnectorKind;
use common::*;
use futures::FutureExt;

/// A connector whose calls tell its five hours `used` before answering.
fn telling(used: f32) -> impl Fn(Call) -> futures::future::BoxFuture<'static, End> + Send + Sync {
    move |c: Call| {
        async move {
            let _ = c.events.send(alpaa_core::Event::Window {
                name: "five_hour".into(),
                used,
                resets_in: Some(3 * 3600),
            });
            reply(&c.events, "answered")
        }
        .boxed()
    }
}

fn moves(evs: &[EngineEvent]) -> Vec<(String, String, String)> {
    evs.iter()
        .filter_map(|e| match e {
            EngineEvent::Switched { from, to, why, .. } => {
                Some((from.clone(), to.clone(), why.clone()))
            }
            _ => None,
        })
        .collect()
}

/// The default strategy, the most room: an account under its lines keeps the turn; over its
/// five hours' line, the turn goes to the account with the most room before its lines, past
/// one with less, one out of rotation and a key never let in; the day's history keeps the move.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_most_room_leaves_at_a_line_for_the_roomiest_account() {
    let dir = tempfile::tempdir().unwrap();
    seed_usage(
        dir.path(),
        &[
            ("a", 0.5, 0.5),
            ("b", 0.3, 0.5),
            ("c", 0.0, 0.0),
            ("d", 0.2, 0.2),
        ],
    );
    let a = Fake::new(telling(0.95));
    let d = Fake::new(ok("from d"));
    let key = Fake::new(ok("from the key"));
    let (engine, mut rx) = engine(
        dir.path(),
        vec![
            ("a", ConnectorKind::AnthropicAccount, a.clone()),
            (
                "b",
                ConnectorKind::AnthropicAccount,
                Fake::new(ok("from b")),
            ),
            (
                "c",
                ConnectorKind::AnthropicAccount,
                Fake::new(ok("from c")),
            ),
            ("d", ConnectorKind::AnthropicAccount, d.clone()),
            ("key", ConnectorKind::AnthropicApi, key.clone()),
        ],
    );
    engine.set_switch(true);
    engine.switch_change(alpaa_engine::setting_list::SwitchChange::Out {
        connector: "c".into(),
        out: true,
    });
    assert_eq!(
        engine.config().switch.strategy,
        alpaa_engine::Strategy::MostRoom
    );
    let meta = engine.create();
    engine.send(&meta.id, "hello".into());
    let evs = until(&mut rx, Duration::from_secs(20), replied).await;
    assert!(moves(&evs).is_empty(), "under its lines, it stays");
    until(&mut rx, Duration::from_secs(20), idle).await;
    engine.send(&meta.id, "again".into());
    let evs = until(&mut rx, Duration::from_secs(20), replied).await;
    assert_eq!(
        moves(&evs),
        [("a".into(), "d".into(), "over:short:95:90".into())]
    );
    assert_eq!(d.turn_asks().len(), 1);
    assert_eq!(key.calls.load(Ordering::SeqCst), 0);
    let from_a = engine
        .connectors()
        .into_iter()
        .find(|c| c.config.id == "a")
        .unwrap();
    let kept: Vec<(&str, &str)> = from_a
        .usage
        .today_moves
        .iter()
        .map(|m| (m.1.as_str(), m.2.as_str()))
        .collect();
    assert_eq!(kept, [("d", "over:short:95:90")]);
    engine.shutdown();
}

/// A project tied to an account: a conversation made in it takes that account, and the switch
/// goes to it first when it leaves another (here, past a roomier one).
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_projects_account_is_taken_and_preferred() {
    let dir = tempfile::tempdir().unwrap();
    seed_usage(dir.path(), &[("b", 0.1, 0.1), ("c", 0.5, 0.5)]);
    let c = Fake::new(ok("from c"));
    let (engine, mut rx) = engine(
        dir.path(),
        vec![
            (
                "a",
                ConnectorKind::AnthropicAccount,
                Fake::new(telling(0.95)),
            ),
            (
                "b",
                ConnectorKind::AnthropicAccount,
                Fake::new(ok("from b")),
            ),
            ("c", ConnectorKind::AnthropicAccount, c.clone()),
        ],
    );
    engine.set_switch(true);
    let folder = dir.path().join("work");
    std::fs::create_dir_all(&folder).unwrap();
    engine.set_project(
        &folder,
        alpaa_engine::projects::ProjectState {
            account: Some("c".into()),
            ..Default::default()
        },
    );
    let meta = engine.create_in(vec![folder.clone()]);
    assert_eq!(meta.pick.as_ref().map(|p| p.connector.as_str()), Some("c"));
    // Picked by hand on another account, over its line: the switch goes back to the project's.
    engine.set_pick(&meta.id, pick("a", "m"));
    engine.send(&meta.id, "hello".into());
    until(&mut rx, Duration::from_secs(20), replied).await;
    until(&mut rx, Duration::from_secs(20), idle).await;
    engine.send(&meta.id, "again".into());
    let evs = until(&mut rx, Duration::from_secs(20), replied).await;
    let to: Vec<String> = moves(&evs).into_iter().map(|m| m.1).collect();
    assert_eq!(to, ["c"]);
    assert_eq!(c.turn_asks().len(), 1);
    engine.shutdown();
}

/// A project tied to an account once its conversations are open: each moves to it at its next
/// turn (the calm line of a switch says so), the switch on or off; one whose user then picks
/// another account by hand stays there; untied, nothing more moves.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_project_tied_later_takes_its_open_conversations_at_their_next_turn() {
    let dir = tempfile::tempdir().unwrap();
    let a = Fake::new(ok("from a"));
    let b = Fake::new(ok("from b"));
    let (engine, mut rx) = engine(
        dir.path(),
        vec![
            ("a", ConnectorKind::AnthropicAccount, a.clone()),
            ("b", ConnectorKind::AnthropicAccount, b.clone()),
        ],
    );
    let folder = dir.path().join("work");
    std::fs::create_dir_all(&folder).unwrap();
    let first = engine.create_in(vec![folder.clone()]);
    let second = engine.create_in(vec![folder.clone()]);
    for m in [&first, &second] {
        engine.set_pick(&m.id, pick("a", "m"));
    }
    engine.send(&first.id, "hello".into());
    until(&mut rx, Duration::from_secs(20), replied).await;
    until(&mut rx, Duration::from_secs(20), idle).await;
    engine.set_project(
        &folder,
        alpaa_engine::projects::ProjectState {
            account: Some("b".into()),
            ..Default::default()
        },
    );
    // The second one's user picks the first account again by hand: it stays there.
    engine.set_pick(&second.id, pick("a", "m"));
    engine.send(&first.id, "again".into());
    let evs = until(&mut rx, Duration::from_secs(20), replied).await;
    assert_eq!(
        moves(&evs),
        [("a".into(), "b".into(), "the project's account".into())]
    );
    assert_eq!(
        b.turn_asks().len(),
        1,
        "the turn went to the project's account"
    );
    until(&mut rx, Duration::from_secs(20), idle).await;
    engine.send(&second.id, "here".into());
    let evs = until(&mut rx, Duration::from_secs(20), replied).await;
    assert!(
        moves(&evs).is_empty(),
        "a choice by hand after the tie wins"
    );
    assert_eq!(a.turn_asks().len(), 2);
    engine.shutdown();
}

/// One line of 90 % for every window by default: a week at 92 % leaves, named in the switch's
/// reason; an account's own threshold set from the settings stands for its five hours, and for
/// its week while the week follows them.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn one_line_for_every_window_and_an_accounts_own() {
    let dir = tempfile::tempdir().unwrap();
    seed_usage(dir.path(), &[("a", 0.5, 0.92), ("b", 0.1, 0.1)]);
    let a = Fake::new(ok("from a"));
    let (engine, mut rx) = engine(
        dir.path(),
        vec![
            ("a", ConnectorKind::AnthropicAccount, a.clone()),
            (
                "b",
                ConnectorKind::AnthropicAccount,
                Fake::new(ok("from b")),
            ),
        ],
    );
    engine.set_switch(true);
    assert_eq!(engine.config().switch.week_line, None);
    let first = engine.create();
    engine.send(&first.id, "hello".into());
    let evs = until(&mut rx, Duration::from_secs(20), replied).await;
    assert_eq!(
        moves(&evs),
        [("a".into(), "b".into(), "over:week:92:90".into())]
    );
    until(&mut rx, Duration::from_secs(20), idle).await;
    // Its own threshold at 95 %: the same week keeps the turn.
    engine.switch_change(alpaa_engine::setting_list::SwitchChange::Own {
        connector: "a".into(),
        pct: Some(95),
    });
    let second = engine.create();
    engine.set_pick(&second.id, pick("a", "m"));
    engine.send(&second.id, "again".into());
    let evs = until(&mut rx, Duration::from_secs(20), replied).await;
    assert!(moves(&evs).is_empty(), "92 % under its own 95 %");
    assert_eq!(a.turn_asks().len(), 1);
    engine.shutdown();
}

/// Every account over its lines, none with clearly more room: a key the user let in is the last
/// resort; one never let in is never taken.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_key_is_only_the_last_resort_the_user_let_in() {
    let dir = tempfile::tempdir().unwrap();
    seed_usage(dir.path(), &[("a", 0.95, 0.5), ("b", 0.97, 0.5)]);
    let never = Fake::new(ok("from the key never let in"));
    let key = Fake::new(ok("from the key"));
    let (engine, mut rx) = engine(
        dir.path(),
        vec![
            (
                "a",
                ConnectorKind::AnthropicAccount,
                Fake::new(ok("from a")),
            ),
            (
                "b",
                ConnectorKind::AnthropicAccount,
                Fake::new(ok("from b")),
            ),
            ("never", ConnectorKind::AnthropicApi, never.clone()),
            ("key", ConnectorKind::AnthropicApi, key.clone()),
        ],
    );
    engine.set_switch(true);
    engine.switch_change(alpaa_engine::setting_list::SwitchChange::Paid {
        connector: "key".into(),
        paid: true,
    });
    let meta = engine.create();
    engine.send(&meta.id, "hello".into());
    let evs = until(&mut rx, Duration::from_secs(20), replied).await;
    assert_eq!(
        moves(&evs),
        [("a".into(), "key".into(), "over:short:95:90".into())]
    );
    assert_eq!(
        (key.turn_asks().len(), never.calls.load(Ordering::SeqCst)),
        (1, 0)
    );
    engine.shutdown();
}

/// An account at its limit, the other's windows saying nothing: the switch never lands on it
/// blind; it reads it at once, and the read with room brings the waiting turn there.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_account_whose_windows_say_nothing_is_read_before_it_is_taken() {
    let dir = tempfile::tempdir().unwrap();
    seed_usage(dir.path(), &[("a", 0.5, 0.5)]);
    let b = Fake::new(ok("from b"));
    let (engine, mut rx) = engine(
        dir.path(),
        vec![
            (
                "a",
                ConnectorKind::AnthropicAccount,
                Fake::new(at_limit(3600)),
            ),
            ("b", ConnectorKind::AnthropicAccount, b.clone()),
        ],
    );
    let reads = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let counted = std::sync::Arc::clone(&reads);
    let reader: alpaa_engine::connect::PlanReader = std::sync::Arc::new(
        move |c: &alpaa_engine::config::ConnectorConfig,
              _: &alpaa_engine::config::Paths,
              _: Duration| {
            let room = c.id == "b";
            if room {
                counted.fetch_add(1, Ordering::SeqCst);
            }
            async move {
                room.then(|| {
                    Ok(alpaa_engine::connect::PlanLimits {
                        plan: None,
                        windows: vec![alpaa_core::Event::Window {
                            name: "five_hour".into(),
                            used: 0.2,
                            resets_in: Some(3600),
                        }],
                        offer: None,
                        resets: None,
                    })
                })
            }
            .boxed()
        },
    );
    engine.read_plans(reader);
    engine.set_switch(true);
    let meta = engine.create();
    engine.send(&meta.id, "hello".into());
    let evs = until(&mut rx, Duration::from_secs(20), replied).await;
    assert_eq!(moves(&evs).first().map(|m| m.1.as_str()), Some("b"));
    assert_eq!(b.turn_asks().len(), 1);
    assert!(
        reads.load(Ordering::SeqCst) >= 1,
        "b read before it was taken"
    );
    engine.shutdown();
}

/// A permanent model redirect replaces any matching model regardless of its account, even with
/// threshold-based auto-switch off, and leaves non-matching models untouched.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_permanent_redirect_moves_any_matching_turn_even_with_switch_off() {
    let dir = tempfile::tempdir().unwrap();
    let a = Fake::new(ok("from a"));
    let b = Fake::new(ok("from b"));
    let g = Fake::new(ok("from g"));
    let (engine, mut rx) = engine(
        dir.path(),
        vec![
            ("a", ConnectorKind::AnthropicAccount, a.clone()),
            ("b", ConnectorKind::AnthropicAccount, b.clone()),
            ("g", ConnectorKind::GoogleAccount, g.clone()),
        ],
    );
    assert!(!engine.config().switch.enabled);
    engine.redirect_change(alpaa_engine::redirect::RedirectChange::Add(
        alpaa_engine::redirect::ModelRedirect {
            from: "opus".into(),
            connector: "g".into(),
            model: "gemini-4-neon".into(),
            effort: None,
            enabled: true,
            more: toml::Table::new(),
        },
    ));
    let first = engine.create();
    engine.set_pick(&first.id, pick("b", "claude-opus-5"));
    engine.send(&first.id, "hello".into());
    let evs = until(&mut rx, Duration::from_secs(20), replied).await;
    assert_eq!(
        moves(&evs),
        [("b".into(), "g".into(), alpaa_engine::redirect::WHY.into())]
    );
    assert_eq!((b.turn_asks().len(), g.turn_asks().len()), (0, 1));
    assert_eq!(g.turn_asks()[0].pick.model, "gemini-4-neon");
    until(&mut rx, Duration::from_secs(20), idle).await;

    // A non-matching model on `a` stays untouched.
    let second = engine.create();
    engine.set_pick(&second.id, pick("a", "sonnet"));
    engine.send(&second.id, "stay".into());
    let evs = until(&mut rx, Duration::from_secs(20), replied).await;
    assert!(moves(&evs).is_empty());
    assert_eq!(a.turn_asks().len(), 1);
    engine.shutdown();
}

/// A sub-conversation started on a redirected model lands directly on the exact target account
/// and model without `started::account` picking another account of that provider, and tells the
/// parent that the user's redirect chose it.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_permanent_redirect_pins_a_subchats_exact_target_account() {
    let dir = tempfile::tempdir().unwrap();
    // g1 has an earlier week reset than g2, so `started::account` would pick g1 if it ran.
    seed_usage(dir.path(), &[("g1", 0.1, 0.1), ("g2", 0.1, 0.1)]);
    let said_tool = std::sync::Arc::new(parking_lot::Mutex::new(String::new()));
    let capture = std::sync::Arc::clone(&said_tool);
    let key = Fake::new(move |c: Call| {
        let capture = std::sync::Arc::clone(&capture);
        async move {
            let tools = c.ask.tools.clone().unwrap();
            let input = serde_json::json!({
                "title": "Child",
                "task": "Check it.",
                "connector": "claude",
                "model": "opus",
            });
            let ans = tools.call("start_chat".into(), input).await;
            *capture.lock() = ans.text;
            reply(&c.events, "launched")
        }
        .boxed()
    });
    let claude = Fake::new(ok("from claude"));
    let g1 = Fake::new(ok("from g1"));
    let g2 = Fake::new(ok("from g2"));
    let (engine, mut rx) = engine(
        dir.path(),
        vec![
            ("key", ConnectorKind::AnthropicApi, key),
            ("claude", ConnectorKind::AnthropicAccount, claude),
            ("g1", ConnectorKind::GoogleAccount, g1),
            ("g2", ConnectorKind::GoogleAccount, g2),
        ],
    );
    engine.redirect_change(alpaa_engine::redirect::RedirectChange::Add(
        alpaa_engine::redirect::ModelRedirect {
            from: "opus".into(),
            connector: "g2".into(),
            model: "gemini-4-neon".into(),
            effort: None,
            enabled: true,
            more: toml::Table::new(),
        },
    ));
    let parent = engine.create();
    engine.set_pick(&parent.id, pick("key", "claude-sonnet-5-5"));
    engine.send(&parent.id, "go".into());
    until(&mut rx, Duration::from_secs(20), |e| {
        matches!(e, EngineEvent::Turn { id, state: alpaa_engine::TurnState::Idle, .. } if id == &parent.id)
    })
    .await;
    let tool_reply = said_tool.lock().clone();
    assert!(
        tool_reply.contains("on g2 gemini-4-neon") && tool_reply.contains("model redirect"),
        "{tool_reply}"
    );
    let child = engine
        .conversations()
        .into_iter()
        .find(|m| m.launched_by.as_deref() == Some(parent.id.as_str()))
        .expect("child created");
    assert_eq!(
        child
            .pick
            .as_ref()
            .map(|p| (p.connector.as_str(), p.model.as_str())),
        Some(("g2", "gemini-4-neon"))
    );
    assert!(child.by_hand, "redirected child pins its target account");
    engine.shutdown();
}

/// When the target connector of a permanent redirect passes its usage threshold while auto-switch
/// is enabled, `decide` must not bounce to another connector whose moved model would immediately
/// redirect right back to the over-threshold connector.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn auto_switch_does_not_ping_pong_back_to_over_threshold_redirect_target() {
    let dir = tempfile::tempdir().unwrap();
    // `g` is over the 90% threshold (95%), while `c` is fresh (10%).
    seed_usage(dir.path(), &[("g", 0.95, 0.50), ("c", 0.10, 0.10)]);
    let g = Fake::new(ok("from g"));
    let c = Fake::new(ok("from c"));
    let (engine, mut rx) = engine(
        dir.path(),
        vec![
            ("g", ConnectorKind::GoogleAccount, g.clone()),
            ("c", ConnectorKind::AnthropicAccount, c.clone()),
        ],
    );
    engine.set_config(|cfg| {
        cfg.switch.enabled = true;
        cfg.switch.order = vec!["g".into(), "c".into()];
    });
    // Any Opus model on `c` redirects right back to `g / gemini-4-neon`.
    engine.redirect_change(alpaa_engine::redirect::RedirectChange::Add(
        alpaa_engine::redirect::ModelRedirect::new(
            "opus".into(),
            "g".into(),
            "gemini-4-neon".into(),
            None,
        ),
    ));
    let meta = engine.create();
    engine.set_pick(&meta.id, pick("g", "gemini-4-neon"));
    engine.send(&meta.id, "hello".into());
    until(&mut rx, Duration::from_secs(20), |e| {
        matches!(e, EngineEvent::Turn { id, state: alpaa_engine::TurnState::Idle, .. } if id == &meta.id)
    })
    .await;
    // Stayed on `g` without a phantom round-trip `g -> c -> g`.
    assert_eq!(g.turn_asks().len(), 1);
    assert_eq!(c.turn_asks().len(), 0);
    let after = engine
        .conversations()
        .into_iter()
        .find(|m| m.id == meta.id)
        .unwrap();
    assert!(
        after.marks.is_empty(),
        "no phantom bounce marks: {:?}",
        after.marks
    );
    engine.shutdown();
}
