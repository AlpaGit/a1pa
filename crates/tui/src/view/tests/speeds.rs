//! The model's panel: the speed in force, the effort in force in bold over the model's name, the
//! slider of its levels in plain characters (the level in force a capital O); the list it opens
//! starts with the conversation's connector, its models picked by Alt and their digit; the
//! composer's card says the effort in force and a speed that is not the normal one.

use alpaa_core::Pick;
use alpaa_engine::lang::Lang;
use crossterm::event::KeyCode;

use super::{ctrl, draw, in_lang, key, row_of, show};
use crate::app::tests::{app, pick};

#[test]
fn the_panel_shows_the_speed_the_effort_and_its_slider() {
    for (l, fast, word, level) in [
        (Lang::En, "Speed: Fast", "fast", "Medium"),
        (Lang::Fr, "Vitesse : Rapide", "rapide", "Moyen"),
    ] {
        in_lang(l, || {
            let mut a = app();
            a.list[0].pick = Some(Pick {
                speed: Some(alpaa_core::FAST.into()),
                ..pick("openai", "gpt-6-astra")
            });
            for (w, h) in [(120, 40), (80, 24)] {
                let (lines, _) = draw(&mut a, w, h);
                show(&format!("{l:?} {w}x{h} composer at a speed"), &lines);
                let card = row_of(&lines, "GPT-6 Astra").expect("the model on the card");
                assert!(lines[card].contains(word), "{}", lines[card]);
                assert!(
                    lines[card].contains(&level.to_lowercase()),
                    "the effort in force: {}",
                    lines[card]
                );

                a.input(ctrl('p'));
                let (lines, _) = draw(&mut a, w, h);
                show(&format!("{l:?} {w}x{h} model panel"), &lines);
                let top = row_of(&lines, fast).expect("the speed in force");
                assert!(lines[top].contains(level), "on the top row: {}", lines[top]);
                assert!(lines[top + 1].contains("GPT-6 Astra"), "{}", lines[top + 1]);
                let slider =
                    row_of(&lines, "o----O----o----o").expect("the slider, medium in force");
                assert!(slider > top + 1);

                a.input(key(KeyCode::Enter));
                let (lines, _) = draw(&mut a, w, h);
                show(&format!("{l:?} {w}x{h} model list"), &lines);
                let openai = row_of(&lines, "OpenAI").expect("the conversation's connector");
                let other = row_of(&lines, "Claude Perso").expect("another connector");
                assert!(openai < other, "the conversation's connector first");
                assert!(lines[openai + 1].contains("Alt+1"), "{}", lines[openai + 1]);
                a.input(key(KeyCode::Esc));
                a.input(key(KeyCode::Esc));
                assert!(a.overlay.is_none());
            }
        });
    }
}

/// A model its account says has no effort levels says so on its panel, and has no slider.
#[test]
fn a_model_without_levels_has_no_slider() {
    in_lang(Lang::En, || {
        let mut a = app();
        // As an account's CLI tells a model without levels.
        a.connectors[0].offered =
            vec![serde_json::from_str(r#"{"id": "plain", "model": "plain"}"#).unwrap()];
        let id = a.connectors[0].config.id.clone();
        a.list[0].pick = Some(pick(&id, "plain"));
        a.input(ctrl('p'));
        let (lines, _) = draw(&mut a, 120, 40);
        show("En 120x40 model panel without levels", &lines);
        assert!(row_of(&lines, "This model has no effort levels").is_some());
        assert!(row_of(&lines, "o----").is_none());
    });
}

/// The list says, faint after a model's name, what its provider's own list says of it; nothing
/// for a model it says nothing of.
#[test]
fn the_list_says_what_the_provider_says_of_a_model() {
    in_lang(Lang::En, || {
        let mut a = app();
        // As Codex's model list tells them.
        a.connectors[0].offered = vec![
            serde_json::from_str(
                r#"{"id": "gpt-6-astra", "model": "gpt-6-astra", "name": "GPT-6-Astra",
                    "about": "Frontier intelligence for the most demanding work."}"#,
            )
            .unwrap(),
            serde_json::from_str(r#"{"id": "gpt-6-luna", "model": "gpt-6-luna"}"#).unwrap(),
        ];
        let id = a.connectors[0].config.id.clone();
        a.list[0].pick = Some(pick(&id, "gpt-6-astra"));
        a.input(ctrl('p'));
        a.input(key(KeyCode::Enter));
        let (lines, _) = draw(&mut a, 120, 40);
        show("En 120x40 model list with what the provider says", &lines);
        let astra = row_of(&lines, "GPT-6 Astra").expect("the model");
        assert!(
            lines[astra].contains("Frontier intelligence"),
            "{}",
            lines[astra]
        );
        let luna = row_of(&lines, "GPT-6 Luna").expect("the other model");
        assert!(!lines[luna].contains("  Frontier"), "{}", lines[luna]);
    });
}
