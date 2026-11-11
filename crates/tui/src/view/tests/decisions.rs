//! The agent's questions in the terminal: their card under the thread, their dialog opened by
//! Tab, a choice taken by the keys, the user's own words, every recommendation at once, a
//! question answered on its own changed, and the Auto mode switched.

use alpaa_core::{Answer, Choice, Question};
use alpaa_engine::EngineEvent;
use alpaa_engine::lang::Lang;
use alpaa_engine::questions::{Asked, Set, Taken};
use crossterm::event::KeyCode;

use super::{draw, has, in_lang, key, show};
use crate::app::tests::{FakePort, app, type_text};
use crate::app::{App, Overlay};

fn choice(label: &str, recommended: bool) -> Choice {
    Choice {
        label: label.into(),
        detail: String::new(),
        recommended,
    }
}

/// The fixture's first conversation with two questions waiting (one the agent waits on, one that
/// takes several), one taken on its own, and a next step.
fn asked() -> App<FakePort> {
    let mut a = app();
    let mut list = a.list.clone();
    let publish = Question {
        head: String::new(),
        text: "Publish version 2.4 now?".into(),
        context: "The tests pass; it goes to 3,200 users.".into(),
        choices: vec![choice("Publish now", true), choice("Wait", false)],
        multi: false,
        blocks: true,
        secret: false,
        closed: false,
    };
    let checks = Question {
        head: "Checks".into(),
        text: "Which checks join the CI?".into(),
        context: String::new(),
        choices: vec![
            choice("fmt", true),
            choice("clippy", true),
            choice("slow tests", false),
        ],
        multi: true,
        blocks: false,
        secret: false,
        closed: false,
    };
    let alias = Question {
        head: String::new(),
        text: "Keep the old name as an alias?".into(),
        context: String::new(),
        choices: vec![choice("For a year", true), choice("No", false)],
        multi: false,
        blocks: false,
        secret: false,
        closed: false,
    };
    let open = |q| Asked {
        question: q,
        answer: None,
        was: None,
    };
    // Tied to a folder: "Always" is offered on the answer taken.
    list[0].folders = vec![std::path::PathBuf::from("C:/work/app")];
    list[0].questions = vec![Set {
        n: 1,
        cli: false,
        from_cli: false,
        questions: vec![
            open(publish),
            open(checks),
            Asked {
                question: alias,
                answer: Some(Taken {
                    answer: Answer::Picked(vec![0]),
                    auto: true,
                    told: true,
                }),
                was: None,
            },
        ],
        next: Some("run the integration tests".into()),
        from: None,
    }];
    a.apply(EngineEvent::Conversations(list));
    a
}

#[test]
fn questions_are_answered_from_their_dialog() {
    in_lang(Lang::En, || {
        let mut a = asked();
        let id = a.current.clone().unwrap();
        let (lines, _) = draw(&mut a, 120, 40);
        show("En 120x40 decisions card", &lines);
        assert!(has(&lines, "Decisions (2)") && has(&lines, "Tab: answer"));
        assert!(has(&lines, "Taken on its own: For a year (recommended)"));
        a.input(key(KeyCode::Tab));
        assert!(matches!(a.overlay, Some(Overlay::Decisions(_))));
        let (lines, _) = draw(&mut a, 120, 40);
        show("En 120x40 decisions dialog", &lines);
        assert!(has(&lines, "Publish now (recommended)") && has(&lines, "[x] fmt"));
        // What the agent does meanwhile, as `ask` told it; "Always" beside "Change".
        assert!(has(&lines, "Meanwhile, the agent goes with: fmt, clippy"));
        assert!(has(&lines, "Change") && has(&lines, "Always"));
        // The first choice of the first question: Enter takes it.
        a.input(key(KeyCode::Enter));
        assert!(
            a.port
                .took(&format!("answer_question {id} 1 0 Picked([0])"))
        );
        // The one that takes several: its recommended choices picked, a third added.
        a.input(key(KeyCode::Down));
        a.input(key(KeyCode::Right));
        a.input(key(KeyCode::Right));
        a.input(key(KeyCode::Char(' ')));
        a.input(key(KeyCode::Enter));
        assert!(
            a.port
                .took(&format!("answer_question {id} 1 1 Picked([0, 1, 2])"))
        );
        // "Other…": the user's own words.
        a.input(key(KeyCode::Up));
        for _ in 0..2 {
            a.input(key(KeyCode::Right));
        }
        a.input(key(KeyCode::Enter));
        type_text(&mut a, "next week");
        let (lines, _) = draw(&mut a, 80, 24);
        show("En 80x24 decisions own words", &lines);
        a.input(key(KeyCode::Enter));
        assert!(
            a.port
                .took(&format!("answer_question {id} 1 0 Own(\"next week\")"))
        );
        // The one taken on its own: changed; then the next step, Accept all, the Auto mode.
        a.input(key(KeyCode::Down));
        a.input(key(KeyCode::Down));
        a.input(key(KeyCode::Enter));
        assert!(a.port.took(&format!("change_question {id} 1 2")));
        // "Always", to its right: the rule written, then offered back a moment.
        a.input(key(KeyCode::Right));
        a.input(key(KeyCode::Enter));
        assert!(a.port.took(&format!("always {id} 1 2")));
        let rule = alpaa_engine::questions::always::Rule {
            path: "C:/work/app/AGENTS.md".into(),
            line: "- When asked \"Keep the old name as an alias?\": For a year.".into(),
            inserted: "- When asked \"Keep the old name as an alias?\": For a year.\n".into(),
            at: 0,
            replaced: None,
            made_file: true,
        };
        a.handle(crate::port::Msg::Always(Ok(rule)));
        let (lines, _) = draw(&mut a, 120, 40);
        show("En 120x40 decisions always", &lines);
        assert!(has(&lines, "Written in AGENTS.md"));
        assert!(a.undo());
        assert!(
            a.port
                .took("always undo - When asked \"Keep the old name as an alias?\": For a year.")
        );
        a.input(key(KeyCode::Down));
        a.input(key(KeyCode::Down));
        a.input(key(KeyCode::Enter));
        assert!(a.port.took(&format!("accept_questions {id} [1]")));
        a.input(key(KeyCode::Down));
        a.input(key(KeyCode::Enter));
        assert!(a.port.took(&format!("auto_answers {id} Some(true)")));
    });
    in_lang(Lang::Fr, || {
        let mut a = asked();
        a.input(key(KeyCode::Tab));
        let (lines, _) = draw(&mut a, 80, 24);
        show("Fr 80x24 decisions dialog", &lines);
        assert!(has(&lines, "Décisions (2)"));
    });
}
