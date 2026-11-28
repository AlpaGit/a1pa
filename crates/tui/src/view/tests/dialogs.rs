//! What floats: the model picker (filtered as one types), the palette (actions, conversations,
//! messages), the keys.

use alpaa_core::Kind;
use alpaa_engine::lang::Lang;
use alpaa_engine::search::{Found, Hit};
use crossterm::event::KeyCode;

use super::{ctrl, draw, has, in_lang, key, row_of, show};
use crate::app::tests::{app, at, type_text};
use crate::app::{Entry, Overlay};

#[test]
fn the_model_picker_filters_as_one_types() {
    for (l, title, filter, back) in [
        (Lang::En, "Model", "Filter the models", "Back in 1 h 30 min"),
        (
            Lang::Fr,
            "Modèle",
            "Filtrer les modèles",
            "De retour dans 1 h 30",
        ),
    ] {
        in_lang(l, || {
            let mut a = app();
            a.connectors[0].usage.identity = Some("perso@example.test".into());
            // One model at its own limit: the account's others still answer.
            let limited = alpaa_engine::connect::models(&a.connectors[0].config)
                .into_iter()
                .nth(1)
                .expect("a second model")
                .to_string();
            a.connectors[0]
                .limited_models
                .insert(limited.clone(), at(11) + 30 * 60_000);
            a.input(ctrl('p'));
            // The model's panel, then its list.
            a.input(key(KeyCode::Enter));
            for (w, h) in [(120, 40), (80, 24)] {
                let (lines, cursor) = draw(&mut a, w, h);
                show(&format!("{l:?} {w}x{h} model picker"), &lines);
                let head = row_of(&lines, title).expect("its title");
                assert!(lines[head].contains(crate::texts::key_esc()));
                assert!(has(&lines, &format!("› {filter}")));
                assert_eq!(cursor.map(|c| c.1), Some(head as u16 + 2));
                assert!(has(&lines, "Claude Perso"));
                let account = row_of(&lines, "Claude Perso").unwrap();
                assert!(lines[account + 1].contains("perso@example.test"));
                assert!(has(&lines, "OpenAI"));
                let row = row_of(&lines, &crate::texts::model_label(&limited)).expect("its row");
                assert!(lines[row].contains(back), "{}", lines[row]);
            }
            let perso = row_of(&draw(&mut a, 120, 40).0, "Claude Perso").expect("a header");
            assert!(draw(&mut a, 120, 40).0[perso].contains("━━━─────"));
            // Typed: only what matches stays, the first one highlighted.
            type_text(&mut a, "gpt");
            let (lines, _) = draw(&mut a, 120, 40);
            show(&format!("{l:?} 120x40 model picker filtered"), &lines);
            assert!(!has(&lines, &crate::texts::model_label(&limited)));
            assert!(has(&lines, "OpenAI"));
            a.input(key(KeyCode::Enter));
            assert!(a.overlay.is_none());
            assert!(a.port.count("pick a openai/") == 1);
        });
    }
}

#[test]
fn the_palette_offers_actions_conversations_and_messages() {
    for (l, title, action) in [
        (Lang::En, "Commands", "New conversation"),
        (Lang::Fr, "Commandes", "Nouvelle conversation"),
    ] {
        in_lang(l, || {
            let mut a = app();
            a.input(ctrl('k'));
            let (lines, _) = draw(&mut a, 120, 40);
            show(&format!("{l:?} 120x40 palette"), &lines);
            assert!(has(&lines, title));
            assert!(has(&lines, "Actions"));
            let row = row_of(&lines, action).expect("an action");
            assert!(lines[row].contains("Ctrl+N"));
            // Reach the first conversation through the actual entries: more actions must not
            // require a taller terminal, and the selection must scroll its group into view.
            let (conversation, name) = match &a.overlay {
                Some(Overlay::Palette(s)) => s
                    .entries(&a.family_rows(), &a.actions(), &a.model_entries())
                    .into_iter()
                    .enumerate()
                    .find_map(|(k, entry)| match entry {
                        Entry::Conversation(meta) => Some((k, crate::items::title(&meta))),
                        _ => None,
                    })
                    .expect("a conversation after the actions"),
                _ => panic!("the palette stays open"),
            };
            for _ in 0..conversation {
                a.input(key(KeyCode::Down));
            }
            assert!(matches!(&a.overlay, Some(Overlay::Palette(s)) if s.sel == conversation));
            for (w, h) in [(80, 24), (120, 40)] {
                let (lines, _) = draw(&mut a, w, h);
                show(
                    &format!("{l:?} {w}x{h} palette conversation reached"),
                    &lines,
                );
                assert!(has(&lines, "Conversations"), "{lines:#?}");
                assert!(has(&lines, &name), "{lines:#?}");
            }

            type_text(&mut a, "flux");
            if let Some(Overlay::Palette(s)) = &mut a.overlay {
                s.sent = "flux".into();
                s.found = Some(Found {
                    hits: vec![Hit {
                        conversation: "b".into(),
                        index: 4,
                        kind: Kind::Agent,
                        date: at(9),
                        snippet: "…on garde un seul flux d'événements, et chaque vue s'y abonne…"
                            .into(),
                        found: std::iter::once(20..24).collect(),
                    }],
                    partial: true,
                });
            }
            let (lines, cursor) = draw(&mut a, 80, 24);
            show(&format!("{l:?} 80x24 palette search"), &lines);
            assert!(has(&lines, "› flux"));
            assert!(!has(&lines, action), "no action holds the word");
            assert!(has(&lines, "Conversations"));
            assert!(has(&lines, crate::texts::search_messages()));
            assert!(has(&lines, "un seul flux d'événements"));
            assert!(has(&lines, crate::texts::search_indexing()));
            let field = row_of(&lines, "› flux").expect("the field");
            assert_eq!(cursor.map(|c| c.1), Some(field as u16));
        });
    }
    // An action runs from it.
    in_lang(Lang::En, || {
        let mut a = app();
        a.input(ctrl('k'));
        type_text(&mut a, "keyboard");
        a.input(key(KeyCode::Enter));
        assert!(matches!(a.overlay, Some(Overlay::Help(_))));
    });
}

#[test]
fn the_keys_in_a_dialog() {
    for (l, title, quit, more) in [
        (
            Lang::En,
            "Keyboard shortcuts",
            "Quit",
            "The other shortcuts",
        ),
        (
            Lang::Fr,
            "Raccourcis clavier",
            "Quitter",
            "Les autres raccourcis",
        ),
    ] {
        in_lang(l, || {
            let mut a = app();
            a.input(key(KeyCode::F(1)));
            for (w, h) in [(80, 24), (120, 40)] {
                let (lines, _) = draw(&mut a, w, h);
                show(&format!("{l:?} {w}x{h} keys"), &lines);
                assert!(has(&lines, title));
                assert!(has(&lines, "Ctrl+J"));
                // Where they do not all fit, the last row says so, and the rest scrolls in.
                let lines = if has(&lines, "Ctrl+Q") {
                    lines
                } else {
                    assert!(has(&lines, more), "{lines:#?}");
                    a.input(key(KeyCode::End));
                    let (lines, _) = draw(&mut a, w, h);
                    a.input(key(KeyCode::Home));
                    lines
                };
                let row = row_of(&lines, "Ctrl+Q").expect("quit");
                assert!(lines[row].contains(quit));
            }
            // A letter typed goes to the composer, the dialog goes.
            type_text(&mut a, "x");
            assert!(a.overlay.is_none());
            assert_eq!(a.composer().map(|c| c.text.as_str()), Some("x"));
        });
    }
}

fn click(a: &mut crate::app::App<crate::app::tests::FakePort>, column: u16, row: u16) {
    use crossterm::event::{Event, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
    a.input(Event::Mouse(MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column,
        row,
        modifiers: KeyModifiers::NONE,
    }));
}

/// A dialog takes the mouse: a row clicked is chosen, nothing under it is reached, a click
/// beside it closes it.
#[test]
fn a_dialog_takes_the_mouse() {
    in_lang(Lang::En, || {
        let mut a = app();
        a.input(ctrl('k'));
        // Found by its words, wherever the palette lists it.
        for c in "keyboard".chars() {
            a.input(key(KeyCode::Char(c)));
        }
        let (lines, _) = draw(&mut a, 120, 40);
        // The list's row under the dialog's edge is out of reach.
        let row = row_of(&lines, "Keyboard shortcuts").expect("an action");
        let x = a.areas.dialog.x + 4;
        click(&mut a, x, row as u16);
        assert!(matches!(a.overlay, Some(Overlay::Help(_))));
        draw(&mut a, 120, 40);
        click(&mut a, 0, 0);
        assert!(a.overlay.is_none());
        // Under the palette, the list's rows do nothing.
        a.input(ctrl('k'));
        draw(&mut a, 120, 40);
        let before = a.current.clone();
        let inside = a.areas.dialog;
        click(&mut a, inside.x + 1, inside.y + inside.height - 1);
        assert_eq!(a.current, before);
    });
}

/// The right button on a row of the list opens its menu: its conversation, and the palette
/// with what can be done to it.
#[test]
fn a_right_click_on_a_row_opens_its_menu() {
    use crossterm::event::{Event, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
    in_lang(Lang::En, || {
        let mut a = app();
        draw(&mut a, 120, 40);
        let (y, id) = a
            .areas
            .rows
            .iter()
            .find(|(_, id)| Some(id) != a.current.as_ref())
            .cloned()
            .expect("another row");
        a.input(Event::Mouse(MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Right),
            column: a.areas.list.x + 2,
            row: y,
            modifiers: KeyModifiers::NONE,
        }));
        assert_eq!(a.current.as_deref(), Some(id.as_str()));
        assert!(matches!(a.overlay, Some(Overlay::Palette(_))));
    });
}

/// The signature colors from the palette: each with its swatch, the one in use in bold, the one
/// chosen kept in the settings and drawn at once.
#[test]
fn the_signature_colors_in_a_dialog() {
    for (l, title, red, none) in [
        (Lang::En, "Accent color", "Red", "None"),
        (Lang::Fr, "Couleur d'accent", "Rouge", "Aucune"),
    ] {
        in_lang(l, || {
            use alpaa_engine::palette::{Preset, Signature};
            let mut a = app();
            // Red in use, so that the cursor starts on the first preset.
            a.signature = Signature::Preset(Preset::Red);
            a.input(ctrl('k'));
            type_text(&mut a, title);
            a.input(key(KeyCode::Enter));
            assert!(matches!(a.overlay, Some(Overlay::Signatures(_))));
            for (w, h) in [(80, 24), (120, 40)] {
                let (lines, _) = draw(&mut a, w, h);
                show(&format!("{l:?} {w}x{h} signature colors"), &lines);
                assert!(has(&lines, title));
                assert!(has(&lines, &format!("■  {red}")));
                assert!(has(&lines, &format!("□  {none}")));
            }
            // Down twice from red: amber, kept in the settings.
            a.input(key(KeyCode::Down));
            a.input(key(KeyCode::Down));
            a.input(key(KeyCode::Enter));
            assert!(a.overlay.is_none());
            assert!(a.port.took("signature amber"));
            let amber = Signature::Preset(Preset::Amber);
            assert_eq!(a.signature, amber);
            // The settings still say the default a moment (a host answers late): the choice
            // holds, then the settings win once it is past.
            let now = std::time::Instant::now();
            a.tick(now + std::time::Duration::from_secs(2));
            assert_eq!(a.signature, amber);
            a.tick(now + std::time::Duration::from_secs(8));
            assert_eq!(a.signature, Signature::default());
        });
    }
}

#[test]
fn the_agents_shell_dialog_says_what_git_bash_is_doing_and_sets_the_choice() {
    for (l, installing) in [
        (Lang::Fr, "a1pa installe Git Bash (23 sur 60 Mo)"),
        (Lang::En, "a1pa is installing Git Bash (23 of 60 MB)"),
    ] {
        in_lang(l, || {
            let mut a = app();
            a.run(crate::app::Action::AgentShell);
            a.apply(alpaa_engine::EngineEvent::GitBash(
                alpaa_engine::own_git::GitBash::Fetching {
                    got: 23_500_000,
                    of: 60_087_472,
                },
            ));
            for (w, h) in [(80, 24), (120, 40)] {
                let (lines, _) = draw(&mut a, w, h);
                show(&format!("{l:?} {w}x{h} agents shell"), &lines);
                assert!(has(&lines, alpaa_engine::shell::said::agent_shell()));
                assert!(has(&lines, "* Bash"));
                assert!(has(&lines, installing));
                assert!(has(&lines, "Codex"));
            }
            // Once it is in place, the line goes; PowerShell chosen, kept in the settings.
            a.apply(alpaa_engine::EngineEvent::GitBash(
                alpaa_engine::own_git::GitBash::Ready,
            ));
            assert!(!has(&draw(&mut a, 120, 40).0, installing));
            a.input(key(KeyCode::Down));
            a.input(key(KeyCode::Enter));
            assert!(a.overlay.is_none());
            assert_eq!(a.port.count("shell PowerShell"), 1);
        });
    }
}
