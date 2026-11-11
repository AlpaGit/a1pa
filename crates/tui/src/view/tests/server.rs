//! A server of the user's own in the terminal: the services from the palette, the server being
//! set up, and its row in the picker while its models are read or once they could not be.

use alpaa_engine::config::ConnectorKind;
use alpaa_engine::lang::Lang;
use alpaa_engine::servers::Listing;
use crossterm::event::KeyCode;

use super::{ctrl, draw, has, in_lang, key, show};
use crate::app::Overlay;
use crate::app::tests::{app, connector, type_text};

#[test]
fn a_server_is_set_up_from_the_palette() {
    for (l, action, address, key_label) in [
        (
            Lang::En,
            "Add a server",
            "Address (up to the version",
            "Key",
        ),
        (
            Lang::Fr,
            "Ajouter un serveur",
            "Adresse (jusqu'à la version",
            "Clé",
        ),
    ] {
        in_lang(l, || {
            let mut a = app();
            a.input(ctrl('k'));
            type_text(&mut a, action);
            a.input(key(KeyCode::Enter));
            assert!(matches!(a.overlay, Some(Overlay::Server(_))));
            for (w, h) in [(80, 24), (120, 40)] {
                let (lines, _) = draw(&mut a, w, h);
                show(&format!("{l:?} {w}x{h} server services"), &lines);
                assert!(has(&lines, "abliteration.ai"));
            }
            a.input(key(KeyCode::Enter));
            type_text(&mut a, "ak_0123");
            for (w, h) in [(80, 24), (120, 40)] {
                let (lines, _) = draw(&mut a, w, h);
                show(&format!("{l:?} {w}x{h} server form"), &lines);
                assert!(has(&lines, address));
                assert!(has(&lines, "https://api.abliteration.ai/v1"));
                assert!(has(&lines, key_label));
                assert!(has(&lines, "ak_0123"));
                assert!(has(&lines, "Chat Completions"));
            }
            // A screen too short for the form: the line with the keys, and what was typed.
            let (lines, _) = draw(&mut a, 60, 8);
            show(&format!("{l:?} 60x8 server form"), &lines);
            assert!(has(&lines, "ak_0123"));
        });
    }
}

#[test]
fn a_servers_row_says_its_models_are_read_or_why_not() {
    for (l, reading, failed) in [
        (
            Lang::En,
            "Reading the models",
            "Could not read the models: HTTP 401",
        ),
        (
            Lang::Fr,
            "Lecture des modèles",
            "Modèles illisibles : HTTP 401",
        ),
    ] {
        in_lang(l, || {
            let mut a = app();
            let mut s = connector("srv", ConnectorKind::Server, "OpenRouter", None);
            s.listing = Some(Listing::Reading);
            a.connectors.push(s);
            a.input(ctrl('p'));
            // The model's panel, then its list.
            a.input(key(KeyCode::Enter));
            let (lines, _) = draw(&mut a, 120, 40);
            show(&format!("{l:?} 120x40 server reading"), &lines);
            assert!(has(&lines, reading));
            a.connectors[2].listing =
                Some(Listing::Failed("HTTP 401: Invalid API key".to_string()));
            for (w, h) in [(80, 24), (120, 40)] {
                let (lines, _) = draw(&mut a, w, h);
                show(&format!("{l:?} {w}x{h} server failed"), &lines);
                assert!(has(&lines, failed));
            }
        });
    }
}
