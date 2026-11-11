//! A sent message's files (`alpaa_engine::sent_files`): said by their names on a line before its
//! words, never the fences a model reads.

use alpaa_core::Kind;
use alpaa_engine::EngineEvent;
use alpaa_engine::lang::Lang;

use super::{draw, has, in_lang, show};
use crate::app::tests::{app, root};

#[test]
fn a_sent_messages_files_show_by_their_names() {
    for l in [Lang::Fr, Lang::En] {
        in_lang(l, || {
            let mut a = app();
            a.apply(EngineEvent::Logged {
                id: "a".into(),
                roots: vec![root(
                    2,
                    Kind::User,
                    "Regarde ce fichier.\n\nlexer.rs:\n```\npub fn words() {}\n```",
                )],
            });
            for (w, h) in [(80, 24), (120, 40)] {
                let (lines, _) = draw(&mut a, w, h);
                show(&format!("{l:?} {w}x{h} sent-files"), &lines);
                assert!(has(&lines, "[lexer.rs]") && has(&lines, "Regarde ce fichier."));
                assert!(!has(&lines, "```") && !has(&lines, "pub fn words"));
            }
        });
    }
}
