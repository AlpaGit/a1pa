//! A side question in its dialog: asked, answered as the engine streams it, brought back,
//! cleared and put back; a question without an answer comes back to the field, saying why.

use alpaa_engine::EngineEvent;
use alpaa_engine::lang::Lang;
use alpaa_engine::side::{Aside, SideFailure, SideUpdate};
use crossterm::event::KeyCode;

use super::{ctrl, draw, has, in_lang, key, show};
use crate::app::Overlay;
use crate::app::tests::{app, type_text};

fn told(a: &mut crate::app::App<crate::app::tests::FakePort>, update: SideUpdate) {
    let id = a.current.clone().unwrap_or_default();
    a.apply(EngineEvent::Side { id, update });
}

fn aside(q: &str, a: &str, at: i64) -> Aside {
    Aside {
        q: q.into(),
        a: a.into(),
        at,
    }
}

#[test]
fn a_side_question_is_asked_answered_and_brought_back_from_its_dialog() {
    in_lang(Lang::Fr, || {
        let mut a = app();
        a.run(crate::app::Action::SideChat);
        assert!(matches!(a.overlay, Some(Overlay::Side(_))));
        assert_eq!(a.port.count("side "), 1, "the side chat asked as kept");
        let (lines, _) = draw(&mut a, 80, 24);
        show("fr 80x24 side chat empty", &lines);
        assert!(has(&lines, "Question à côté"), "{lines:#?}");
        assert!(has(&lines, "elle n'en garde rien"), "{lines:#?}");

        type_text(&mut a, "Quel jour déjà ?");
        a.input(key(KeyCode::Enter));
        assert!(a.port.took("side a Ask(\"Quel jour déjà ?\")"));
        told(
            &mut a,
            SideUpdate::Kept(vec![aside("Quel jour déjà ?", "", 1)]),
        );
        let (lines, _) = draw(&mut a, 80, 24);
        assert!(has(&lines, "Réponse en cours"), "{lines:#?}");
        assert!(has(&lines, "Esc arrêter"), "{lines:#?}");
        told(
            &mut a,
            SideUpdate::Text {
                at: 1,
                text: "Le **jeudi**, comme".into(),
            },
        );
        let (lines, _) = draw(&mut a, 80, 24);
        assert!(has(&lines, "Le jeudi, comme"), "{lines:#?}");
        // Ctrl+C, as Escape, stops what is written: never the app, and the dialog stays.
        a.input(ctrl('c'));
        assert!(a.port.took("side a Stop"));
        assert!(!a.quit);
        assert!(matches!(a.overlay, Some(Overlay::Side(_))));
        told(
            &mut a,
            SideUpdate::Kept(vec![aside(
                "Quel jour déjà ?",
                "Le **jeudi**, comme convenu.",
                1,
            )]),
        );
        let (lines, _) = draw(&mut a, 80, 24);
        show("fr 80x24 side chat answered", &lines);
        assert!(has(&lines, "Ctrl+R ramener"), "{lines:#?}");
        a.input(ctrl('r'));
        assert!(
            a.port.took("side a Bring"),
            "Ctrl+R brings back, never reconnects here"
        );

        // A question asked here without an answer: back in the field, and why; one another front
        // end asked stays there.
        type_text(&mut a, "Et l'heure ?");
        a.input(key(KeyCode::Enter));
        told(
            &mut a,
            SideUpdate::Back {
                question: "Ailleurs ?".into(),
                why: None,
            },
        );
        told(
            &mut a,
            SideUpdate::Back {
                question: "Et l'heure ?".into(),
                why: Some(SideFailure::Down),
            },
        );
        let (lines, _) = draw(&mut a, 80, 24);
        assert!(has(&lines, "› Et l'heure ?"), "{lines:#?}");
        assert!(!has(&lines, "Ailleurs"), "{lines:#?}");
        assert!(has(&lines, "Pas de réponse pour le moment"), "{lines:#?}");

        // Cleared at once, put back a moment after.
        a.input(ctrl('l'));
        assert!(a.port.took("side a Clear"));
        told(&mut a, SideUpdate::Kept(Vec::new()));
        let (lines, _) = draw(&mut a, 80, 24);
        assert!(has(&lines, "Ctrl+Z annuler"), "{lines:#?}");
        a.input(ctrl('z'));
        assert!(a.port.took("side a Restore"));
        assert_eq!(a.port.count("side a Restore"), 1);
        a.input(ctrl('z'));
        assert_eq!(a.port.count("side a Restore"), 1, "undone once");

        a.input(key(KeyCode::Esc));
        assert!(a.overlay.is_none(), "Escape closes when nothing is written");
    });
}

/// More exchanges than the dialog holds: the latest show, the arrows scroll up to the first and
/// back; a question asked shows the end again.
#[test]
fn a_long_side_chat_scrolls_in_its_dialog() {
    in_lang(Lang::En, || {
        let mut a = app();
        a.run(crate::app::Action::SideChat);
        let kept = (1..=12)
            .map(|k| aside(&format!("Question {k}?"), &format!("Answer {k}."), k))
            .collect();
        told(&mut a, SideUpdate::Kept(kept));
        let (lines, _) = draw(&mut a, 80, 24);
        assert!(has(&lines, "Answer 12."), "{lines:#?}");
        assert!(!has(&lines, "Question 1?"), "{lines:#?}");
        for _ in 0..60 {
            a.input(key(KeyCode::Up));
        }
        let (lines, _) = draw(&mut a, 80, 24);
        assert!(has(&lines, "Question 1?"), "{lines:#?}");
        assert!(!has(&lines, "Answer 12."), "{lines:#?}");
        // At the first line, one key down moves at once (the keys never went past it).
        a.input(key(KeyCode::Down));
        let (lines, _) = draw(&mut a, 80, 24);
        assert!(!has(&lines, "Question 1?"), "{lines:#?}");
        type_text(&mut a, "One more?");
        a.input(key(KeyCode::Enter));
        let (lines, _) = draw(&mut a, 80, 24);
        assert!(has(&lines, "Answer 12."), "{lines:#?}");
    });
}

#[test]
fn a_side_chat_in_english_wide() {
    in_lang(Lang::En, || {
        let mut a = app();
        a.run(crate::app::Action::SideChat);
        told(
            &mut a,
            SideUpdate::Kept(vec![
                aside("Which day again?", "Thursday, as agreed.", 1),
                aside("And the hour?", "", 2),
            ]),
        );
        told(&mut a, SideUpdate::Settling { at: 2 });
        let (lines, _) = draw(&mut a, 120, 40);
        show("en 120x40 side chat settling", &lines);
        assert!(has(&lines, "Reading the conversation"), "{lines:#?}");
        assert!(has(&lines, "Thursday, as agreed."), "{lines:#?}");
    });
}
