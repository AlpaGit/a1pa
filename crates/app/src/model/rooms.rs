//! Rooms (`alpaa_engine::rooms`), as the window holds them: the gestures of the palette and of a
//! room's members line (`rooms::gesture`, the same as the terminal's), each said by the notice,
//! which offers it back where it changed a room.

use alpaa_engine::conversations::Meta;
use alpaa_engine::panes::Closed;
use alpaa_engine::rooms::gesture::{self, Gesture};
use alpaa_engine::rooms::{Change as RoomChange, Room, said};
use gpui::Context;

use super::{Change, Model};

/// What a gesture changed, to put back: each room as it was, and a room merged away (back from
/// the trash, in the pane that showed it). Cloned with the notice that offers it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RoomUndo {
    pub rooms: Vec<(String, Room)>,
    pub restore: Option<String>,
    /// The panes that still showed the room merged away, closed with it.
    pub panes: Vec<Closed>,
    /// The room that took the pane of the one merged away, shown when the one it joined was
    /// not: the one merged away shows there again.
    pub took: Option<String>,
}

impl Model {
    /// Does what gesture `g` says, then says it (and offers it back) by the notice.
    pub fn room(&mut self, g: Gesture, cx: &mut Context<Model>) {
        // Shared: the engine outlives this borrow of the model.
        let engine = std::sync::Arc::clone(&self.engine);
        // Borrowed: the list's metas, read once for the gesture's words and its undo.
        let list: Vec<&Meta> = self.list.iter().collect();
        let before = gesture::snapshot(&list);
        let words = gesture::done_words(&list, &g);
        // Allocated only by a merge that closes a pane.
        let mut panes = Vec::new();
        let mut took = None;
        let restore = match g {
            Gesture::Open => {
                let Some(id) = self.current.clone() else {
                    return;
                };
                match engine.room_open(&id) {
                    Some(room) => cx.emit(Change::Beside(room)),
                    None => cx.emit(Change::Room {
                        said: said::room_none().into(),
                        undo: None,
                    }),
                }
                return;
            }
            Gesture::New => {
                let Some(id) = self.current.clone() else {
                    return;
                };
                let room = engine.room_new(gesture::new_name(&list, &id), vec![id]);
                cx.emit(Change::Beside(room));
                return;
            }
            Gesture::Add { room, id } => {
                engine.room_change(&room, RoomChange::Add { id });
                None
            }
            Gesture::Remove { room, id } => {
                engine.room_change(&room, RoomChange::Remove { id });
                None
            }
            Gesture::Connect { room, id, on } => {
                engine.room_change(&room, RoomChange::Connect { id, on });
                None
            }
            Gesture::Merge { from, into } => {
                if engine.room_merge(&from, &into).is_none() {
                    return;
                }
                // Shown where the user is, the room it joins not open: that one takes its pane.
                let takes =
                    self.current.as_deref() == Some(from.as_str()) && !self.panes.holds(&into);
                self.select(&into, cx);
                // The room it joined was open beside it: the pane that still shows the one
                // merged away closes with it.
                panes = self.went(std::slice::from_ref(&from), None, cx);
                // Copied: the undo keeps which room to look for in the panes.
                took = takes.then(|| into.clone());
                Some(from)
            }
        };
        // Open and New returned above: a change always has its words.
        let Some(said) = words else {
            return;
        };
        cx.emit(Change::Room {
            said,
            undo: Some(Box::new(RoomUndo {
                rooms: before,
                restore,
                panes,
                took,
            })),
        });
    }

    /// The notice's Undo: each room as it was, a room merged away back, in its pane.
    pub fn room_undo(&mut self, undo: RoomUndo, cx: &mut Context<Model>) {
        if let Some(id) = &undo.restore {
            self.engine.restore(id);
        }
        for closed in undo.panes.into_iter().rev() {
            self.reopen_pane(closed, cx);
        }
        // Its pane was taken by the room it joined: it shows there again, unless that pane
        // shows something else by now.
        let taken = undo.took.as_deref().and_then(|into| self.panes.find(into));
        if let (Some(from), Some(k)) = (&undo.restore, taken) {
            self.put_in_pane(k, from, cx);
        }
        for (id, mut held) in undo.rooms {
            let Some(now) = self.meta(&id).and_then(|m| m.room.as_ref()) else {
                continue;
            };
            // Where each member read stays as it is now: a post read meanwhile is not given
            // again. Cloned: the room put back keeps them.
            held.read = now.read.clone();
            if *now != held {
                self.engine.room_put(&id, held);
            }
        }
    }
}
