//! "Import conversations" drawn: each row's name, what importing it would do, its date and
//! source; the list being read, nothing found, an import under way.

use alpaa_engine::import::{Found, Importing, Listing, Origin, State};
use alpaa_engine::lang::Lang;
use crossterm::event::KeyCode;

use super::{draw, has, in_lang, key, show};
use crate::app::Action;
use crate::app::tests::app;
use crate::port::Msg;

fn row(key: &str, title: &str, folder: &str, days: i64, state: State) -> Found {
    let when = chrono::Local::now().timestamp_millis() - days * 86_400_000;
    Found {
        origin: match key.split_once(':').map(|(source, _)| source) {
            Some("codex") => Origin::Codex,
            Some("agy") => Origin::Antigravity,
            _ => Origin::ClaudeCode,
        },
        key: key.into(),
        path: format!("{key}.jsonl").into(),
        title: Some(title.into()),
        folder: Some(format!("D:\\work\\{folder}")),
        last: Some(when),
        when,
        messages: None,
        state,
        read: true,
    }
}

fn listing() -> Listing {
    Listing {
        rows: vec![
            row("cc:a", "Plan the vegetable beds", "garden", 0, State::New),
            row(
                "cc:b",
                "Fix the flaky search test",
                "a1pa",
                0,
                State::Imported("x".into()),
            ),
            row(
                "codex:c",
                "Build time",
                "a1pa",
                1,
                State::Grown("y".into(), Some(12)),
            ),
            row("cc:d", "Landing page copy", "site", 3, State::Trashed),
            row("agy:e", "Compost schedule", "garden", 40, State::New),
        ],
        scanned: true,
        done: true,
        ..Listing::default()
    }
}

#[test]
fn the_list_says_each_rows_name_state_and_source() {
    for (l, imported, new, trash, button, going) in [
        (
            Lang::Fr,
            "Déjà importée",
            "12 nouveaux messages",
            "Dans la corbeille",
            "Importer 2 conversations",
            "Importation : 1 sur 2",
        ),
        (
            Lang::En,
            "Already imported",
            "12 new messages",
            "In the trash",
            "Import 2 conversations",
            "Importing: 1 of 2",
        ),
    ] {
        in_lang(l, || {
            let mut a = app();
            a.run(Action::Import);
            // Being read, the first time: it says so.
            for (w, h) in [(80, 24), (120, 40)] {
                let (lines, _) = draw(&mut a, w, h);
                show(&format!("{l:?} {w}x{h} import-reading"), &lines);
            }
            a.handle(Msg::Listing(Box::new(listing())));
            a.handle(Msg::Term(key(KeyCode::Char(' '))));
            a.handle(Msg::Term(key(KeyCode::Down)));
            a.handle(Msg::Term(key(KeyCode::Down)));
            a.handle(Msg::Term(key(KeyCode::Char(' '))));
            for (w, h) in [(80, 24), (120, 40)] {
                let (lines, _) = draw(&mut a, w, h);
                show(&format!("{l:?} {w}x{h} import"), &lines);
                assert!(has(&lines, "[x] Plan the vegetable beds"), "{lines:#?}");
                for said in [imported, new, trash, button, "Antigravity, garden"] {
                    assert!(has(&lines, said), "{said}: {lines:#?}");
                }
            }
            // An import under way says so in place of the keys.
            a.handle(Msg::Term(key(KeyCode::Enter)));
            let mut running = listing();
            running.importing = Some(Importing {
                done: 1,
                total: 2,
                waiting: false,
            });
            a.handle(Msg::Listing(Box::new(running)));
            let (lines, _) = draw(&mut a, 120, 40);
            show(&format!("{l:?} 120x40 import-going"), &lines);
            assert!(has(&lines, going), "{lines:#?}");
        });
    }
}

#[test]
fn nothing_found_says_what_to_do() {
    for (l, said) in [
        (Lang::Fr, "Un export s'ajoute en tapant son chemin."),
        (Lang::En, "An export is added by typing its path."),
    ] {
        in_lang(l, || {
            let mut a = app();
            a.run(Action::Import);
            a.handle(Msg::Listing(Box::new(Listing {
                scanned: true,
                done: true,
                ..Listing::default()
            })));
            for (w, h) in [(80, 24), (120, 40)] {
                let (lines, _) = draw(&mut a, w, h);
                show(&format!("{l:?} {w}x{h} import-empty"), &lines);
                assert!(has(&lines, said), "{lines:#?}");
            }
        });
    }
}
