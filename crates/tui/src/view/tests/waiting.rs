//! The waiting line: the turn's verb and timer where the reply will be written, its letters lit
//! in turn in 24-bit colors and still otherwise; a long turn keeps its duration under its reply.

use alpaa_core::Kind;
use alpaa_engine::lang::Lang;
use alpaa_engine::{EngineEvent, TurnState};

use super::{draw, has, in_lang, show};
use crate::app::tests::{app, at, root};
use crate::theme::{self, Theme};

/// Until the reply's first whole words, the verb drawn for the turn and how long it has run; the
/// words take its place; once the turn is over, its duration stays under the reply.
#[test]
fn a_turn_waits_with_its_verb_and_keeps_its_duration() {
    in_lang(Lang::En, || {
        let mut a = app();
        a.apply(EngineEvent::Logged {
            id: "a".into(),
            roots: vec![root(2, Kind::User, "Et pour les tests ?")],
        });
        a.apply(EngineEvent::Turn {
            id: "a".into(),
            state: TurnState::Running,
            began: None,
        });
        a.now_ms = at(9) + 4_200;
        let verb = alpaa_engine::waiting::verb("a", 2);
        let (lines, _) = draw(&mut a, 80, 24);
        show("en 80x24 waiting", &lines);
        assert!(has(&lines, &format!("{verb}  4 s")), "{verb}");
        a.apply(EngineEvent::Delta {
            id: "a".into(),
            thought: false,
            text: "On teste chaque vue.\n\n".into(),
        });
        let (lines, _) = draw(&mut a, 80, 24);
        assert!(!has(&lines, verb));
        let mut reply = root(3, Kind::Agent, "On teste chaque vue.");
        reply.date = at(9) + 72_000;
        a.apply(EngineEvent::Logged {
            id: "a".into(),
            roots: vec![reply],
        });
        a.apply(EngineEvent::Turn {
            id: "a".into(),
            state: TurnState::Idle,
            began: None,
        });
        let (lines, _) = draw(&mut a, 80, 24);
        show("en 80x24 duration kept", &lines);
        let reply = lines
            .iter()
            .position(|l| l.contains("On teste chaque vue."));
        let kept = lines.iter().position(|l| l.trim() == "1 min 12");
        assert_eq!(kept, reply.map(|r| r + 1), "right under the reply");
    });
}

/// The letters are lit in turn with 24-bit colors; on a terminal's named colors, and when the
/// system asks for no animations, the verb stays still in the faint text's color.
#[test]
fn the_verb_shimmers_only_where_it_can() {
    in_lang(Lang::En, shimmers_only_where_it_can);
}

fn shimmers_only_where_it_can() {
    let roots = [root(2, Kind::User, "Et pour les tests ?")]
        .into_iter()
        .map(|r| (r.i, r))
        .collect();
    let spans = |frame, still| -> Vec<_> {
        let lines = crate::view::waiting::line("a", &roots, None, at(9), frame, still);
        lines[0]
            .spans
            .iter()
            .map(|s| (s.content.to_string(), s.style.fg))
            .collect()
    };
    let whole = |spans: Vec<(String, _)>| {
        spans
            .iter()
            .any(|(t, _)| t == alpaa_engine::waiting::verb("a", 2))
    };
    theme::set(Theme::own(true));
    let lit = spans(2, false);
    assert!(!whole(lit.clone()), "a letter at a time");
    // The verb's letters alone: the indent before them, the gap and the timer after.
    let letters = &lit[1..lit.len() - 2];
    assert!(
        letters.windows(2).any(|w| w[0].1 != w[1].1),
        "letters lit in turn"
    );
    assert_ne!(spans(2, false), spans(5, false), "the light moves on");
    assert!(whole(spans(2, true)), "still: the verb in one piece");
    theme::set(Theme::ansi());
    assert!(whole(spans(2, false)), "named colors: still");
}

/// Between two steps the turn keeps its verb and its timer goes on; in French, the French verb.
#[test]
fn the_verb_stays_between_two_steps_in_each_language() {
    in_lang(Lang::Fr, || {
        let mut a = app();
        a.apply(EngineEvent::Logged {
            id: "a".into(),
            roots: vec![root(2, Kind::User, "Et pour les tests ?")],
        });
        a.apply(EngineEvent::Turn {
            id: "a".into(),
            state: TurnState::Running,
            began: None,
        });
        a.now_ms = at(9) + 3_000;
        let verb = alpaa_engine::waiting::verb("a", 2);
        assert!(verb.ends_with("ant…"), "{verb}");
        let (before, _) = draw(&mut a, 80, 24);
        assert!(has(&before, &format!("{verb}  3 s")), "{verb}");
        a.apply(EngineEvent::Logged {
            id: "a".into(),
            roots: vec![
                root(3, Kind::Tool, r#"Read {"file_path":"src/sync.rs"}"#),
                root(4, Kind::Echo, "pub fn sync() {}"),
            ],
        });
        a.now_ms = at(9) + 75_000;
        let (after, _) = draw(&mut a, 80, 24);
        show("fr 80x24 waiting between two steps", &after);
        assert!(has(&after, &format!("{verb}  1 min 15")), "{verb}");
    });
}
