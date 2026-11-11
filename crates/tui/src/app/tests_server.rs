//! A server of the user's own, added from the terminal: a preset chosen, its key typed, Enter.

use crossterm::event::KeyCode;

use super::overlay::{Action, Overlay};
use super::tests::{app, key, type_text};

#[test]
fn a_server_is_added_from_a_preset_with_its_key() {
    let mut app = app();
    assert!(app.actions().contains(&Action::AddServer));
    app.run(Action::AddServer);
    // The second service: its address filled, the key's field taking the keys.
    app.input(key(KeyCode::Down));
    app.input(key(KeyCode::Enter));
    type_text(&mut app, "sk-or-1");
    app.input(key(KeyCode::Enter));
    assert!(app.overlay.is_none(), "added, the dialog goes");
    assert!(
        app.port
            .took("add openrouter https://openrouter.ai/api/v1 sk-or-1"),
        "{:?}",
        app.port.calls.borrow()
    );
}

#[test]
fn a_server_from_nothing_needs_its_address_and_escape_goes_back() {
    let mut app = app();
    app.run(Action::AddServer);
    // The last row: from nothing; the address takes the keys, and an empty one adds nothing.
    for _ in 0..40 {
        app.input(key(KeyCode::Down));
    }
    app.input(key(KeyCode::Enter));
    app.input(key(KeyCode::Enter));
    assert_eq!(app.port.count("add "), 0);
    app.input(key(KeyCode::Esc));
    assert!(
        matches!(&app.overlay, Some(Overlay::Server(d)) if d.form.is_none()),
        "Escape goes back to the services"
    );
    app.input(key(KeyCode::Enter));
    type_text(&mut app, "http://192.168.1.20:8080/v1");
    app.input(key(KeyCode::Enter));
    assert!(app.port.took("add server http://192.168.1.20:8080/v1 "));
    assert!(app.port.took("protocol server Chat"));
}

#[test]
fn a_servers_protocol_is_chosen_with_the_arrows() {
    let mut app = app();
    app.run(Action::AddServer);
    for _ in 0..40 {
        app.input(key(KeyCode::Down));
    }
    app.input(key(KeyCode::Enter));
    type_text(&mut app, "http://localhost:8000/v1");
    // Address, key, protocol: the arrows go round the protocols there, and type nothing.
    app.input(key(KeyCode::Tab));
    app.input(key(KeyCode::Tab));
    app.input(key(KeyCode::Right));
    app.input(key(KeyCode::Right));
    app.input(key(KeyCode::Right));
    app.input(key(KeyCode::Left));
    app.input(key(KeyCode::Enter));
    assert!(app.port.took("add server http://localhost:8000/v1 "));
    assert!(app.port.took("protocol server Messages"));
}
