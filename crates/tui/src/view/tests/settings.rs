//! The settings in the terminal (docs/INTERFACE.md §4, Réglages): the palette's "Settings"
//! lists the sections, Enter opens one, its settings one per line with their value; Enter
//! changes a line in place or opens its dialog (or the palette, on a background task's model),
//! whose Escape comes back to the section; Escape goes back to the list, then closes.

use alpaa_engine::lang::Lang;
use crossterm::event::KeyCode;

use super::{ctrl, draw, has, in_lang, key, show};
use crate::app::Overlay;
use crate::app::tests::{app, type_text};

#[test]
fn the_settings_list_their_sections_and_change_a_line_in_place() {
    in_lang(Lang::Fr, || {
        let mut a = app();
        a.input(ctrl('k'));
        type_text(&mut a, "Réglages");
        a.input(key(KeyCode::Enter));
        for (w, h) in [(80, 24), (120, 40)] {
            let (lines, _) = draw(&mut a, w, h);
            show(&format!("fr {w}x{h} the settings' sections"), &lines);
            assert!(has(&lines, "Connecteurs"), "{lines:#?}");
            assert!(has(&lines, "Conversations"), "{lines:#?}");
            assert!(has(&lines, "Entrée Ouvrir"), "{lines:#?}");
            // Dictation needs the window's microphone, "About" its page.
            assert!(!has(&lines, "Dictée"), "{lines:#?}");
        }
        // Conversations: the list's layout, the days before one is put away, the notifications.
        for _ in 0..3 {
            a.input(key(KeyCode::Down));
        }
        a.input(key(KeyCode::Enter));
        for (w, h) in [(80, 24), (120, 40)] {
            let (lines, _) = draw(&mut a, w, h);
            show(&format!("fr {w}x{h} the settings' conversations"), &lines);
            assert!(has(&lines, "Par projet"), "{lines:#?}");
            assert!(has(&lines, "Après 7 jours"), "{lines:#?}");
            assert!(has(&lines, "Échap Sections"), "{lines:#?}");
        }
        // Enter changes the line in place, as the window's page would.
        a.input(key(KeyCode::Down));
        a.input(key(KeyCode::Enter));
        assert!(a.port.took("setting PutAway(30)"), "{:?}", a.port.calls);
        let (lines, _) = draw(&mut a, 80, 24);
        assert!(has(&lines, "Après 30 jours"), "{lines:#?}");
        // Escape: the sections, on the one left; then closed.
        a.input(key(KeyCode::Esc));
        assert!(
            matches!(&a.overlay, Some(Overlay::Settings(d)) if d.section.is_none() && d.sel == 3)
        );
        a.input(key(KeyCode::Esc));
        assert!(a.overlay.is_none());
    });
}

#[test]
fn a_dialog_opened_from_the_settings_comes_back_to_them() {
    in_lang(Lang::En, || {
        let mut a = app();
        a.input(ctrl('k'));
        type_text(&mut a, "Settings");
        a.input(key(KeyCode::Enter));
        // Models: the presets, and the background tasks' models, a line each.
        a.input(key(KeyCode::Down));
        a.input(key(KeyCode::Enter));
        for (w, h) in [(80, 24), (120, 40)] {
            let (lines, _) = draw(&mut a, w, h);
            show(&format!("en {w}x{h} the settings' models"), &lines);
            assert!(has(&lines, "Commit message model"), "{lines:#?}");
            assert!(has(&lines, "Automatic (a middle model)"), "{lines:#?}");
        }
        // The commit messages' model: Enter opens its choices in the palette, one taken there.
        a.input(key(KeyCode::Down));
        a.input(key(KeyCode::Enter));
        let (lines, _) = draw(&mut a, 80, 24);
        show("en 80x24 the commit model's choices", &lines);
        assert!(has(&lines, "Commit message model: "), "{lines:#?}");
        a.input(key(KeyCode::Enter));
        assert_eq!(a.port.count("commit model Some"), 1, "{:?}", a.port.calls);
        // Connectors: the automatic switch beside the providers; its dialog, then back.
        a.input(ctrl('k'));
        type_text(&mut a, "Settings");
        a.input(key(KeyCode::Enter));
        a.input(key(KeyCode::Enter));
        let (lines, _) = draw(&mut a, 120, 40);
        show("en 120x40 the settings' connectors", &lines);
        assert!(has(&lines, "Automatic switch"), "{lines:#?}");
        a.input(key(KeyCode::Down));
        a.input(key(KeyCode::Enter));
        assert!(matches!(a.overlay, Some(Overlay::Switch(_))));
        a.input(key(KeyCode::Esc));
        assert!(
            matches!(&a.overlay, Some(Overlay::Settings(d)) if d.section.is_some() && d.sel == 1)
        );
        // Appearance: the theme and the language change on their line, as the window's would.
        a.input(key(KeyCode::Esc));
        a.input(key(KeyCode::Down));
        a.input(key(KeyCode::Down));
        a.input(key(KeyCode::Enter));
        let (lines, _) = draw(&mut a, 120, 40);
        show("en 120x40 the settings' appearance", &lines);
        assert!(has(&lines, "Theme"), "{lines:#?}");
        assert!(has(&lines, "Language"), "{lines:#?}");
        a.input(key(KeyCode::Enter));
        a.input(key(KeyCode::End));
        a.input(key(KeyCode::Enter));
        assert_eq!(a.port.count("setting Theme("), 1, "{:?}", a.port.calls);
        assert!(
            a.port.took("setting Language(French)"),
            "{:?}",
            a.port.calls
        );
    });
}
