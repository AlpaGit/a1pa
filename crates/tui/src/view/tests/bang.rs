//! A line typed with `!` (`alpaa_engine::bang`): the status line says where Enter runs it, and its
//! end reads as one quiet line with the command's output under it.

use std::path::Path;

use alpaa_engine::bang::prompt::{Ended, report};
use alpaa_engine::lang::Lang;

use super::{draw, has, in_lang, show};
use crate::app::tests::{app, root, type_text};

#[test]
fn a_command_says_where_it_runs_and_its_end_reads_as_one_line() {
    in_lang(Lang::Fr, || {
        let mut a = app();
        type_text(&mut a, "!git push");
        let (lines, _) = draw(&mut a, 80, 24);
        show("fr 80x24 a command typed", &lines);
        assert!(has(&lines, "Entrée lance la commande dans"), "{lines:#?}");
        let said = report(
            Path::new("/work/shop"),
            "git push",
            Ended::Code(128),
            "fatal: No configured push destination.",
            Some(("files/0123456789abcdef0123456789abcdef.txt", 0)),
        );
        a.apply(alpaa_engine::EngineEvent::Messages {
            id: "a".into(),
            from: 2,
            roots: vec![root(2, alpaa_core::Kind::Work, &said)],
        });
        let (lines, _) = draw(&mut a, 120, 40);
        show("fr 120x40 a command that failed", &lines);
        assert!(
            has(&lines, "Commande « git push » : code 128"),
            "{lines:#?}"
        );
        assert!(
            has(&lines, "fatal: No configured push destination."),
            "{lines:#?}"
        );
        // Where the whole output is kept, in the interface's words.
        assert!(has(&lines, "Sortie entière gardée"), "{lines:#?}");
        // Never the words written for the model.
        assert!(!has(&lines, "The user ran a command"), "{lines:#?}");
        assert!(!has(&lines, "The whole output"), "{lines:#?}");
    });
}
