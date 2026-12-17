//! Permanent model redirections in the terminal: adding a rule (input model then exact target
//! account and model), toggling pause/active, cycling effort, removing, and rendering in
//! 80x24 and 120x40 in French and English.

use alpaa_engine::config::ConnectorKind;
use alpaa_engine::lang::Lang;
use crossterm::event::KeyCode;

use super::{ctrl, draw, has, in_lang, key, show};
use crate::app::Overlay;
use crate::app::tests::{app, connector, type_text};

#[test]
fn the_redirects_dialog_adds_toggles_and_removes_rules() {
    for (l, title, empty, active, paused) in [
        (
            Lang::En,
            "Model redirects",
            "No redirects.",
            "Active",
            "Paused",
        ),
        (
            Lang::Fr,
            "Redirections de modèles",
            "Aucune redirection.",
            "Active",
            "En pause",
        ),
    ] {
        in_lang(l, || {
            let mut a = app();
            a.connectors.push(connector(
                "work",
                ConnectorKind::ChatgptAccount,
                "ChatGPT travail",
                Some(0.2),
            ));
            a.input(ctrl('k'));
            type_text(&mut a, &title.to_lowercase());
            a.input(key(KeyCode::Enter));
            assert!(matches!(a.overlay, Some(Overlay::Redirects(_))));
            for (w, h) in [(120, 40), (80, 24)] {
                let (lines, _) = draw(&mut a, w, h);
                show(&format!("{l:?} {w}x{h} redirects empty"), &lines);
                assert!(has(&lines, title), "{lines:?}");
                assert!(has(&lines, empty), "{lines:?}");
            }
            // Add a rule: pick first source, then first target.
            a.input(key(KeyCode::Char('a')));
            let (lines, _) = draw(&mut a, 120, 40);
            show(&format!("{l:?} 120x40 redirects pick from"), &lines);
            a.input(key(KeyCode::Enter));
            let (lines, _) = draw(&mut a, 120, 40);
            show(&format!("{l:?} 120x40 redirects pick to"), &lines);
            a.input(key(KeyCode::Enter));
            assert_eq!(a.redirects.len(), 1);
            assert!(a.redirects[0].enabled);
            for (w, h) in [(120, 40), (80, 24)] {
                let (lines, _) = draw(&mut a, w, h);
                show(&format!("{l:?} {w}x{h} redirects filled"), &lines);
                assert!(has(&lines, active), "{lines:?}");
            }
            // Pause with Enter.
            a.input(key(KeyCode::Enter));
            assert!(!a.redirects[0].enabled);
            let (lines, _) = draw(&mut a, 120, 40);
            assert!(has(&lines, paused), "{lines:?}");
            // Remove with 'd'.
            a.input(key(KeyCode::Char('d')));
            assert!(a.redirects.is_empty());
            // Escape closes the dialog.
            a.input(key(KeyCode::Esc));
            assert!(a.overlay.is_none());
        });
    }
}
