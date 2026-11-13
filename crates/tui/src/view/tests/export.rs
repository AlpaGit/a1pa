//! Exporting the conversation shown in the terminal: the dialog chooses the format and the tool
//! steps, then copies or saves the text the host makes, saved in the terminal's folder under the
//! conversation's title.

use alpaa_engine::export::Format;
use alpaa_engine::lang::Lang;
use crossterm::event::KeyCode;

use super::{ctrl, draw, has, in_lang, key, show};
use crate::app::Overlay;
use crate::app::tests::{app, type_text};
use crate::port::Msg;

#[test]
fn the_export_dialog_copies_or_saves_what_the_host_made() {
    for (l, steps) in [
        (Lang::En, "With the tool steps"),
        (Lang::Fr, "Avec les étapes d'outils"),
    ] {
        in_lang(l, || {
            let mut a = app();
            a.input(ctrl('k'));
            type_text(&mut a, "export");
            a.input(key(KeyCode::Enter));
            assert!(matches!(a.overlay, Some(Overlay::Export(_))));
            for (w, h) in [(120, 40), (80, 24)] {
                let (lines, _) = draw(&mut a, w, h);
                show(&format!("{l:?} {w}x{h} export"), &lines);
                assert!(has(&lines, "Markdown") && has(&lines, "JSON"), "{lines:?}");
                assert!(has(&lines, steps), "{lines:?}");
            }
            // JSON, the steps ticked, then saved (the row highlighted at the end).
            for _ in 0..3 {
                a.input(key(KeyCode::Up));
            }
            a.input(key(KeyCode::Enter));
            a.input(key(KeyCode::Down));
            a.input(key(KeyCode::Enter));
            a.input(key(KeyCode::Down));
            a.input(key(KeyCode::Down));
            a.input(key(KeyCode::Enter));
            assert!(a.port.took("export a Json true true"), "asked of the host");
            assert!(a.overlay.is_none());
            assert!(a.exporting, "said on its way");
            a.handle(Msg::ConversationExport {
                id: "a".into(),
                format: Format::Json,
                save: true,
                text: Some(Some("{}".into())),
            });
            let file = std::env::current_dir()
                .unwrap()
                .join("Architecture du flux d'événements.json");
            assert!(
                a.port.took(&format!("save {} {{}}", file.display())),
                "saved in the terminal's folder, under its title"
            );
            // Copied: the text goes to the clipboards.
            a.handle(Msg::ConversationExport {
                id: "a".into(),
                format: Format::Markdown,
                save: false,
                text: Some(Some("# A".into())),
            });
            assert_eq!(a.copied.as_deref(), Some("# A"));
        });
    }
}
