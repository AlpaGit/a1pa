//! The user's presets head the model picker (`alpaa_engine::presets`): a name and what it sets,
//! its note on the highlighted line; their dialog applies, changes and removes them.

use alpaa_engine::lang::Lang;
use crossterm::event::KeyCode;

use super::{ctrl, draw, has, in_lang, key, show};
use crate::app::tests::{app, type_text};
use crate::port::Port;

#[test]
fn a_preset_heads_the_picker_with_its_note_when_highlighted() {
    in_lang(Lang::Fr, || {
        let mut a = app();
        a.port
            .presets
            .borrow_mut()
            .push(alpaa_engine::presets::Preset {
                name: "Revue indépendante".into(),
                connector: "openai".into(),
                model: "gpt-6.1-sol".into(),
                effort: None,
                speed: None,
                mode: Some(alpaa_core::Mode::Plan),
                when: "Pour relire un diff".into(),
                more: Default::default(),
            });
        a.order = a.port.model_order();
        a.input(ctrl('p'));
        a.input(key(KeyCode::Enter));
        let (lines, _) = draw(&mut a, 80, 24);
        show("fr 80x24 the picker with a preset", &lines);
        assert!(has(&lines, "Préréglages"), "{lines:#?}");
        assert!(has(&lines, "Revue indépendante"), "{lines:#?}");
        for _ in 0..12 {
            a.input(key(KeyCode::Up));
        }
        let (lines, _) = draw(&mut a, 80, 24);
        show("fr 80x24 the picker on a preset", &lines);
        assert!(has(&lines, "Pour relire un diff"), "{lines:#?}");
    });
}

/// The presets' dialog, from the palette: each one with what it runs, the highlighted one's note;
/// E renames it and sets its note, Delete removes it and Ctrl+Z puts it back, N saves the choice.
#[test]
fn the_presets_dialog_changes_removes_and_saves_them() {
    in_lang(Lang::Fr, || {
        let mut a = app();
        let preset = |name: &str, when: &str| alpaa_engine::presets::Preset {
            name: name.into(),
            connector: "openai".into(),
            model: "gpt-6.1-sol".into(),
            effort: None,
            speed: None,
            mode: None,
            when: when.into(),
            more: Default::default(),
        };
        a.port.presets.borrow_mut().extend([
            preset("Revue indépendante", "Pour relire un diff"),
            preset("Rapide", ""),
        ]);
        a.order = a.port.model_order();
        a.input(ctrl('k'));
        type_text(&mut a, "Préréglages");
        a.input(key(KeyCode::Enter));
        let (lines, _) = draw(&mut a, 80, 24);
        show("fr 80x24 the presets", &lines);
        assert!(has(&lines, "Revue indépendante"), "{lines:#?}");
        assert!(has(&lines, "Pour relire un diff"), "{lines:#?}");
        assert!(has(&lines, "E modifier"), "{lines:#?}");
        // Renamed, its note changed: what the host is asked, and the list at once.
        a.input(key(KeyCode::Char('e')));
        a.input(key(KeyCode::Backspace));
        a.input(key(KeyCode::Char('s')));
        a.input(key(KeyCode::Tab));
        type_text(&mut a, ", et un plan");
        let (lines, _) = draw(&mut a, 80, 24);
        show("fr 80x24 a preset changed", &lines);
        assert!(has(&lines, "Quand l'utiliser"), "{lines:#?}");
        a.input(key(KeyCode::Enter));
        assert!(
            a.port.took(
                "edit preset Revue indépendante Revue indépendants Pour relire un diff, et un plan"
            ),
            "{:?}",
            a.port.calls.borrow()
        );
        assert_eq!(a.order.presets[0].name, "Revue indépendants");
        // Renamed to another preset's name: it keeps its own.
        a.input(key(KeyCode::Char('e')));
        for _ in 0..30 {
            a.input(key(KeyCode::Backspace));
        }
        type_text(&mut a, "Rapide");
        a.input(key(KeyCode::Enter));
        assert_eq!(a.order.presets[0].name, "Revue indépendants");
        // Both removed in a row, then put back together at their places.
        a.input(key(KeyCode::Delete));
        a.input(key(KeyCode::Delete));
        assert!(a.port.took("remove preset Rapide"));
        assert!(a.order.presets.is_empty());
        let (lines, _) = draw(&mut a, 80, 24);
        assert!(has(&lines, "2 préréglages retirés"), "{lines:#?}");
        a.input(ctrl('z'));
        assert!(
            a.port.took("put preset 0 Revue indépendants"),
            "{:?}",
            a.port.calls.borrow()
        );
        assert!(a.port.took("put preset 0 Rapide"));
        // One whose connector is gone is shown, never applied.
        a.order.presets[1].connector = "gone".into();
        a.input(key(KeyCode::Down));
        a.input(key(KeyCode::Enter));
        assert!(!a.port.took("preset Some(\"a\") Rapide"));
        assert_eq!(a.order.presets.len(), 2);
        a.input(key(KeyCode::Char('n')));
        assert!(
            a.port.took("save preset Some(\"a\")"),
            "{:?}",
            a.port.calls.borrow()
        );
    });
}
