//! Finished turns folded (the setting "Thread", `alpaa_engine::fold`): a turn reads as its
//! message and its final reply, one quiet line in place of what lies between them; Ctrl+O shows
//! every turn whole; the turn at work stays whole, and one that ended in front of the reader too
//! until the conversation shows again.

use alpaa_core::Kind;
use alpaa_engine::fold::ThreadView;
use alpaa_engine::lang::Lang;
use alpaa_engine::{EngineEvent, TurnState};

use super::agent::coding;
use super::{ctrl, draw, has, in_lang, show};
use crate::app::tests::root;

#[test]
fn a_finished_turn_reads_as_its_message_and_its_final_reply() {
    in_lang(Lang::Fr, || {
        let mut a = coding(alpaa_core::Mode::Full);
        a.apply(EngineEvent::Messages {
            id: "a".into(),
            from: 2,
            roots: vec![
                root(2, Kind::User, "Corrige le test du parser."),
                root(3, Kind::Tool, r#"Read {"file_path":"/w/src/parse.rs"}"#),
                root(4, Kind::Echo, "fn parse() {}"),
                root(5, Kind::Agent, "Je regarde le parser d'abord."),
                root(6, Kind::Tool, r#"Bash {"command":"cargo test"}"#),
                root(7, Kind::Echo, "ok"),
                root(8, Kind::Agent, "C'est corrigé, les tests passent."),
                root(9, Kind::User, "Merci."),
                root(10, Kind::Agent, "Avec plaisir."),
            ],
        });
        let (lines, _) = draw(&mut a, 80, 40);
        assert!(has(&lines, "Je regarde le parser"), "full: {lines:#?}");

        a.run(crate::app::Action::ThreadTurns);
        assert_eq!(a.thread_view, ThreadView::Turns, "at once");
        assert!(a.port.took("thread view Turns"));
        let (lines, _) = draw(&mut a, 80, 40);
        show("fr 80x40 a finished turn folded", &lines);
        assert!(has(&lines, "Corrige le test du parser."), "{lines:#?}");
        assert!(has(&lines, "Voir le détail du tour (Ctrl+O)"), "{lines:#?}");
        assert!(!has(&lines, "Je regarde le parser"), "{lines:#?}");
        assert!(
            has(&lines, "C'est corrigé, les tests passent."),
            "{lines:#?}"
        );
        assert!(has(&lines, "Avec plaisir."), "{lines:#?}");

        a.input(ctrl('o'));
        let (lines, _) = draw(&mut a, 80, 40);
        assert!(has(&lines, "Je regarde le parser"), "whole: {lines:#?}");
        assert!(!has(&lines, "Voir le détail du tour"), "{lines:#?}");
        a.input(ctrl('o'));

        // A turn at work stays whole, and once it ends in front of the reader too.
        a.apply(EngineEvent::Messages {
            id: "a".into(),
            from: 11,
            roots: vec![
                root(11, Kind::User, "Et le lexer ?"),
                root(12, Kind::Agent, "Je lis le lexer."),
                root(13, Kind::Tool, r#"Read {"file_path":"/w/src/lex.rs"}"#),
                root(14, Kind::Echo, "fn lex() {}"),
            ],
        });
        a.apply(EngineEvent::Turn {
            id: "a".into(),
            state: TurnState::Running,
            began: None,
        });
        draw(&mut a, 80, 40);
        // Its reply in while it still works: it would fold, were it not at work.
        a.apply(EngineEvent::Messages {
            id: "a".into(),
            from: 15,
            roots: vec![root(15, Kind::Agent, "Le lexer va bien.")],
        });
        let (lines, _) = draw(&mut a, 80, 40);
        assert!(has(&lines, "Je lis le lexer."), "at work: {lines:#?}");
        assert!(
            !has(&lines, "Je regarde le parser"),
            "an earlier turn still folds: {lines:#?}"
        );
        a.apply(EngineEvent::Turn {
            id: "a".into(),
            state: TurnState::Idle,
            began: None,
        });
        let (lines, _) = draw(&mut a, 80, 40);
        assert!(has(&lines, "Je lis le lexer."), "ended here: {lines:#?}");
        // Shown again: it folds.
        a.select("b");
        a.select("a");
        let (lines, _) = draw(&mut a, 80, 40);
        assert!(!has(&lines, "Je lis le lexer."), "shown again: {lines:#?}");
        assert!(has(&lines, "Le lexer va bien."), "{lines:#?}");
    });
}
