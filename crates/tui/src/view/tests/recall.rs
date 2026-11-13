//! The history in the terminal: Ctrl+R opens it on the latest texts, the words typed ask the
//! host again after a pause, an answer to an earlier look is dropped, and Enter puts the one
//! highlighted in the composer after what it holds; a field emptied by its deletions gives what
//! it held to the history.

use std::time::{Duration, Instant};

use alpaa_engine::history::{Recall, Recalled};
use alpaa_engine::lang::Lang;
use crossterm::event::KeyCode;

use super::{ctrl, draw, has, in_lang, key, show};
use crate::app::Overlay;
use crate::app::tests::{app, type_text};
use crate::port::Msg;

fn texts() -> Recall {
    let item = |text: &str, from: Option<&str>| Recalled {
        text: text.into(),
        date: 1,
        from: from.map(Into::into),
        snippet: text.into(),
        found: vec![],
    };
    Recall {
        items: vec![
            item("Rename the parser module", Some("b")),
            item("a draft about the queue I took back", None),
        ],
        partial: false,
    }
}

#[test]
fn the_history_puts_a_text_back_after_the_composer() {
    for (l, cleared) in [
        (Lang::En, "cleared from the field"),
        (Lang::Fr, "effacé du champ"),
    ] {
        in_lang(l, || {
            let mut a = app();
            type_text(&mut a, "now");
            a.input(ctrl('r'));
            assert!(matches!(a.overlay, Some(Overlay::Recall(_))));
            assert!(a.port.took("recall \"\" 1"), "the latest first");
            a.handle(Msg::Recall(1, texts()));
            for (w, h) in [(120, 40), (80, 24)] {
                let (lines, _) = draw(&mut a, w, h);
                show(&format!("{l:?} {w}x{h} recall"), &lines);
                assert!(has(&lines, "Rename the parser module"), "{lines:?}");
                assert!(
                    has(&lines, "Plan de migration"),
                    "its conversation: {lines:?}"
                );
                assert!(has(&lines, cleared), "{lines:?}");
            }
            // Typed words are looked for after a pause; an earlier answer, come late, is dropped.
            type_text(&mut a, "queue");
            a.tick(Instant::now() + Duration::from_secs(1));
            assert!(a.port.took("recall \"queue\" 2"));
            a.handle(Msg::Recall(1, Recall::default()));
            let (lines, _) = draw(&mut a, 80, 24);
            assert!(has(&lines, "Rename the parser module"), "{lines:?}");
            // Enter before the answer for the words typed: its first text, once it comes.
            a.input(key(KeyCode::Enter));
            assert!(matches!(a.overlay, Some(Overlay::Recall(_))));
            let mut queue = texts();
            queue.items.remove(0);
            a.handle(Msg::Recall(2, queue));
            assert!(a.overlay.is_none());
            assert_eq!(
                a.drafts["a"].text,
                "now\n\na draft about the queue I took back"
            );
            // Highlighted and taken at once when the answer is in.
            a.input(ctrl('r'));
            a.handle(Msg::Recall(3, texts()));
            a.input(key(KeyCode::Down));
            a.input(key(KeyCode::Enter));
            assert!(
                a.drafts["a"]
                    .text
                    .ends_with("\n\na draft about the queue I took back")
            );
        });
    }
}

#[test]
fn a_composer_emptied_gives_what_it_held_to_the_history() {
    let mut a = app();
    type_text(&mut a, "a question I take back");
    a.input(ctrl('u'));
    assert!(a.port.took("keep cleared \"a question I take back\""));
}
