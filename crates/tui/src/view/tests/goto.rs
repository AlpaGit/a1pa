//! Going to a message in the terminal: Ctrl+G lists the messages sent in the conversation shown,
//! Enter opens the thread on the one highlighted, Ctrl+C copies it as it was logged, Ctrl+E edits
//! it in a dialog whose Enter sends it on a branch with its files; what an edit holds is kept at
//! each key, and a branch the host did not answer for is found in the list.

use std::time::Instant;

use alpaa_engine::goto::{Sent, Sents};
use alpaa_engine::lang::Lang;
use crossterm::event::KeyCode;

use super::{ctrl, draw, has, in_lang, key, show};
use crate::app::Overlay;
use crate::app::tests::{app, at, meta, type_text};
use crate::port::Msg;

const FILES: &str = "Look at this\n\nnotes.txt:\n```file\nthe host\n```";

/// Two messages, sent 3 minutes and 2 hours before `now` (ms since the epoch).
fn sents(now: i64) -> Sents {
    let item = |first: u64, snippet: &str, files: &[&str], ago: i64| Sent {
        first,
        date: now - ago,
        snippet: snippet.into(),
        found: vec![],
        files: files.iter().map(|f| f.to_string()).collect(),
        images: 0,
    };
    Sents {
        items: vec![
            item(4, "Rename the parser module", &[], 180_000),
            item(0, "Look at this", &["notes.txt"], 7_200_000),
        ],
        partial: false,
        older: true,
    }
}

#[test]
fn a_message_sent_is_gone_to_and_copied() {
    for (l, older, go, ago) in [
        (
            Lang::En,
            "Older ones are found by their words.",
            "go",
            "3 min ago",
        ),
        (
            Lang::Fr,
            "Les plus anciens se trouvent par leurs mots.",
            "aller",
            "il y a 3 min",
        ),
    ] {
        in_lang(l, || {
            let mut a = app();
            a.input(ctrl('g'));
            assert!(matches!(a.overlay, Some(Overlay::Goto(_))));
            assert!(a.port.took("sent in a \"\" 1"), "the latest first");
            a.handle(Msg::SentIn(1, String::new(), sents(a.now_ms)));
            for (w, h) in [(120, 40), (80, 24)] {
                let (lines, _) = draw(&mut a, w, h);
                show(&format!("{l:?} {w}x{h} goto"), &lines);
                assert!(has(&lines, "Rename the parser module"), "{lines:?}");
                assert!(has(&lines, ago), "when it was sent: {lines:?}");
                assert!(has(&lines, older), "{lines:?}");
                assert!(has(&lines, go), "its keys: {lines:?}");
            }
            // Its text read on the host, then copied as logged; the dialog stays.
            a.input(key(KeyCode::Down));
            a.input(ctrl('c'));
            assert!(a.port.took("sent text a 0 2"));
            a.handle(Msg::SentText(2, Some(FILES.into())));
            assert_eq!(a.take_copied(Instant::now()).as_deref(), Some(FILES));
            assert!(matches!(a.overlay, Some(Overlay::Goto(_))));
            // Enter: the thread opens on it.
            a.input(key(KeyCode::Enter));
            assert!(a.overlay.is_none());
            assert_eq!(a.thread().and_then(|t| t.reveal), Some(0));
        });
    }
}

#[test]
fn an_edit_goes_on_a_branch_with_its_files() {
    for l in [Lang::En, Lang::Fr] {
        in_lang(l, || {
            let mut a = app();
            a.input(ctrl('g'));
            a.handle(Msg::SentIn(1, String::new(), sents(a.now_ms)));
            a.input(key(KeyCode::Down));
            a.input(ctrl('e'));
            a.handle(Msg::SentText(2, Some(FILES.into())));
            let Some(Overlay::EditSent(d)) = &a.overlay else {
                panic!("the edit's dialog");
            };
            assert_eq!(d.input.text, "Look at this", "its words, its files apart");
            for (w, h) in [(120, 40), (80, 24)] {
                let (lines, _) = draw(&mut a, w, h);
                show(&format!("{l:?} {w}x{h} edit sent"), &lines);
                assert!(has(&lines, "Look at this"), "{lines:?}");
                assert!(has(&lines, "notes.txt"), "the files that go: {lines:?}");
            }
            // What was typed is kept at each key: closed any way, it comes back with the same
            // message.
            type_text(&mut a, " please");
            a.input(ctrl('k'));
            a.input(key(KeyCode::Esc));
            a.input(ctrl('g'));
            a.handle(Msg::SentIn(3, String::new(), sents(a.now_ms)));
            a.input(key(KeyCode::Down));
            a.input(ctrl('e'));
            a.handle(Msg::SentText(4, Some(FILES.into())));
            a.input(key(KeyCode::Enter));
            assert!(a.port.took(&format!(
                "branch a 0 {:?}",
                "Look at this please\n\nnotes.txt:\n```file\nthe host\n```"
            )));
            // No answer from the host: the branch it made meanwhile opens all the same.
            let mut made = meta("branch", "", at(10));
            made.parent = Some(alpaa_engine::conversations::Parent {
                id: "a".into(),
                at: 0,
            });
            made.created = alpaa_engine::conversations::now_ms() + 1;
            a.list.insert(0, made);
            a.handle(Msg::Branched {
                from: "a".into(),
                first: 0,
                made: None,
            });
            assert!(a.overlay.is_none());
            assert_eq!(a.current.as_deref(), Some("branch"));
        });
    }
}

/// A message far from the end opens in a window around it, in place of what a turn in the
/// background logged: what is logged meanwhile stays out, a page asked before is left, the end's
/// failure still shows, going down loads the next page, and the end comes back on Ctrl+End, the
/// window shown until it comes, and what was logged while its page was read too.
#[test]
fn a_far_message_opens_in_a_window_and_the_end_comes_back() {
    use crate::app::tests::root;
    use alpaa_core::Kind;
    use alpaa_engine::{EngineEvent, Failure, FailureKind};
    let page = |a: &mut crate::app::App<_>, from: u64, to: u64| {
        let roots = (from..to)
            .map(|i| root(i, Kind::User, &format!("message {i}")))
            .collect();
        a.apply(EngineEvent::Messages {
            id: "b".into(),
            from,
            roots,
        });
    };
    let logged = |a: &mut crate::app::App<_>, i: u64| {
        a.apply(EngineEvent::Logged {
            id: "b".into(),
            roots: vec![root(i, Kind::User, &format!("message {i}"))],
        });
    };
    in_lang(Lang::En, || {
        let mut a = app();
        logged(&mut a, 999);
        a.reveal("b", 100);
        a.apply(EngineEvent::Opened {
            id: "b".into(),
            count: 1000,
        });
        assert!(
            a.port.took("load b 50..300"),
            "a page around it, not the end"
        );
        page(&mut a, 50, 300);
        logged(&mut a, 1000);
        page(&mut a, 900, 1000);
        let t = a.thread().unwrap();
        assert_eq!(
            (t.roots.len(), t.count),
            (250, Some(1001)),
            "the window alone"
        );
        a.apply(EngineEvent::Failure {
            id: "b".into(),
            failure: Failure {
                kind: FailureKind::Down,
                text: "the service is down".into(),
                connector: None,
                folder: None,
            },
        });
        let (lines, _) = draw(&mut a, 80, 24);
        show("En 80x24 far message", &lines);
        assert_eq!(
            super::row_of(&lines, "message 100"),
            Some(5),
            "at the top: {lines:?}"
        );
        assert!(has(&lines, "Jump to bottom"), "{lines:?}");
        // Its end near: the next page; its last line says what follows, then what waits now.
        a.load_newer();
        assert!(a.port.took("load b 300..500"));
        page(&mut a, 300, 500);
        a.scroll(100_000);
        let (lines, _) = draw(&mut a, 80, 24);
        show("En 80x24 far message, its end", &lines);
        assert!(
            a.port.took("load b 500..700"),
            "the next page, near its end"
        );
        let newer = super::row_of(&lines, "501 newer messages below");
        let down = super::row_of(&lines, "the service is down");
        assert!(newer.is_some() && newer < down, "{lines:?}");
        // The end, asked for: the window shows until its last page comes, then follows; what was
        // logged while that page was read comes too.
        a.input(ctrl_end());
        draw(&mut a, 80, 24);
        assert!(a.port.took("load b 801..1001"));
        assert_eq!(
            a.thread().map(|t| t.roots.len()),
            Some(450),
            "nothing flashes"
        );
        page(&mut a, 801, 1000);
        assert!(a.port.took("load b 1000..1001"));
        page(&mut a, 1000, 1001);
        let (lines, _) = draw(&mut a, 80, 24);
        assert!(has(&lines, "message 1000"), "{lines:?}");
        assert!(a.thread().is_some_and(|t| !t.detached() && t.scroll.follow));
    });
}

fn ctrl_end() -> crossterm::event::Event {
    use crossterm::event::{Event, KeyEvent, KeyModifiers};
    Event::Key(KeyEvent::new(KeyCode::End, KeyModifiers::CONTROL))
}
