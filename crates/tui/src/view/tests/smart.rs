//! Smart-Compact in the terminal (docs/MEMORY.md §9 bis): the quiet line where it went off, and
//! the palette's choices, for the conversation shown and in the settings.

use alpaa_core::Kind;
use alpaa_engine::EngineEvent;
use alpaa_engine::lang::Lang;
use alpaa_engine::smart::Turned;
use crossterm::event::KeyCode;

use super::{ctrl, draw, has, in_lang, key, row_of, show};
use crate::app::tests::{app, root, type_text};

/// Off before the user's second question: one quiet line there, in each language and size.
#[test]
fn the_thread_says_where_smart_compact_went_off() {
    for (l, line) in [
        (
            Lang::En,
            "Smart-Compact off: the agent manages its own context",
        ),
        (
            Lang::Fr,
            "Smart-Compact coupé : l'agent gère son propre contexte",
        ),
    ] {
        in_lang(l, || {
            let mut a = app();
            if let Some(m) = a.list.iter_mut().find(|m| m.id == "a") {
                m.smart.on = Some(false);
                m.smart.turned = vec![Turned { at: 2, on: false }];
            }
            a.apply(EngineEvent::Logged {
                id: "a".into(),
                roots: vec![
                    root(2, Kind::User, "Oui, et garde la même API publique."),
                    root(3, Kind::Agent, "Entendu : l'API publique ne change pas."),
                ],
            });
            for (w, h) in [(120, 40), (80, 24)] {
                let (lines, _) = draw(&mut a, w, h);
                show(&format!("{l:?} {w}x{h} smart-compact off"), &lines);
                let said = row_of(&lines, line).expect("the line");
                let next = row_of(&lines, "Oui, et garde la même API").expect("the message");
                assert!(said < next, "before the message sent next");
            }
        });
    }
}

/// The palette turns it off for the conversation shown (its own choice), and offers it back to
/// the settings once it chose; the setting has its own entry.
#[test]
fn the_palette_turns_it_off_here_and_in_the_settings() {
    in_lang(Lang::En, || {
        let mut a = app();
        a.input(ctrl('k'));
        type_text(&mut a, "smart");
        let (lines, _) = draw(&mut a, 120, 40);
        show("En 120x40 palette smart-compact", &lines);
        assert!(has(&lines, "Smart-Compact: turn off for this conversation"));
        assert!(has(&lines, "Smart-Compact: turn off in settings"));
        assert!(!has(&lines, "as in settings for this conversation"));
        a.input(key(KeyCode::Enter));
        assert!(a.port.took("compact a Some(false)"));
        assert_eq!(a.smart(), Some((false, true)));
        a.input(ctrl('k'));
        type_text(&mut a, "smart");
        let (lines, _) = draw(&mut a, 120, 40);
        assert!(has(&lines, "Smart-Compact: turn on for this conversation"));
        assert!(has(
            &lines,
            "Smart-Compact: as in settings for this conversation"
        ));
    });
}

/// The adversarial review, for a conversation whose coding agent takes a1pa's skills (an
/// account's, in a folder): turned off here (its own choice), offered back to the settings once
/// it chose; the setting has its own entry. A chat with no folder has none of its own.
#[test]
fn the_palette_turns_the_review_off_here_and_in_the_settings() {
    in_lang(Lang::En, || {
        let mut a = app();
        a.input(ctrl('k'));
        type_text(&mut a, "adversarial");
        let (lines, _) = draw(&mut a, 120, 40);
        assert!(!has(&lines, "in this conversation"), "no folder: a chat");
        assert!(has(&lines, "Adversarial review: turn off in settings"));
        a.input(key(KeyCode::Esc));
        if let Some(m) = a.list.iter_mut().find(|m| m.id == "a") {
            m.folders = vec!["/work/app".into()];
        }
        a.input(ctrl('k'));
        type_text(&mut a, "adversarial");
        let (lines, _) = draw(&mut a, 120, 40);
        show("En 120x40 palette adversarial review", &lines);
        assert!(has(
            &lines,
            "Adversarial review: turn off in this conversation"
        ));
        a.input(key(KeyCode::Enter));
        assert!(a.port.took("review a Some(false)"));
        assert_eq!(a.review(), Some((false, true)));
        a.input(ctrl('k'));
        type_text(&mut a, "adversarial");
        let (lines, _) = draw(&mut a, 120, 40);
        assert!(has(
            &lines,
            "Adversarial review: turn on in this conversation"
        ));
        assert!(has(
            &lines,
            "Adversarial review: as in settings for this conversation"
        ));
    });
}

/// The API keys' cache kept an hour, a setting of the memory: the palette turns it on, in each
/// language.
#[test]
fn the_palette_keeps_the_cache_an_hour() {
    for (l, typed, entry) in [
        (
            Lang::Fr,
            "cache",
            "Garder le cache une heure (clés Anthropic)",
        ),
        (Lang::En, "cache", "Keep the cache an hour (Anthropic keys)"),
    ] {
        in_lang(l, || {
            let mut a = app();
            a.input(ctrl('k'));
            type_text(&mut a, typed);
            for (w, h) in [(120, 40), (80, 24)] {
                let (lines, _) = draw(&mut a, w, h);
                show(&format!("{l:?} {w}x{h} palette long cache"), &lines);
                assert!(has(&lines, entry), "{lines:#?}");
            }
            a.input(key(KeyCode::Enter));
            assert!(a.port.took("long_cache true"));
        });
    }
}
