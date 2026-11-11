//! The conversation's recent models in the palette: offered once the conversation changed
//! model, with their keys.

use alpaa_engine::lang::Lang;
use alpaa_engine::marks::Mark;
use crossterm::event::KeyCode;

use super::{ctrl, draw, has, in_lang, key, show};
use crate::app::tests::{app, pick, type_text};

#[test]
fn the_recent_models_are_in_the_palette_once_the_model_changed() {
    for (l, word, next, previous) in [
        (
            Lang::En,
            "recent",
            "Next recent model",
            "Previous recent model",
        ),
        (
            Lang::Fr,
            "récent",
            "Modèle récent suivant",
            "Modèle récent précédent",
        ),
    ] {
        in_lang(l, || {
            let mut a = app();
            a.list[0].pick = Some(pick("claude", "claude-opus-5-5"));
            a.list[0].marks = vec![Mark {
                at: 1,
                from: ("openai".into(), "gpt-6-luna".into()),
                to: ("claude".into(), "claude-opus-5-5".into()),
                why: String::new(),
            }];
            a.input(ctrl('k'));
            type_text(&mut a, word);
            for (w, h) in [(80, 24), (120, 40)] {
                let (lines, _) = draw(&mut a, w, h);
                show(&format!("{l:?} {w}x{h} recent models"), &lines);
                assert!(has(&lines, next) && has(&lines, "Alt+M"));
                assert!(has(&lines, previous));
            }
            a.input(key(KeyCode::Enter));
            assert!(a.port.took("pick a openai/gpt-6-luna"));
        });
    }
}
