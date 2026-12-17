//! A fork of the conversation shown: from the palette, opened once the host made it, offered
//! back a moment, Ctrl+Z putting it in the trash and the original back.

use super::*;
use crate::app::tests::{app, meta};
use crate::port::Msg;

#[test]
fn a_fork_opens_once_made_and_ctrl_z_takes_it_back() {
    for (l, undo) in [
        (Lang::Fr, "Conversation forkée   Ctrl+Z annuler"),
        (Lang::En, "Conversation forked   Ctrl+Z undo"),
    ] {
        in_lang(l, || {
            let mut a = app();
            a.select("a");
            a.run(crate::app::Action::Fork);
            assert_eq!(a.port.count("fork a"), 1);
            assert_eq!(
                a.current.as_deref(),
                Some("a"),
                "nothing opens before it is made"
            );
            let mut made = meta("a-fork", "Fork", 1);
            made.forked = Some(alpaa_engine::conversations::Parent {
                id: "a".into(),
                at: 2,
            });
            a.handle(Msg::Forked {
                from: "a".into(),
                made: Some(Box::new(made)),
            });
            assert_eq!(a.current.as_deref(), Some("a-fork"));
            for (w, h) in [(80, 24), (120, 40)] {
                let (lines, _) = draw(&mut a, w, h);
                show(&format!("{l:?} {w}x{h} forked, undo offered"), &lines);
                assert!(
                    lines[h as usize - 1].contains(undo),
                    "{}",
                    lines[h as usize - 1]
                );
            }
            a.input(ctrl('z'));
            assert_eq!(a.port.count("trash a-fork"), 1);
            assert_eq!(a.current.as_deref(), Some("a"));
            // One the host could not make is said, nothing opened.
            a.handle(Msg::Forked {
                from: "a".into(),
                made: None,
            });
            assert_eq!(
                a.said_line.as_deref(),
                Some(alpaa_engine::fork::said::fork_failed())
            );
            assert_eq!(a.current.as_deref(), Some("a"));
        });
    }
}
