//! "Work in a copy" in the terminal's palette: offered for a conversation tied to a folder that
//! has nothing said yet, asked of the host, and what came of it in the status line.

use alpaa_engine::EngineEvent;
use alpaa_engine::copies::{CopyFailed, Made, StepFailed, StepWhy, WorkCopy};
use alpaa_engine::lang::Lang;
use crossterm::event::KeyCode;

use super::{ctrl, draw, has, in_lang, key, show};
use crate::app::tests::{app, type_text};
use crate::port::Msg;

#[test]
fn a_copy_is_offered_asked_and_said() {
    for (l, action, making, made) in [
        (
            Lang::Fr,
            "Travailler dans une copie",
            "Copie du dépôt",
            "Dans une copie, sur a1pa/fix-parser",
        ),
        (
            Lang::En,
            "Work in a copy",
            "Copying the repository",
            "In a copy, on a1pa/fix-parser",
        ),
    ] {
        in_lang(l, || {
            let mut a = app();
            let mut list = a.list.clone();
            list[1].folders = vec!["D:/work/shop".into()];
            a.apply(EngineEvent::Conversations(list.clone()));
            a.select("b");
            a.apply(EngineEvent::Opened {
                id: "b".into(),
                count: 0,
            });
            a.input(ctrl('k'));
            type_text(&mut a, action);
            a.input(key(KeyCode::Enter));
            assert!(a.port.took("work_in_copy b"));
            let (lines, _) = draw(&mut a, 120, 40);
            show(&format!("{l:?} 120x40 copy-making"), &lines);
            assert!(has(&lines, making));

            list[1].folders = vec!["C:/data/copies/shop-1a2b3c4d/bright-otter".into()];
            list[1].copy = Some(WorkCopy {
                repo: "D:/work/shop".into(),
                path: "C:/data/copies/shop-1a2b3c4d/bright-otter".into(),
                branch: "a1pa/fix-parser".into(),
                base: "origin/main".into(),
                at: "4f2a9c0".into(),
                named: true,
                ..WorkCopy::default()
            });
            a.apply(EngineEvent::Conversations(list.clone()));
            a.handle(Msg::CopyMade {
                id: "b".into(),
                line: alpaa_engine::copies::said::made_line(&Made {
                    copy: list[1].copy.clone().unwrap(),
                    failed: Vec::new(),
                }),
            });
            for (w, h) in [(80, 24), (120, 40)] {
                let (lines, _) = draw(&mut a, w, h);
                show(&format!("{l:?} {w}x{h} copy-made"), &lines);
                assert!(has(&lines, made), "{w}x{h}");
            }
            // Made: no longer offered.
            a.input(ctrl('k'));
            type_text(&mut a, action);
            a.input(key(KeyCode::Enter));
            assert_eq!(a.port.count("work_in_copy"), 1);

            a.handle(Msg::CopyMade {
                id: "b".into(),
                line: alpaa_engine::copies::said::failure(&CopyFailed::NotRepo),
            });
            assert!(has(
                &draw(&mut a, 120, 40).0,
                alpaa_engine::copies::said::not_repo()
            ));

            // A setup step that failed: why, and the last line it wrote.
            a.handle(Msg::CopyMade {
                id: "b".into(),
                line: alpaa_engine::copies::said::made_line(&Made {
                    copy: list[1].copy.clone().unwrap(),
                    failed: vec![StepFailed {
                        line: "sh scripts/setup.sh".into(),
                        why: StepWhy::Exit(Some(1)),
                        said: Some("npm ERR! Missing script: setup".into()),
                    }],
                }),
            });
            for (w, h) in [(80, 24), (120, 40)] {
                let (lines, _) = draw(&mut a, w, h);
                show(&format!("{l:?} {w}x{h} copy-failed"), &lines);
                assert!(has(&lines, "sh scripts/setup.sh"), "{w}x{h}");
            }

            // A pull request from a fork: its held setup is said over the branch's line.
            if let Some(c) = list[1].copy.as_mut() {
                c.held = true;
            }
            a.apply(EngineEvent::Conversations(list.clone()));
            let (lines, _) = draw(&mut a, 120, 40);
            show(&format!("{l:?} 120x40 copy-held"), &lines);
            assert!(has(&lines, alpaa_engine::copies::said::held()));
        });
    }
}
