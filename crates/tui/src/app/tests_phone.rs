//! "Connect a phone" in the terminal: the pairing held open while the dialog shows and let go
//! however it closes, the code encoded once it comes, the card of a phone waiting answered by
//! Enter only after a pause.

use std::time::{Duration, Instant};

use alpaa_engine::EngineEvent;
use alpaa_engine::phone::{AskingPhone, PairingView};
use crossterm::event::KeyCode;

use super::overlay::{Action, Overlay};
use super::tests::{app, key};
use crate::port::Msg;

fn pairing(view: PairingView) -> Msg {
    Msg::Engine(Box::new(EngineEvent::Pairing(view)))
}

#[test]
fn the_dialog_holds_the_pairing_and_a_phone_waits_for_a_pause_before_enter_answers() {
    let mut app = app();
    app.run(Action::Phone);
    assert!(app.port.took("open_pairing"));
    app.handle(pairing(PairingView {
        code: Some("http://192.168.1.20:24567/#v=1&t=AQIDBAUGBwgJCgsMDQ4PEA".into()),
        ..PairingView::default()
    }));
    let Some(Overlay::Phone(d)) = &app.overlay else {
        panic!("the dialog shows");
    };
    assert!(d.qr.is_some(), "the code encoded as it came");

    app.handle(pairing(PairingView {
        asking: Some(AskingPhone {
            key: "k".into(),
            name: Some("Pixel 8".into()),
        }),
        ..PairingView::default()
    }));
    app.handle(Msg::Term(key(KeyCode::Enter)));
    assert_eq!(app.port.count("answer_phone"), 0, "the card waits a moment");

    // A moment later, the user having paused: Enter takes the highlighted answer, Accept.
    if let Some(Overlay::Phone(d)) = &mut app.overlay {
        d.asking_since = Some(Instant::now() - Duration::from_secs(2));
    }
    app.typed_at = None;
    app.handle(Msg::Term(key(KeyCode::Enter)));
    assert!(app.port.took("answer_phone k true"));

    app.handle(Msg::Term(key(KeyCode::Esc)));
    assert!(app.overlay.is_none());
    assert!(app.port.took("close_pairing"), "closed with the dialog");
    assert_eq!(app.port.count("open_pairing"), 1);
}
