//! The user's presets head the model picker (`alpaa_engine::presets`): a name and what it sets,
//! its note on the highlighted line.

use alpaa_engine::lang::Lang;
use crossterm::event::KeyCode;

use super::{ctrl, draw, has, in_lang, key, show};
use crate::app::tests::app;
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
