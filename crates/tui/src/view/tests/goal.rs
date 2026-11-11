//! The conversation's goal in the dock above the composer: its objective and its state, the same
//! words as the window's; `/goal` sends the command, a clear is offered back; alone, it opens the
//! goal's dialog, whose rows set the limit and act; a blocked goal waits for the user in the
//! list.

use alpaa_engine::EngineEvent;
use alpaa_engine::goal::{Goal, GoalState};
use alpaa_engine::lang::Lang;

use crossterm::event::KeyCode;

use super::{draw, has, in_lang, key, show};
use crate::app::tests::{app, meta};

fn goal(state: GoalState, round: u32, why: Option<&str>) -> Goal {
    serde_json::from_value(serde_json::json!({
        "id": 1, "by": "user", "text": "add a function and a passing test", "state": state,
        "round": round, "at": 1, "why": why,
    }))
    .expect("a goal")
}

fn with_goal(a: &mut crate::app::App<crate::app::tests::FakePort>, g: Goal) {
    let mut m = meta("a", "Architecture du flux d'événements", 1);
    m.goal = Some(g);
    a.apply(EngineEvent::Conversations(vec![m]));
}

#[test]
fn the_goal_shows_in_the_dock_with_its_state() {
    for (lang, name) in [(Lang::Fr, "fr"), (Lang::En, "en")] {
        in_lang(lang, || {
            let mut a = app();
            with_goal(&mut a, goal(GoalState::On, 2, None));
            for (w, h) in [(80, 24), (120, 40)] {
                let (lines, _) = draw(&mut a, w, h);
                show(&format!("{name} {w}x{h} goal on"), &lines);
                let state = if lang == Lang::Fr {
                    "tour 2"
                } else {
                    "round 2"
                };
                assert!(
                    has(&lines, "add a function and a passing test"),
                    "{lines:#?}"
                );
                assert!(has(&lines, state), "{lines:#?}");
            }
            with_goal(&mut a, goal(GoalState::Blocked, 3, Some("the API key")));
            let (lines, _) = draw(&mut a, 120, 40);
            show(&format!("{name} 120x40 goal blocked"), &lines);
            let blocked = if lang == Lang::Fr {
                "Bloqué : the API key"
            } else {
                "Blocked: the API key"
            };
            assert!(has(&lines, blocked), "{lines:#?}");
        });
    }
}

#[test]
fn a_cleared_goal_is_offered_back() {
    in_lang(Lang::Fr, || {
        let mut a = app();
        let g = goal(GoalState::Paused, 1, None);
        with_goal(&mut a, g.clone());
        a.goal_command("clear");
        assert!(a.port.took("goal a clear"));
        let (lines, _) = draw(&mut a, 80, 24);
        show("fr 80x24 goal cleared", &lines);
        assert!(has(&lines, "Objectif effacé"), "{lines:#?}");
        assert!(a.undo());
        assert!(a.port.took("goal back a true"));
    });
}

#[test]
fn the_goals_dialog_shows_it_whole_and_acts() {
    for (lang, name) in [(Lang::Fr, "fr"), (Lang::En, "en")] {
        in_lang(lang, || {
            let mut a = app();
            let mut g = goal(GoalState::On, 2, Some("the test is not written yet"));
            g.next = Some("write the test".into());
            with_goal(&mut a, g);
            a.goal_command("");
            for (w, h) in [(80, 24), (120, 40)] {
                let (lines, _) = draw(&mut a, w, h);
                show(&format!("{name} {w}x{h} goal dialog"), &lines);
                assert!(has(&lines, "write the test"), "{lines:#?}");
                assert!(has(&lines, "the test is not written yet"), "{lines:#?}");
            }
            // The limit, with the arrow: ten rounds.
            a.input(key(KeyCode::Right));
            assert!(
                a.port
                    .took("goal limit a Some(Limit { rounds: Some(10), minutes: None })"),
                "{:?}",
                a.port.calls
            );
            // Pause, the row under it.
            a.input(key(KeyCode::Down));
            a.input(key(KeyCode::Enter));
            assert!(a.port.took("goal a pause"), "{:?}", a.port.calls);
            assert!(a.overlay.is_some(), "it stays open on its new state");
            // The goal gone (met and said): the dialog goes with it.
            a.apply(EngineEvent::Conversations(vec![meta(
                "a",
                "Architecture du flux d'événements",
                1,
            )]));
            assert!(a.overlay.is_none());
        });
    }
}

#[test]
fn a_blocked_goal_waits_for_the_user_in_the_list() {
    in_lang(Lang::Fr, || {
        let mut a = app();
        with_goal(&mut a, goal(GoalState::Blocked, 1, Some("the API key")));
        let (lines, _) = draw(&mut a, 120, 40);
        show("fr 120x40 goal blocked list", &lines);
        let row = lines
            .iter()
            .find(|l| l.contains("Architecture du flux"))
            .expect("its row");
        assert!(row.contains('\u{25b3}'), "{row}");
    });
}
