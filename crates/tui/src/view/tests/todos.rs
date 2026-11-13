//! The agent's own list in the turn at work: a card under what it writes, its step at work
//! standing for it, every step once unfolded (Ctrl+O); gone once the turn ends.

use alpaa_core::{Kind, Todo, TodoState};
use alpaa_engine::lang::Lang;
use alpaa_engine::{EngineEvent, TurnState};

use super::{ctrl, draw, has, in_lang, show};
use crate::app::tests::{app, root};

#[test]
fn the_agents_list_shows_its_step_at_work_then_every_step_until_the_turn_ends() {
    in_lang(Lang::En, || {
        let mut a = app();
        a.apply(EngineEvent::Logged {
            id: "a".into(),
            roots: vec![root(2, Kind::User, "Et pour les tests ?")],
        });
        let turn = |state| EngineEvent::Turn {
            id: "a".into(),
            state,
            began: None,
        };
        a.apply(turn(TurnState::Running));
        let step = |text: &str, state| Todo {
            text: text.into(),
            state,
            doing: None,
        };
        a.apply(EngineEvent::Todos {
            id: "a".into(),
            todos: vec![
                step("Read the parser", TodoState::Done),
                Todo {
                    doing: Some("Fixing the empty input".into()),
                    ..step("Fix the empty input", TodoState::Doing)
                },
                step("Run the tests", TodoState::Pending),
            ],
        });
        let (lines, _) = draw(&mut a, 80, 24);
        show("en 80x24 todos", &lines);
        assert!(has(&lines, "Tasks, 1 of 3"));
        assert!(
            has(&lines, "[*] Fixing the empty input"),
            "the step at work in its words at work"
        );
        assert!(has(&lines, "Ctrl+O"), "the key that unfolds it");
        assert!(!has(&lines, "Run the tests"), "folded to the step at work");
        a.input(ctrl('o'));
        let (lines, _) = draw(&mut a, 80, 24);
        show("en 80x24 todos unfolded", &lines);
        assert!(has(&lines, "[x] Read the parser"));
        assert!(has(&lines, "[ ] Run the tests"));
        a.apply(turn(TurnState::Idle));
        let (lines, _) = draw(&mut a, 80, 24);
        assert!(!has(&lines, "Tasks, "), "the list is the turn's");
    });
}
