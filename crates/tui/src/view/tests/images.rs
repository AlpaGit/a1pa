//! The "Image model" setting in the terminal's palette (`app::images`): with two connectors that
//! make images (as the host says), automatic and each one first but the choice in force, found
//! by their words; Enter writes the order. One alone offers nothing to order.

use alpaa_engine::config::ConnectorKind;
use alpaa_engine::lang::Lang;
use crossterm::event::KeyCode;

use super::{ctrl, draw, has, in_lang, key, show};
use crate::app::Entry;
use crate::app::tests::{app, connector, type_text};

#[test]
fn the_palette_puts_a_connector_first_for_images() {
    for (l, words, auto, first) in [
        (
            Lang::Fr,
            "modele d'image",
            "Modèle d'image : Automatique",
            "xAI d'abord",
        ),
        (
            Lang::En,
            "image model",
            "Image model: Automatic",
            "xAI first",
        ),
    ] {
        in_lang(l, || {
            let mut a = app();
            let maker = |id: &str, kind, name: &str| {
                let mut v = connector(id, kind, name, None);
                v.images = true;
                v
            };
            a.connectors
                .push(maker("key", ConnectorKind::OpenaiApi, "Clé OpenAI"));
            let images = |a: &crate::app::App<crate::app::tests::FakePort>| {
                a.model_entries()
                    .into_iter()
                    .filter(|e| matches!(e, Entry::ImageOrder(..)))
                    .count()
            };
            assert_eq!(images(&a), 0);
            a.connectors
                .push(maker("xai", ConnectorKind::Server, "xAI"));
            // The user's order: automatic offered back, the first one not offered again.
            a.order.image_order = vec!["key".into()];
            a.input(ctrl('k'));
            type_text(&mut a, words);
            for (w, h) in [(120, 40), (80, 24)] {
                let (lines, _) = draw(&mut a, w, h);
                show(&format!("{l:?} {w}x{h} image model"), &lines);
                assert!(has(&lines, auto), "{lines:#?}");
                assert!(has(&lines, first), "{lines:#?}");
                assert!(!has(&lines, "Clé OpenAI"), "{lines:#?}");
            }
            a.input(key(KeyCode::Esc));
            a.input(ctrl('k'));
            type_text(&mut a, &first.to_lowercase());
            a.input(key(KeyCode::Enter));
            assert!(
                a.port.took("image order [\"xai\", \"key\"]"),
                "{:?}",
                a.port.calls.borrow()
            );
        });
    }
}
