//! Alt+M and Alt+Shift+M go round the conversation's recent models, read from its marks.

use alpaa_engine::marks::Mark;
use crossterm::event::{Event, KeyCode, KeyEvent, KeyModifiers};

use super::tests::{app, pick};

fn alt_m(shift: bool) -> Event {
    let mods = if shift {
        KeyModifiers::ALT | KeyModifiers::SHIFT
    } else {
        KeyModifiers::ALT
    };
    Event::Key(KeyEvent::new(KeyCode::Char('m'), mods))
}

#[test]
fn alt_m_goes_round_the_recent_models_and_back() {
    let mut app = app();
    // The conversation went from OpenAI to Claude: going back offers OpenAI.
    let mark = |from: (&str, &str), to: (&str, &str)| Mark {
        at: 1,
        from: (from.0.into(), from.1.into()),
        to: (to.0.into(), to.1.into()),
        why: String::new(),
    };
    app.list[0].pick = Some(pick("claude", "claude-opus-5-5"));
    app.list[0].marks = vec![mark(
        ("openai", "gpt-6-luna"),
        ("claude", "claude-opus-5-5"),
    )];
    assert!(app.actions().contains(&super::overlay::Action::NextModel));
    app.input(alt_m(false));
    assert!(app.port.took("pick a openai/gpt-6-luna"));
    // The engine says the pick changed; another press goes back round.
    app.list[0].pick = Some(pick("openai", "gpt-6-luna"));
    app.input(alt_m(true));
    assert!(app.port.took("pick a claude/claude-opus-5-5"));
}

#[test]
fn without_another_model_alt_m_does_nothing() {
    let mut app = app();
    app.list[0].pick = Some(pick("claude", "claude-opus-5-5"));
    app.input(alt_m(false));
    assert_eq!(app.port.count("pick "), 0);
    assert!(!app.actions().contains(&super::overlay::Action::NextModel));
}
