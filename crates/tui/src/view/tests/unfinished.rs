//! What is left to do: the palette offers the TEMP markers of the conversation shown's folders,
//! as the host told them, in a dialog; Enter opens the one highlighted at its line, C copies its
//! place.

use alpaa_engine::EngineEvent;
use alpaa_engine::lang::Lang;
use alpaa_engine::unfinished::{Mark, Marks};
use crossterm::event::{Event, KeyCode, KeyEvent, KeyModifiers};

use super::{draw, has, in_lang, show};
use crate::app::Action;
use crate::app::tests::app;

fn key(code: KeyCode) -> Event {
    Event::Key(KeyEvent::new(code, KeyModifiers::NONE))
}

#[test]
fn the_markers_left_open_in_a_dialog_one_opens_at_its_line() {
    in_lang(Lang::Fr, || {
        let mut a = app();
        let mut list = a.list.clone();
        list[0].folders = vec!["C:/work/shop".into()];
        a.list = list;
        assert!(
            !a.actions().contains(&Action::Unfinished),
            "nothing told yet"
        );
        let mark = |file: &str, line, text: &str, waits: Option<&str>| Mark {
            file: file.into(),
            line,
            text: text.into(),
            waits: waits.map(str::to_string),
        };
        a.apply(EngineEvent::Unfinished(Marks {
            folder: "C:/work/shop".into(),
            marks: vec![
                mark(
                    "src/checkout/pay.rs",
                    4,
                    "3-D Secure 2 on the card step",
                    Some("the bank's sandbox keys"),
                ),
                mark("README.md", 3, "the payment section", None),
            ],
            more: 0,
        }));
        assert!(a.actions().contains(&Action::Unfinished));
        a.run(Action::Unfinished);
        let (lines, _) = draw(&mut a, 80, 24);
        show("fr 80x24 left to do", &lines);
        assert!(has(&lines, "Reste à faire (2)"));
        assert!(has(&lines, "src/checkout/pay.rs:4"));
        assert!(
            has(&lines, "(attend : the ba"),
            "what it waits for, cut to the width"
        );
        assert!(has(&lines, "Entrée ouvre, C copie l'emplacement"));
        let (wide, _) = draw(&mut a, 120, 40);
        show("fr 120x40 left to do", &wide);
        assert!(
            has(&wide, "(attend : the bank's sandbox keys)"),
            "whole where it fits"
        );
        a.input(key(KeyCode::Down));
        a.input(key(KeyCode::Enter));
        let readme = std::path::Path::new("C:/work/shop").join("README.md");
        let opened = format!("open at {}:3 C:/work/shop", readme.display());
        assert!(a.port.took(&opened), "the one highlighted, at its line");
        a.input(key(KeyCode::Char('c')));
        let copied = format!("{}:3", readme.display());
        assert_eq!(
            a.copied.as_deref(),
            Some(copied.as_str()),
            "its path on the machine"
        );
        // The folder's markers all lifted: nothing more to offer.
        a.apply(EngineEvent::Unfinished(Marks {
            folder: "C:/work/shop".into(),
            ..Marks::default()
        }));
        assert!(!a.actions().contains(&Action::Unfinished));
    });
}
