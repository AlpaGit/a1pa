//! The editor's selection in the terminal (`alpaa_engine::editor`): a piece joined shows by the
//! end of its path above the field, and a read that brought nothing says why on the status line.

use alpaa_engine::conversations::Attachment;
use alpaa_engine::editor::Miss;
use alpaa_engine::lang::Lang;

use super::{draw, has, in_lang, show};
use crate::app::tests::app;
use crate::port::Msg;

#[test]
fn a_piece_shows_by_its_place_and_a_miss_says_why() {
    for (l, miss) in [(Lang::Fr, "Aucun éditeur"), (Lang::En, "No editor:")] {
        in_lang(l, || {
            let mut a = app();
            let id = a.current.clone().unwrap();
            a.handle(Msg::Joined {
                id: id.clone(),
                files: vec![Attachment {
                    id: "x".into(),
                    name: "src/lib.rs:14-18".into(),
                }],
                failed: 0,
            });
            a.handle(Msg::Editor {
                id,
                picked: Err(Miss::NoEditor),
            });
            for (w, h) in [(80, 24), (120, 40)] {
                let (lines, _) = draw(&mut a, w, h);
                show(&format!("{l:?} {w}x{h} editor"), &lines);
                assert!(has(&lines, "lib.rs:14-18") && !has(&lines, "src/lib.rs"));
                assert!(has(&lines, miss));
            }
            // An editor linked to a `claude` already: not read, and said in 80 columns too.
            let id = a.current.clone().unwrap();
            a.handle(Msg::Editor {
                id,
                picked: Err(Miss::Linked),
            });
            for (w, h) in [(80, 24), (120, 40)] {
                let (lines, _) = draw(&mut a, w, h);
                show(&format!("{l:?} {w}x{h} editor-linked"), &lines);
                assert!(has(&lines, "Claude Code"));
            }
        });
    }
}
