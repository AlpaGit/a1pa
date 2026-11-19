//! A room beside its members (`alpaa_engine::rooms`). A room is never a row of the list: the
//! title bar of a conversation that is in one holds a button that opens the room in a pane
//! beside it, and closes that pane again. The palette's "Open this conversation's room" opens
//! it the same way.

use alpaa_engine::conversations::Meta;
use alpaa_engine::panes::{Edge, MAX};
use gpui::{Context, Window};

use super::Workspace;

/// The room that goes with the conversation shown, as the title bar's button needs it.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct RoomBeside {
    id: String,
    /// A pane shows it: the button is on, and closes that pane.
    pub(super) open: bool,
}

/// A room shown in the place of a conversation, when every pane was taken: the button puts that
/// conversation back there.
#[derive(Debug)]
pub(super) struct RoomTook {
    room: String,
    from: String,
}

impl Workspace {
    /// The room of the conversation shown, looked for again: when the list or the panes change,
    /// never while drawing. A room shown alone has no button: nothing is beside it.
    pub(super) fn follow_room(&mut self, cx: &mut Context<Self>) {
        let here = {
            let m = self.model.read(cx);
            m.current
                .as_deref()
                .and_then(|id| m.meta(id))
                .and_then(|shown| {
                    if shown.room.is_some() {
                        return (m.panes.len() > 1).then_some(shown);
                    }
                    // Borrowed: the list's metas, read once per change of the list or the panes.
                    let list: Vec<&Meta> = m.list.iter().collect();
                    alpaa_engine::rooms::room_of(&list, shown, &m.projects)
                })
                .map(|room| RoomBeside {
                    // Owned: the button keeps the room past this borrow of the model.
                    id: room.id.clone(),
                    open: m.panes.holds(&room.id),
                })
        };
        if self.room_beside != here {
            self.room_beside = here;
            cx.notify();
        }
    }

    /// The title bar's room button: the room opens in a pane at the right of the conversation
    /// shown, where the user types next; shown already, its pane closes (the button opens it
    /// again: no notice offers it back). With no pane left, the room takes the place of the
    /// conversation shown, and the button gives that one its pane back.
    pub(super) fn toggle_room(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(room) = &self.room_beside else {
            return;
        };
        // Copied: the id goes past this borrow of the window's state.
        let id = room.id.clone();
        let Some(k) = self.model.read(cx).panes.find(&id) else {
            self.open_room(&id, window, cx);
            return;
        };
        let back = self.room_took.take().filter(|t| {
            let m = self.model.read(cx);
            t.room == id && m.meta(&t.from).is_some_and(|f| f.trashed.is_none())
        });
        match back {
            Some(took) => self.put_in_pane(k, &took.from, window, cx),
            None => {
                self.shut_pane(k, window, cx);
            }
        }
    }

    /// Room `id` opened beside the conversation shown (the button, the palette). With no pane
    /// left it takes that conversation's place (`Panes::open`), which is kept for the button
    /// to give back.
    pub(super) fn open_room(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.room_took = {
            let m = self.model.read(cx);
            let takes = m.panes.len() >= MAX && !m.panes.holds(id);
            // Copied: both ids are kept until the button is pressed again.
            m.current
                .clone()
                .filter(|from| takes && from != id)
                .map(|from| RoomTook {
                    room: id.to_string(),
                    from,
                })
        };
        self.open_beside(id, Some(Edge::Right), window, cx);
    }
}
