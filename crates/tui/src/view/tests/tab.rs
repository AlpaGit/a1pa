//! The tab and the terminal's notifications: a turn sent from here says it waits for the user in
//! the tab, and calls the user back once while the terminal is away, never for a turn of another
//! interface, never while it is in focus.

use std::time::{Duration, Instant};

use alpaa_core::{Need, Question};
use alpaa_engine::lang::Lang;
use alpaa_engine::questions::{Asked, Set};
use alpaa_engine::{EngineEvent, TurnState};
use crossterm::event::KeyCode;

use super::agent::approval;
use super::in_lang;
use crate::app::tests::{app, key, type_text};
use crate::tab::Progress;

#[test]
fn a_turn_sent_from_here_calls_the_user_back_once_while_the_terminal_is_away() {
    in_lang(Lang::En, || {
        let mut a = app();
        a.port.notifications.set(true);
        a.term_calls = true;
        // A turn of conversation b, sent from another interface: never this terminal's.
        let ask = |a: &mut crate::app::App<_>, id: &str, n: &str| {
            a.apply(EngineEvent::Turn {
                id: id.into(),
                state: TurnState::Running,
                began: None,
            });
            a.apply(EngineEvent::Approval {
                id: id.into(),
                approval: approval(n, Need::Command, "cargo test"),
            });
        };
        a.term_focused = false;
        ask(&mut a, "b", "p0");
        let later = Instant::now() + Duration::from_secs(1);
        assert!(a.calls_due(later).is_empty(), "sent elsewhere");
        assert_eq!(a.tab().1, Progress::Off);

        type_text(&mut a, "Lance les tests");
        a.input(key(KeyCode::Enter));
        ask(&mut a, "a", "p1");
        // Told again by a relink: still one call.
        a.apply(EngineEvent::Approval {
            id: "a".into(),
            approval: approval("p1", Need::Command, "cargo test"),
        });
        assert_eq!(a.tab().1, Progress::Waiting);
        let later = Instant::now() + Duration::from_secs(1);
        let due = a.calls_due(later);
        assert_eq!(due.len(), 1, "{due:?}");
        assert_eq!(due[0].0, alpaa_engine::notify::words::asks());
        assert!(a.calls_due(later).is_empty(), "told once");

        // In focus: nothing calls.
        a.term_focused = true;
        ask(&mut a, "a", "p2");
        assert!(a.calls_due(later + Duration::from_secs(1)).is_empty());
    });
}

/// A decision the agent went on without still waits for the user's answer: it calls the user
/// back, while the tab, like the list's mark, says it waits only for a question that blocks.
#[test]
fn a_decision_the_agent_did_not_wait_on_calls_the_user_back() {
    in_lang(Lang::En, || {
        let mut a = app();
        a.port.notifications.set(true);
        a.term_calls = true;
        a.term_focused = false;
        let id = a.current.clone().unwrap();
        type_text(&mut a, "Rename the crate");
        a.input(key(KeyCode::Enter));
        let mut list = a.list.clone();
        let m = list.iter_mut().find(|m| m.id == id).unwrap();
        m.questions = vec![Set {
            n: 1,
            cli: false,
            from_cli: false,
            questions: vec![Asked {
                question: Question {
                    head: String::new(),
                    text: "Keep the old name as an alias?".into(),
                    context: String::new(),
                    choices: Vec::new(),
                    multi: false,
                    blocks: false,
                    secret: false,
                    closed: false,
                },
                answer: None,
                was: None,
            }],
            next: None,
            from: None,
        }];
        a.apply(EngineEvent::Conversations(list));
        let due = a.calls_due(Instant::now() + Duration::from_secs(1));
        assert_eq!(due.len(), 1, "{due:?}");
        assert_eq!(due[0].0, alpaa_engine::notify::words::asks());
        assert_ne!(a.tab().1, Progress::Waiting);
    });
}
