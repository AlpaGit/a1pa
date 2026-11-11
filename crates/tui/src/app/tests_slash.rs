//! The `/` commands in the terminal (`alpaa_engine::slash`): the list filters while the word is
//! typed, Tab completes, Enter runs a1pa's own command without sending anything, a template goes
//! expanded, `//` sends one `/`, anything else goes as typed.

use alpaa_engine::slash::Template;
use crossterm::event::KeyCode;

use super::tests::{app, ctrl, key, type_text};

#[test]
fn a_command_typed_runs_in_a1pa_and_anything_else_goes_as_typed() {
    let mut app = app();
    type_text(&mut app, "/renom");
    let list = app.slash_list().unwrap();
    assert_eq!(list[0].name, "renommer", "found by its French name");
    assert!(app.port.took("templates 0"), "read when the list opened");
    app.input(key(KeyCode::Tab));
    assert_eq!(app.composer().unwrap().text, "/renommer ");
    type_text(&mut app, "Plan de migration");
    app.input(key(KeyCode::Enter));
    assert!(app.port.took("rename a Plan de migration"));
    assert!(app.composer().unwrap().text.is_empty());
    assert!(!app.port.took("send a"), "a1pa's command is never sent");

    // Escape puts the list away; the field keeps its words.
    type_text(&mut app, "/sto");
    app.input(key(KeyCode::Esc));
    assert!(app.slash_list().is_none());
    assert_eq!(app.composer().unwrap().text, "/sto");

    app.drafts.get_mut("a").unwrap().take();
    app.slash.templates = vec![Template {
        name: "plan".into(),
        about: String::new(),
        model: None,
        body: "Write a plan for $ARGUMENTS".into(),
    }];
    type_text(&mut app, "/plan the move");
    app.input(key(KeyCode::Enter));
    assert!(app.port.took("send a Write a plan for the move"));
    type_text(&mut app, "//model is a word");
    app.input(key(KeyCode::Enter));
    assert!(app.port.took("send a /model is a word"));
    type_text(&mut app, "/compact now");
    app.input(key(KeyCode::Enter));
    assert!(app.port.took("send a /compact now"), "unknown: a message");
}

/// A command of the conversation's CLI is offered marked with its name while Smart-Compact is
/// off, and goes as typed: the engine is told first, so a turn on the agent's own session sends
/// it for the CLI to run. Smart-Compact on, none is offered. A palette query that starts with `/` lists
/// a1pa's commands, and runs the one chosen with the words after it.
#[test]
fn the_clis_commands_are_offered_and_go_as_typed() {
    let mut app = app();
    app.connectors[0].commands = ["review", "compact"]
        .into_iter()
        .map(|name| alpaa_engine::slash::OfferedCommand {
            name: name.into(),
            description: "d".into(),
            hint: String::new(),
            aliases: Vec::new(),
        })
        .collect();
    type_text(&mut app, "/revi");
    assert!(app.slash_list().is_none(), "Smart-Compact on: none offered");
    app.drafts.get_mut("a").unwrap().take();
    app.list.iter_mut().find(|m| m.id == "a").unwrap().smart.on = Some(false);
    type_text(&mut app, "/revi");
    let list = app.slash_list().unwrap();
    let cli = alpaa_engine::slash::Kind::Cli("Claude Code".into());
    assert_eq!((list[0].name.as_str(), &list[0].kind), ("review", &cli));
    app.drafts.get_mut("a").unwrap().take();
    type_text(&mut app, "/comp");
    assert_eq!(
        app.slash_list().unwrap()[0].name,
        "compact",
        "off: its own compaction"
    );
    app.drafts.get_mut("a").unwrap().take();
    type_text(&mut app, "/review 12");
    app.input(key(KeyCode::Enter));
    assert!(app.port.took("command a /review 12"));
    assert!(app.port.took("send a /review 12"));

    app.input(ctrl('k'));
    type_text(&mut app, "/renommer Plan");
    app.input(key(KeyCode::Enter));
    assert!(
        app.port.took("rename a Plan"),
        "run with the words after it"
    );
}
