//! A conversation's wake-ups (`alpaa_engine::wake`): set by `/wake`, one quiet line each in the
//! dock, stopped from the palette and brought back by Ctrl+Z.

use alpaa_engine::lang::Lang;
use crossterm::event::KeyCode;

use super::{ctrl, draw, has, in_lang, key, show};
use crate::app::tests::{app, root, type_text};

#[test]
fn a_wake_up_is_set_shown_stopped_and_brought_back() {
    in_lang(Lang::Fr, || {
        let mut a = app();
        type_text(&mut a, "/reveil toutes les 10 min 3 fois Regarde la CI");
        a.input(key(KeyCode::Enter));
        assert!(
            a.port.took("wake a toutes les 10 min 3 fois Regarde la CI"),
            "{:?}",
            a.port.calls.borrow()
        );
        // As the engine tells it back.
        let wake = alpaa_engine::wake::Wake {
            name: "Regarde la CI".into(),
            every: alpaa_engine::wake::Every::Minutes(10),
            text: "Regarde la CI".into(),
            left: None,
            until: None,
            next: alpaa_engine::conversations::now_ms() + 600_000,
            waiting: false,
            late: false,
            paused: false,
        };
        a.list
            .iter_mut()
            .find(|m| m.id == "a")
            .unwrap()
            .wakes
            .push(wake);
        let (lines, _) = draw(&mut a, 80, 24);
        show("fr 80x24 a wake-up over the field", &lines);
        assert!(
            has(&lines, "Réveil « Regarde la CI » toutes les 10 min"),
            "{lines:#?}"
        );
        a.input(ctrl('k'));
        type_text(&mut a, "Arrêter le réveil");
        a.input(key(KeyCode::Enter));
        assert!(
            a.port.took("unwake a Regarde la CI"),
            "{:?}",
            a.port.calls.borrow()
        );
        a.input(ctrl('z'));
        assert!(
            a.port.took("put wake a 0 Regarde la CI"),
            "{:?}",
            a.port.calls.borrow()
        );
    });
}

/// The message a wake-up brings back reads as one quiet line with its name, its instruction under
/// it once the steps unfold (Ctrl+O), never the words written for the model.
#[test]
fn a_wake_up_that_came_back_reads_as_one_line() {
    in_lang(Lang::En, || {
        let mut a = app();
        let wake = alpaa_engine::wake::Wake {
            name: "Look at the CI".into(),
            every: alpaa_engine::wake::Every::Minutes(10),
            text: "Look at the CI, and fix what fails.".into(),
            left: Some(2),
            until: None,
            next: 0,
            waiting: false,
            late: false,
            paused: false,
        };
        let said = alpaa_engine::wake::prompt::message(&wake);
        a.apply(alpaa_engine::EngineEvent::Messages {
            id: "a".into(),
            from: 2,
            roots: vec![
                root(2, alpaa_core::Kind::Work, &said),
                root(3, alpaa_core::Kind::Agent, "The CI passes now."),
            ],
        });
        let (lines, _) = draw(&mut a, 120, 40);
        assert!(
            has(&lines, "Wake-up \u{201c}Look at the CI\u{201d}"),
            "{lines:#?}"
        );
        assert!(!has(&lines, "is due"), "{lines:#?}");
        a.input(ctrl('o'));
        let (lines, _) = draw(&mut a, 120, 40);
        show("en 120x40 a wake-up that came back, unfolded", &lines);
        assert!(has(&lines, "and fix what fails."), "{lines:#?}");
    });
}

/// A wake-up is paused from the palette, said paused on its line, and listed with the tasks:
/// its conversation named, paused or resumed by P, stopped by Delete.
#[test]
fn a_wake_up_is_paused_and_listed_with_the_tasks() {
    in_lang(Lang::Fr, || {
        let mut a = app();
        let wake = alpaa_engine::wake::Wake {
            name: "ci".into(),
            every: alpaa_engine::wake::Every::Minutes(10),
            text: "Regarde la CI".into(),
            left: None,
            until: None,
            next: alpaa_engine::conversations::now_ms() + 600_000,
            waiting: false,
            late: false,
            paused: false,
        };
        let m = a.list.iter_mut().find(|m| m.id == "a").unwrap();
        m.title = "Le build".into();
        m.wakes.push(wake);
        a.input(ctrl('k'));
        type_text(&mut a, "Mettre en pause le réveil");
        a.input(key(KeyCode::Enter));
        assert!(
            a.port.took("pause wake a ci true"),
            "{:?}",
            a.port.calls.borrow()
        );
        // As the engine tells it back.
        a.list.iter_mut().find(|m| m.id == "a").unwrap().wakes[0].paused = true;
        let (lines, _) = draw(&mut a, 80, 24);
        assert!(has(&lines, "toutes les 10 min (en pause)"), "{lines:#?}");
        a.input(ctrl('k'));
        type_text(&mut a, "Tâches planifiées et réveils");
        a.input(key(KeyCode::Enter));
        let (lines, _) = draw(&mut a, 120, 40);
        show("fr 120x40 a paused wake-up with the tasks", &lines);
        assert!(has(&lines, "(en pause), dans « Le build »"), "{lines:#?}");
        a.input(key(KeyCode::Char('p')));
        assert!(a.port.took("pause wake a ci false"));
        a.input(key(KeyCode::Delete));
        assert!(a.port.took("unwake a ci"), "{:?}", a.port.calls.borrow());
    });
}
