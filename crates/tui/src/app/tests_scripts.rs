//! The project's scripts from the terminal: the dialog reads them, Enter runs or stops the one
//! highlighted, its output is read while it shows; the palette finds the same gestures.

use std::path::PathBuf;

use alpaa_engine::EngineEvent;
use alpaa_engine::scripts::{Listed, Output, Run, Script, State};
use crossterm::event::KeyCode;

use super::overlay::{Action, Entry, Overlay};
use super::tests::{app, key};
use super::{App, ScriptAct};
use crate::port::Msg;

fn script(name: &str, service: bool) -> Script {
    Script {
        name: name.into(),
        run: format!("run {name}"),
        service,
        health: None,
    }
}

/// The app with conversation `a` in a folder, its scripts read: `lint` and `web`.
fn with_scripts() -> App<super::tests::FakePort> {
    let mut app = app();
    if let Some(m) = app.list.iter_mut().find(|m| m.id == "a") {
        m.folders = vec![PathBuf::from("/work/shop")];
    }
    assert!(app.actions().contains(&Action::Scripts));
    app.run(Action::Scripts);
    assert!(app.port.took("read scripts a 1"));
    let listed = Listed {
        root: PathBuf::from("/work/shop"),
        scripts: vec![script("lint", false), script("web", true)],
    };
    // An earlier read's answer is dropped; the last one's lands.
    app.handle(Msg::Scripts {
        n: 0,
        id: "a".into(),
        listed: Some(Ok(Listed::default())),
    });
    assert!(app.declared().is_empty());
    app.handle(Msg::Scripts {
        n: 1,
        id: "a".into(),
        listed: Some(Ok(listed)),
    });
    app
}

#[test]
fn enter_runs_or_stops_the_script_highlighted_and_its_output_is_read() {
    let mut app = with_scripts();
    app.input(key(KeyCode::Enter));
    assert!(app.port.took("start script a lint"));
    app.handle(Msg::Engine(Box::new(EngineEvent::Scripts(vec![Run {
        root: PathBuf::from("/work/shop"),
        name: "lint".into(),
        service: false,
        state: State::Running,
        port: None,
        started: 0,
    }]))));
    // It ran: its output is read while it shows, and Enter stops it now.
    let now = app.now;
    app.tick(now);
    assert!(app.port.took("script output a lint 0"));
    app.handle(Msg::ScriptOutput {
        id: "a".into(),
        name: "lint".into(),
        out: Some(Output {
            seq: 3,
            text: Some("error: unused variable\n".into()),
        }),
    });
    // Read again a second later from the change it has: an answer with no text keeps it.
    app.tick(now + std::time::Duration::from_secs(1));
    assert!(app.port.took("script output a lint 3"));
    app.handle(Msg::ScriptOutput {
        id: "a".into(),
        name: "lint".into(),
        out: Some(Output { seq: 3, text: None }),
    });
    assert_eq!(
        app.scripts.out,
        Some(Some("error: unused variable\n".into()))
    );
    app.input(key(KeyCode::Enter));
    assert!(app.port.took("stop script a lint"));
    // The next one, never run: no output read, Enter runs it.
    app.input(key(KeyCode::Down));
    app.tick(now);
    assert_eq!(app.port.count("script output a web"), 0);
    app.input(key(KeyCode::Enter));
    assert!(app.port.took("start script a web"));
}

#[test]
fn the_palette_finds_each_script_and_its_output_opens_the_dialog_on_it() {
    let mut app = with_scripts();
    app.overlay = None;
    let entries = app.model_entries();
    let acts: Vec<&ScriptAct> = entries
        .iter()
        .filter_map(|e| match e {
            Entry::Script(act, _) => Some(act),
            _ => None,
        })
        .collect();
    assert_eq!(
        acts,
        [
            &ScriptAct::Start("lint".into()),
            &ScriptAct::Output("lint".into()),
            &ScriptAct::Start("web".into()),
            &ScriptAct::Output("web".into()),
        ]
    );
    app.script_act(ScriptAct::Output("web".into()));
    assert!(matches!(&app.overlay, Some(Overlay::Scripts(d)) if d.sel == 1));
}
