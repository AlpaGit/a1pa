//! A turn's steps unfolded with Ctrl+O, as the window unfolds them on a click: each call, then
//! what the calls changed, file by file.

use alpaa_core::{Kind, Mode};
use alpaa_engine::lang::Lang;
use alpaa_engine::{EngineEvent, TurnState};

use super::agent::coding;
use super::{ctrl, draw, has, in_lang, show};
use crate::app::Action;
use crate::app::App;
use crate::app::tests::{FakePort, root};

/// The coding fixture, its folder written the same on every system.
fn in_folder() -> App<FakePort> {
    let mut a = coding(Mode::Full);
    let mut list = a.list.clone();
    list[0].folders = vec!["/work/a1pa".into()];
    a.apply(EngineEvent::Conversations(list));
    a
}

/// A coding turn that changed two files and read one: folded, one line; unfolded, a line per
/// call, then each file changed with its counts and its lines; folded again, one line. A turn
/// that changed nothing shows its calls alone. A path out of the folder keeps its end.
#[test]
fn a_coding_turn_unfolds_into_its_calls_and_what_they_changed() {
    in_lang(Lang::Fr, || {
        let mut a = in_folder();
        let far = "C:/Users/someone/projects/another/deeply/nested/folder/of/theirs/notes.md";
        let write = format!(r#"Write {{"file_path":"{far}","content":"un\ndeux"}}"#);
        a.apply(EngineEvent::Messages {
            id: "a".into(),
            from: 2,
            roots: vec![
                root(2, Kind::User, "Corrige le test"),
                root(3, Kind::Tool, r#"Read {"file_path":"/work/a1pa/src/a.rs"}"#),
                root(4, Kind::Echo, "fn a() {}"),
                root(
                    5,
                    Kind::Tool,
                    r#"Edit {"file_path":"/work/a1pa/src/a.rs","old_string":"fn a() {}","new_string":"fn a() {\n    1\n}"}"#,
                ),
                root(6, Kind::Echo, "The file has been updated."),
                root(7, Kind::Tool, &write),
                root(8, Kind::Echo, "File created."),
                root(9, Kind::Agent, "C'est corrigé."),
                root(10, Kind::User, "Lance les tests"),
                root(11, Kind::Tool, r#"Bash {"command":"cargo test"}"#),
            ],
        });
        a.apply(EngineEvent::Turn {
            id: "a".into(),
            state: TurnState::Running,
            began: None,
        });
        let (lines, _) = draw(&mut a, 80, 40);
        assert!(
            has(&lines, "1 fichier lu, 2 fichiers modifiés"),
            "{lines:#?}"
        );
        assert!(!has(&lines, "Lecture"), "folded: {lines:#?}");
        assert!(a.actions().contains(&Action::UnfoldSteps));

        a.input(ctrl('o'));
        let (lines, _) = draw(&mut a, 80, 40);
        show("fr 80x40 coding steps unfolded", &lines);
        assert!(has(&lines, "Lecture : /work/a1pa/src/a.rs"), "{lines:#?}");
        assert!(
            has(&lines, "Commande : cargo test (en cours)"),
            "{lines:#?}"
        );
        // The file in the folder from it, its counts; the one out of it cut from its start.
        assert!(has(&lines, "src/a.rs +3 \u{2212}1"), "{lines:#?}");
        assert!(has(&lines, "\u{2212} fn a() {}"), "{lines:#?}");
        assert!(has(&lines, "+     1"), "{lines:#?}");
        let cut =
            |l: &&String| l.trim_start().starts_with("…") && l.ends_with("theirs/notes.md +2");
        assert!(lines.iter().any(|l| cut(&l)), "{lines:#?}");
        assert!(a.actions().contains(&Action::FoldSteps));

        a.input(ctrl('o'));
        let (lines, _) = draw(&mut a, 80, 40);
        assert!(!has(&lines, "Lecture"), "folded again: {lines:#?}");
    });
}

/// In English, wide: the calls, the changes, and the note a turn cut by a closing app leaves.
#[test]
fn unfolded_steps_and_a_resumed_turn_in_english_wide() {
    in_lang(Lang::En, || {
        let mut a = in_folder();
        a.apply(EngineEvent::Messages {
            id: "a".into(),
            from: 2,
            roots: vec![
                root(2, Kind::User, "Fix the test"),
                root(
                    3,
                    Kind::Tool,
                    r#"Edit {"file_path":"/work/a1pa/src/b.rs","old_string":"a","new_string":"b"}"#,
                ),
                root(4, Kind::Echo, "error: declined"),
                root(5, Kind::Note, alpaa_engine::resume::NOTE),
                root(6, Kind::Tool, r#"Bash {"command":"cargo test"}"#),
                root(7, Kind::Echo, "ok"),
                root(8, Kind::Agent, "The tests pass."),
            ],
        });
        a.steps_open = true;
        let (lines, _) = draw(&mut a, 120, 40);
        show("en 120x40 steps unfolded, turn resumed", &lines);
        assert!(has(&lines, "Change: /work/a1pa/src/b.rs"), "{lines:#?}");
        assert!(has(&lines, "Command: cargo test"), "{lines:#?}");
        // The edit refused changed nothing: said so, and no file shows.
        assert!(has(&lines, "1 change not made"), "{lines:#?}");
        assert!(!has(&lines, "src/b.rs +"), "{lines:#?}");
        assert!(has(&lines, "it goes on here"), "{lines:#?}");
    });
}
