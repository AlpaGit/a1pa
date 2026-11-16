//! Reports of conversations a conversation started (`alpaa_engine::subchats`): one quiet line
//! that names who sent it, a reply's words under it once the steps unfold (Ctrl+O).

use alpaa_core::Kind;
use alpaa_engine::EngineEvent;
use alpaa_engine::lang::Lang;
use alpaa_engine::subchats::prompt;
use crossterm::event::KeyCode;

use super::agent::coding;
use super::{ctrl, draw, has, in_lang, key, show};
use crate::app::tests::root;

#[test]
fn a_childs_report_reads_as_one_line_its_reply_under_it_unfolded() {
    in_lang(Lang::Fr, || {
        let mut a = coding(alpaa_core::Mode::Full);
        let start = r#"start_chat {"title":"Revue du parser","task":"Relis src/parse.rs."}"#;
        a.apply(EngineEvent::Messages {
            id: "a".into(),
            from: 2,
            roots: vec![
                root(2, Kind::User, "Lance une revue du parser."),
                root(3, Kind::Tool, start),
                root(4, Kind::Echo, "Started chat c1."),
                root(5, Kind::Agent, "Elle travaille."),
                root(
                    6,
                    Kind::Work,
                    &prompt::finished("Revue du parser", "c1", "Trois points casseraient."),
                ),
                root(
                    7,
                    Kind::Work,
                    &prompt::waits("Migration", "c2", "Bash: sqlx migrate run"),
                ),
            ],
        });
        let (lines, _) = draw(&mut a, 80, 24);
        assert!(has(&lines, "1 conversation lancée"), "{lines:#?}");
        assert!(has(&lines, "« Revue du parser » a fini"), "{lines:#?}");
        assert!(has(&lines, "« Migration » attend ton accord"), "{lines:#?}");
        assert!(!has(&lines, "Trois points"), "folded: {lines:#?}");
        a.input(ctrl('o'));
        let (lines, _) = draw(&mut a, 80, 24);
        show("fr 80x24 a child's report unfolded", &lines);
        assert!(
            has(&lines, "Conversation lancée : Revue du parser"),
            "{lines:#?}"
        );
        assert!(has(&lines, "Trois points casseraient."), "{lines:#?}");
    });
}

/// a1pa's review of a turn: one quiet line with its model and its findings counted, in each
/// language, its findings under it once the steps unfold.
#[test]
fn a_review_reads_as_one_line_its_findings_under_it_unfolded() {
    for (lang, line, size) in [
        (Lang::Fr, "Relu par Sonnet 5.5 : 2 points", (80, 24)),
        (Lang::En, "Reviewed by Sonnet 5.5: 2 points", (120, 40)),
    ] {
        in_lang(lang, || {
            let mut a = coding(alpaa_core::Mode::Full);
            let edit = r#"Edit {"file_path":"src/parse.rs","old_string":"a","new_string":"b"}"#;
            let findings = "1. src/parse.rs:14 A blank input still fails.\n\
                            2. tests/parse.rs:31 The test checks nothing.";
            a.apply(EngineEvent::Messages {
                id: "a".into(),
                from: 2,
                roots: vec![
                    root(2, Kind::User, "Make parse accept an empty input."),
                    root(3, Kind::Tool, edit),
                    root(4, Kind::Echo, "The file src/parse.rs has been updated."),
                    root(5, Kind::Agent, "Done."),
                    root(
                        6,
                        Kind::Work,
                        &prompt::reviewed("Review: Parser", "c1", "Sonnet 5.5", Some(2), findings),
                    ),
                ],
            });
            let (w, h) = size;
            let (lines, _) = draw(&mut a, w, h);
            let tag = if lang == Lang::Fr { "fr" } else { "en" };
            show(&format!("{tag} {w}x{h} a review's line"), &lines);
            assert!(has(&lines, line), "{lines:#?}");
            assert!(!has(&lines, "A blank input"), "folded: {lines:#?}");
            a.input(ctrl('o'));
            let (lines, _) = draw(&mut a, w, h);
            show(&format!("{tag} {w}x{h} a review unfolded"), &lines);
            assert!(has(&lines, "A blank input still fails."), "{lines:#?}");
        });
    }
}

#[test]
fn the_dock_says_what_the_children_do_and_a_child_who_started_it() {
    in_lang(Lang::Fr, || {
        let mut a = coding(alpaa_core::Mode::Full);
        for (id, title) in [("c1", "Revue du parser"), ("c2", "Migration")] {
            let mut m = crate::app::tests::meta(id, title, 1);
            m.launched_by = Some("a".into());
            a.list.push(m);
        }
        let (lines, _) = draw(&mut a, 80, 24);
        show("fr 80x24 the track of two children at rest", &lines);
        assert!(has(&lines, "2 sous-conversations"), "{lines:#?}");
        // Out of the list until detached.
        assert!(!has(&lines, "Migration"), "{lines:#?}");
        a.select("c2");
        let (lines, _) = draw(&mut a, 80, 24);
        assert!(has(&lines, "Lancée par « "), "{lines:#?}");
    });
}

/// A grandchild's approval rises to the list's row and to the track's line; the track's dialog
/// says what each child does, and a child detached from it comes back with Ctrl+Z.
#[test]
fn the_tracks_dialog_shows_each_child_and_undoes_a_detach() {
    in_lang(Lang::Fr, || {
        let mut a = coding(alpaa_core::Mode::Full);
        for (id, title, by) in [
            ("c1", "Revue du parser", "a"),
            ("c2", "Migration", "a"),
            ("g1", "Petite-fille", "c2"),
        ] {
            let mut m = crate::app::tests::meta(id, title, 1);
            m.launched_by = Some(by.into());
            a.list.push(m);
        }
        a.apply(EngineEvent::Approval {
            id: "g1".into(),
            approval: super::agent::approval("p1", alpaa_core::Need::Command, "make"),
        });
        let rows = a.risen();
        assert!(rows.contains("a") && rows.len() == 1, "{rows:?}");
        a.select("a");
        a.open_track();
        let (lines, _) = draw(&mut a, 120, 40);
        show("fr 120x40 the track's dialog", &lines);
        assert!(
            has(&lines, "Revue du parser") && has(&lines, "au repos"),
            "{lines:#?}"
        );
        // The child whose own child waits says so: the way to it.
        assert!(
            has(&lines, "une de ses sous-conversations attend"),
            "{lines:#?}"
        );
        assert!(has(&lines, "D Détacher"), "{lines:#?}");
        // The highlighted row is the first child (the same moment: the later id first); D
        // detaches it, Ctrl+Z puts it back under the one that started it.
        a.input(key(KeyCode::Char('d')));
        a.input(key(KeyCode::Esc));
        a.input(ctrl('z'));
        let calls = a.port.calls.borrow();
        assert!(
            calls.iter().any(|c| c == "detach c2") && calls.iter().any(|c| c == "reattach c2 a"),
            "{calls:?}"
        );
    });
}
