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
/// call, each followed by what it changed, its counts and its lines; folded again, one line. A
/// turn that changed nothing shows its calls alone.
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
        // Each change under the call that made it, its counts without the path its line
        // already names: the edit's, then the write's, then the reply.
        let at = |text: &str| {
            lines
                .iter()
                .position(|l| l.trim() == text)
                .unwrap_or_else(|| panic!("{text}: {lines:#?}"))
        };
        let edit = at("Modification : /work/a1pa/src/a.rs");
        let (edited, write, written) = (at("+3 \u{2212}1"), at("Modification :"), at("+2"));
        assert!(
            edit < edited && edited < write && write < written && written < at("C'est corrigé."),
            "{lines:#?}"
        );
        assert!(has(&lines, "\u{2212} fn a() {}"), "{lines:#?}");
        assert!(has(&lines, "+     1"), "{lines:#?}");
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

/// The provider's web search unfolds with every page it read under it, each its title and its
/// address.
#[test]
fn a_web_search_unfolds_with_the_pages_it_read() {
    in_lang(Lang::Fr, || {
        let mut a = in_folder();
        let pages: String = (1..=7)
            .map(|n| format!("https://site{n}.org/notes Page {n}\n"))
            .collect();
        a.apply(EngineEvent::Messages {
            id: "a".into(),
            from: 2,
            roots: vec![
                root(2, Kind::User, "Quoi de neuf dans Rust ?"),
                root(3, Kind::Tool, r#"web_search {"query":"Rust 1.95"}"#),
                root(4, Kind::Echo, pages.trim_end()),
                root(5, Kind::Agent, "Rust 1.95 est sorti."),
            ],
        });
        a.steps_open = true;
        let (lines, _) = draw(&mut a, 80, 24);
        show("fr 80x24 a web search unfolded", &lines);
        assert!(has(&lines, "Web : Rust 1.95"), "{lines:#?}");
        // Unfolded, every page shows, each under its search, its address a link.
        assert!(has(&lines, "Page 1  https://site1.org/notes"), "{lines:#?}");
        assert!(has(&lines, "Page 7  https://site7.org/notes"), "{lines:#?}");
    });
}

/// An image a1pa had made shows under the steps' line, folded or not: its path, a link the
/// system opens.
#[test]
fn an_image_made_shows_its_path_under_the_steps() {
    in_lang(Lang::Fr, || {
        let mut a = in_folder();
        let path = "/data/files/5f1c0e9a2b7d4c3e8a6b1d0f9e2c7a4b.png";
        let said = format!(
            "Made the image (gpt-image-2.5-flare, on \"Clé OpenAI\"), kept at {path}. It shows in the chat: the user sees it."
        );
        a.apply(EngineEvent::Messages {
            id: "a".into(),
            from: 2,
            roots: vec![
                root(2, Kind::User, "Fais-moi un logo"),
                root(
                    3,
                    Kind::Tool,
                    r#"generate_image {"prompt":"A soft mountain logo"}"#,
                ),
                root(4, Kind::Echo, &said),
                root(5, Kind::Agent, "Voici le logo."),
            ],
        });
        let (lines, _) = draw(&mut a, 80, 24);
        show("fr 80x24 an image made", &lines);
        assert!(has(&lines, "1 image"), "{lines:#?}");
        assert!(has(&lines, &format!("Image : {path}")), "{lines:#?}");
    });
}

/// A command the agent waits on in the background runs while the turn works, though the agent
/// wrote after it; a call left without its result before the turn was cut short.
#[test]
fn a_command_waited_on_runs_though_the_agent_wrote_after_it() {
    in_lang(Lang::En, || {
        let mut a = in_folder();
        a.apply(EngineEvent::Messages {
            id: "a".into(),
            from: 2,
            roots: vec![
                root(2, Kind::User, "Build it"),
                root(3, Kind::Tool, r#"Bash {"command":"make old"}"#),
                root(4, Kind::Agent, "Stopped there."),
                root(5, Kind::User, "Run the benchmark"),
                root(6, Kind::Tool, r#"Bash {"command":"bench --wave 2"}"#),
                root(7, Kind::Agent, "Wave 2 is running: I wait for its end."),
            ],
        });
        a.apply(EngineEvent::Turn {
            id: "a".into(),
            state: TurnState::Running,
            began: None,
        });
        a.input(ctrl('o'));
        let (lines, _) = draw(&mut a, 80, 40);
        assert!(
            has(&lines, "Command: bench --wave 2 (running)"),
            "{lines:#?}"
        );
        assert!(has(&lines, "Command: make old (interrupted)"), "{lines:#?}");
    });
}
