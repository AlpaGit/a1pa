//! Starting fresh with the key points: the brief written into its dialog as the engine tells it,
//! taken over by typing, started with Enter; the new conversation and the old one name each
//! other above the composer.

use alpaa_engine::EngineEvent;
use alpaa_engine::fresh::BriefUpdate;
use alpaa_engine::lang::Lang;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use super::{draw, has, in_lang, key, show};
use crate::app::tests::{app, meta, type_text};
use crate::app::{Action, Overlay};
use crate::port::Msg;

#[test]
fn a_brief_is_written_changed_then_starts_a_conversation_linked_both_ways() {
    for (l, title, writing, from, next) in [
        (
            Lang::Fr,
            "Les points clés de « Architecture du flux d'événements »",
            "Préparation des points clés",
            "Reprise de « Architecture du flux d'événements »",
            "Suite dans « La suite »",
        ),
        (
            Lang::En,
            "The key points of “Architecture du flux d'événements”",
            "Preparing the key points",
            "Carries on from “Architecture du flux d'événements”",
            "Continued in “La suite”",
        ),
    ] {
        in_lang(l, || {
            let mut a = app();
            a.run(Action::StartFresh);
            assert!(matches!(a.overlay, Some(Overlay::Fresh(_))));
            assert!(a.port.took("fresh a Brief"));
            let brief = |a: &mut crate::app::App<_>, update| {
                a.apply(EngineEvent::Brief {
                    id: "a".into(),
                    update,
                })
            };
            // None came: why, on its own lines, and Ctrl+R writes it again.
            brief(
                &mut a,
                BriefUpdate::Failed(Some(alpaa_engine::side::SideFailure::Limit(None))),
            );
            let (lines, _) = draw(&mut a, 80, 24);
            show(&format!("{l:?} 80x24 fresh-failed"), &lines);
            assert!(has(&lines, "Ctrl+R"), "{lines:#?}");
            a.input(super::ctrl('r'));
            assert_eq!(a.port.count("fresh a Brief"), 2);
            brief(
                &mut a,
                BriefUpdate::Text("## Décisions\n- Une seule".into()),
            );
            let (lines, _) = draw(&mut a, 80, 24);
            assert!(has(&lines, title) && has(&lines, writing), "{lines:#?}");
            assert!(has(&lines, "- Une seule"), "{lines:#?}");
            // A first Escape stops the brief being written, what it wrote kept; a second closes.
            let (stop, close) = (crate::texts::stop(), crate::texts::close());
            assert!(has(&lines, &format!("Esc {stop}")), "{lines:#?}");
            a.input(key(KeyCode::Esc));
            assert!(a.port.took("fresh a Stop"));
            assert!(
                matches!(&a.overlay, Some(Overlay::Fresh(d)) if d.input.text == "## Décisions\n- Une seule")
            );
            brief(&mut a, BriefUpdate::Failed(None));
            let (lines, _) = draw(&mut a, 80, 24);
            show(&format!("{l:?} 80x24 fresh-stopped"), &lines);
            assert!(has(&lines, &format!("Esc {close}")), "{lines:#?}");
            assert!(has(&lines, "- Une seule"), "{lines:#?}");
            // Written again on a gesture.
            a.input(super::ctrl('r'));
            assert_eq!(a.port.count("fresh a Brief"), 3);
            let done =
                "## Décisions\n- Une seule file, pour l'ordre.\n\n## Reste à faire\n- Les tests";
            brief(&mut a, BriefUpdate::Done(done.into()));
            for (w, h) in [(80, 24), (120, 40)] {
                let (lines, _) = draw(&mut a, w, h);
                show(&format!("{l:?} {w}x{h} fresh-brief"), &lines);
                assert!(has(&lines, "## Reste à faire"), "{lines:#?}");
                assert!(!has(&lines, writing), "{lines:#?}");
            }
            // Typed: the field is the user's; what the engine tells no longer replaces it.
            type_text(&mut a, " et la doc");
            a.input(crossterm::event::Event::Key(KeyEvent::new(
                KeyCode::Enter,
                KeyModifiers::SHIFT,
            )));
            type_text(&mut a, "- Le terminal");
            brief(&mut a, BriefUpdate::Done("Autre chose".into()));
            let text = format!("{done} et la doc\n- Le terminal");
            assert!(matches!(&a.overlay, Some(Overlay::Fresh(d)) if d.input.text == text));
            // Closed and opened again: what was typed is there, nothing asked twice.
            a.input(key(KeyCode::Esc));
            assert!(a.overlay.is_none());
            a.run(Action::StartFresh);
            assert!(matches!(&a.overlay, Some(Overlay::Fresh(d)) if d.input.text == text));
            assert_eq!(a.port.count("fresh a Brief"), 3, "nothing asked again");
            // Over words typed, it is never written again.
            let (lines, _) = draw(&mut a, 120, 40);
            assert!(!has(&lines, "Ctrl+R"), "{lines:#?}");
            a.input(key(KeyCode::Enter));
            assert!(a.port.took(&format!("fresh a Start({text:?})")));
            a.handle(Msg::Fresh {
                from: "a".into(),
                made: Some("n".into()),
            });
            assert_eq!(a.current.as_deref(), Some("n"));
            assert!(a.overlay.is_none());
            // The new conversation names the one it carries on from; the old one, its sequel.
            let mut list = a.list.clone();
            let mut new = meta("n", "La suite", 1);
            new.carries_on = Some("a".into());
            list.push(new);
            a.apply(EngineEvent::Conversations(list));
            let (lines, _) = draw(&mut a, 120, 40);
            show(&format!("{l:?} 120x40 fresh-from"), &lines);
            assert!(has(&lines, from), "{lines:#?}");
            assert!(a.actions().contains(&Action::OpenFreshFrom));
            a.run(Action::OpenFreshFrom);
            assert_eq!(a.current.as_deref(), Some("a"));
            let (lines, _) = draw(&mut a, 120, 40);
            assert!(has(&lines, next), "{lines:#?}");
        });
    }
}
