//! Rooms in the terminal (`alpaa_engine::rooms`): the palette's gestures, the same as the
//! window's (`rooms::gesture`), each undone a moment by Ctrl+Z where it changed a room; and the
//! room's members, said in the dock.

use alpaa_engine::conversations::Meta;
use alpaa_engine::rooms::gesture::{self, Gesture};
use alpaa_engine::rooms::{Change, members, said};

use super::App;
use super::list::Undo;
use crate::port::Port;

impl<P: Port> App<P> {
    /// The palette's gestures on rooms for the conversation shown, each with its words.
    pub(super) fn room_gestures(&self) -> Vec<(Gesture, String)> {
        let Some(m) = self.current.as_deref().and_then(|id| self.meta(id)) else {
            return Vec::new();
        };
        // Borrowed: the list's metas, read once per opening of the palette.
        let list: Vec<&Meta> = self.list.iter().collect();
        gesture::offered(&list, &self.projects, m)
    }

    /// Does what gesture `g` says; one that changed a room is offered back a moment.
    pub(super) fn room_gesture(&mut self, g: Gesture) {
        // Borrowed: the list's metas, for the gesture's words and its undo.
        let list: Vec<&Meta> = self.list.iter().collect();
        let rooms = gesture::snapshot(&list);
        let words = gesture::done_words(&list, &g);
        let restore = match g {
            Gesture::Open => {
                if let Some(id) = &self.current {
                    self.port.room_open(id);
                }
                return;
            }
            Gesture::New => {
                if let Some(id) = &self.current {
                    // Owned: the command keeps the conversation it puts in the room.
                    self.port
                        .room_new(gesture::new_name(&list, id).as_str(), vec![id.clone()]);
                }
                return;
            }
            Gesture::Add { room, id } => {
                self.port.room_change(&room, Change::Add { id });
                None
            }
            Gesture::Remove { room, id } => {
                self.port.room_change(&room, Change::Remove { id });
                None
            }
            Gesture::Connect { room, id, on } => {
                self.port.room_change(&room, Change::Connect { id, on });
                None
            }
            Gesture::Merge { from, into } => {
                self.port.room_merge(&from, &into);
                self.select(&into);
                Some(from)
            }
        };
        // Open and New returned above: a change always has its words.
        let Some(said) = words else {
            return;
        };
        let undo = Undo::Room {
            rooms,
            restore,
            said,
        };
        self.undo = Some((undo, self.now));
    }

    /// Ctrl+Z: each room as it was, a room merged away back.
    pub(super) fn room_undo(
        &mut self,
        rooms: Vec<(String, alpaa_engine::rooms::Room)>,
        restore: Option<String>,
    ) {
        if let Some(id) = &restore {
            self.port.restore(id);
        }
        for (id, mut held) in rooms {
            let Some(now) = self.meta(&id).and_then(|m| m.room.as_ref()) else {
                continue;
            };
            // Where each member read stays as it is now: a post read meanwhile is not given
            // again. Cloned: the room put back keeps them.
            held.read = now.read.clone();
            if *now != held {
                self.port.room_put(&id, held);
            }
        }
    }

    /// The room opened (`Port::room_open`, `Port::room_new`): shown, or why there is none.
    pub(super) fn room_opened(&mut self, room: Option<String>) {
        match room {
            Some(room) => self.select(&room),
            None => self.said_line = Some(said::room_none().into()),
        }
    }

    /// Whether the conversation shown is a room: its composer writes to the room, without a
    /// model or a mode (no turn runs there).
    pub fn in_room(&self) -> bool {
        self.current
            .as_deref()
            .and_then(|id| self.meta(id))
            .is_some_and(|m| m.room.is_some())
    }

    /// The dock's line in a room: its members, `@name` each, a disconnected one said so.
    pub fn room_members_line(&self) -> Option<String> {
        let room = self.current.as_deref().and_then(|id| self.meta(id))?;
        room.room.as_ref()?;
        // Borrowed: the list's metas, read once per drawing.
        let list: Vec<&Meta> = self.list.iter().collect();
        let found = members(&list, room, &self.projects);
        let off = found.iter().filter(|m| !m.on).count();
        let head = said::members_line(found.len(), off);
        // Allocated: the line's words, once per drawing.
        let names: Vec<String> = found
            .iter()
            .map(|m| match m.on {
                true => format!("@{}", m.handle),
                false => said::room_member_off().replace("{name}", &m.handle),
            })
            .collect();
        Some(match names.is_empty() {
            true => head,
            false => said::room_members_list()
                .replace("{head}", &head)
                .replace("{names}", &names.join(", ")),
        })
    }
}
