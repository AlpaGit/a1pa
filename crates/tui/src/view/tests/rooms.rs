//! Rooms in the terminal: the members of the room shown, in the dock (a disconnected one said
//! so); a conversation disconnected from its room by the palette, and connected again by Ctrl+Z.

use alpaa_engine::lang::Lang;
use alpaa_engine::rooms::Room;
use crossterm::event::KeyCode;

use super::{ctrl, draw, has, in_lang, key, show};
use crate::app::tests::{app, type_text};

#[test]
fn a_room_shows_its_members_and_takes_its_gestures() {
    in_lang(Lang::En, || {
        let mut a = app();
        let (first, second) = (a.list[0].id.clone(), a.list[1].id.clone());
        let mut room = a.list[0].clone();
        room.id = "room".into();
        room.title = "Room app".into();
        room.folders.clear();
        room.room = Some(Room {
            with: vec![first.clone(), second.clone()],
            off: vec![second.clone()],
            ..Room::default()
        });
        a.list.push(room);
        a.select("room");
        let (lines, _) = draw(&mut a, 120, 40);
        show("En 120x40 a room", &lines);
        assert!(has(&lines, "2 members, 1 disconnected: @"), "{lines:#?}");
        assert!(has(&lines, "(disconnected)"), "{lines:#?}");
        // Its field writes to the room: no model, account nor mode under it.
        assert!(has(&lines, "Write in the room, @name to speak to a member"));
        assert!(!has(&lines, "Opus 5.5"), "{lines:#?}");

        // From one of its members, the palette disconnects it; Ctrl+Z puts the room back.
        a.select(&first);
        a.input(ctrl('k'));
        type_text(&mut a, "Disconnect this conversation");
        a.input(key(KeyCode::Enter));
        assert_eq!(
            a.port.count(&format!(
                "room_change room Connect {{ id: \"{first}\", on: false }}"
            )),
            1
        );
        let (lines, _) = draw(&mut a, 120, 40);
        assert!(has(&lines, "disconnected from the room"), "{lines:#?}");
        // As the engine tells it back: the room changed.
        let held = a
            .list
            .iter()
            .find(|m| m.id == "room")
            .unwrap()
            .room
            .clone()
            .unwrap();
        a.list.iter_mut().find(|m| m.id == "room").unwrap().room = Some(Room {
            off: vec![second.clone(), first.clone()],
            ..held.clone()
        });
        a.input(ctrl('z'));
        assert!(
            a.port.took(&format!("room_put room {held:?}")),
            "{:?}",
            a.port.calls.borrow()
        );
    });
}
