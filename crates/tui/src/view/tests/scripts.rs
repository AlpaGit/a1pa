//! The project's scripts in the terminal: each with where it stands (a failure, a service up on
//! its port, one never run), the folder they run in, the end of the highlighted one's output and
//! its key; the reasons none is offered.

use std::path::PathBuf;

use alpaa_engine::EngineEvent;
use alpaa_engine::lang::Lang;
use alpaa_engine::scripts::{Listed, Output, Run, Script, State, Unoffered};

use super::{draw, has, in_lang, show};
use crate::app::Action;
use crate::app::tests::app;
use crate::port::Msg;

fn script(name: &str, service: bool) -> Script {
    Script {
        name: name.into(),
        run: format!("run {name}"),
        service,
        health: None,
    }
}

fn run(name: &str, service: bool, state: State, port: Option<u16>) -> Run {
    Run {
        root: PathBuf::from("/work/shop"),
        name: name.into(),
        service,
        state,
        port,
        started: 0,
    }
}

#[test]
fn the_scripts_dialog_says_where_each_stands_and_the_output_highlighted() {
    for (l, failed, up, key) in [
        (Lang::En, "Failed (code 1)", "Up, port 41234", "Enter run"),
        (
            Lang::Fr,
            "Échec (code 1)",
            "En marche, port 41234",
            "Entrée lancer",
        ),
    ] {
        in_lang(l, || {
            let mut a = app();
            if let Some(m) = a.list.iter_mut().find(|m| m.id == "a") {
                m.folders = vec![PathBuf::from("/work/shop")];
            }
            a.run(Action::Scripts);
            a.handle(Msg::Scripts {
                n: 1,
                id: "a".into(),
                listed: Some(Ok(Listed {
                    root: PathBuf::from("/work/shop"),
                    scripts: vec![
                        script("lint", false),
                        script("test", false),
                        script("web", true),
                    ],
                })),
            });
            a.handle(Msg::Engine(Box::new(EngineEvent::Scripts(vec![
                run("lint", false, State::Exited(Some(1)), None),
                run("web", true, State::Healthy, Some(41234)),
            ]))));
            let now = a.now;
            a.tick(now);
            a.handle(Msg::ScriptOutput {
                id: "a".into(),
                name: "lint".into(),
                out: Some(Output {
                    seq: 1,
                    text: Some("    Checking shop\nerror: could not compile `shop`\n".into()),
                }),
            });
            for (w, h) in [(120, 40), (80, 24)] {
                let (lines, _) = draw(&mut a, w, h);
                show(&format!("{l:?} {w}x{h} scripts"), &lines);
                assert!(has(&lines, failed) && has(&lines, up), "{lines:?}");
                assert!(has(&lines, "/work/shop"), "{lines:?}");
                assert!(has(&lines, "could not compile"), "{lines:?}");
                assert!(has(&lines, key), "{lines:?}");
            }
            // A file that does not read: why, in a line.
            a.handle(Msg::Scripts {
                n: 1,
                id: "a".into(),
                listed: Some(Err(Unoffered::Unreadable("expected `=`".into()))),
            });
            let (lines, _) = draw(&mut a, 80, 24);
            show(&format!("{l:?} 80x24 scripts unreadable"), &lines);
            assert!(has(&lines, "expected `=`"), "{lines:?}");
        });
    }
}
