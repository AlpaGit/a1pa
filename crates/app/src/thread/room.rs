//! The room under the turn sent last (AGENTS.md §3, "Streaming"): blank space below a short
//! reply, so the message sent sits at the top of the view while the reply is written under it.
//! It is not content: it exists from the send while the reply is shorter than the view, and once
//! the reader moves up, what of it falls under the view goes (nothing on screen moves). The list
//! then ends where the reply ends: nothing scrolls when what was written fits, and "Jump to
//! bottom" shows only when the reply's last line is under the view.

use std::rc::Rc;

use gpui::{AnyElement, IntoElement, ParentElement, Pixels, Styled, canvas, div, px};

use super::ThreadView;

/// How much blank room the turn sent last keeps under what it holds.
// Copy: a tag and a length, read at each frame the turn is drawn.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Room {
    /// None: the turn is as tall as what it holds.
    Gone,
    /// The turn is at least as tall as the view: the turn just sent, at the top.
    Full,
    /// At most this tall: what was left on screen once the reader moved up.
    Upto(Pixels),
}

impl Room {
    /// The room once its turn ended, in a view `view` tall: as tall as it is now, never taller
    /// (a view not laid out yet keeps it as it is).
    pub(super) fn frozen(self, view: Pixels) -> Room {
        match self {
            Room::Full if view > px(0.) => Room::Upto(view),
            other => other,
        }
    }

    /// The turn's least height, for a view `view` tall.
    pub(super) fn height(self, view: Pixels) -> Pixels {
        match self {
            Room::Gone => px(0.),
            Room::Full => view,
            Room::Upto(at_most) => at_most.min(view),
        }
    }
}

/// What is left of a room `room` tall under a turn that holds `held`, once the reader reads with
/// the view's bottom `seen` below the turn's top (negative: the turn is all under the view): the
/// room under the view goes, what is on screen stays. None when nothing changes.
pub(super) fn trimmed(room: Pixels, held: Pixels, seen: Pixels) -> Option<Room> {
    let keep = seen.max(held).min(room);
    if keep <= held + px(0.5) {
        Some(Room::Gone)
    } else if keep < room - px(0.5) {
        Some(Room::Upto(keep))
    } else {
        None
    }
}

impl ThreadView {
    /// The turn's row: what it holds, measured as it is drawn, and its room under it.
    pub(super) fn turn_row(&self, rows: Vec<AnyElement>) -> AnyElement {
        // The list's height in this frame, read just before it laid its rows out.
        let view = (self.list_height.get() - self.list_top()).max(px(0.));
        // Shared with the canvas that measures what the turn holds, at each frame it is drawn.
        let held = Rc::clone(&self.turn_held);
        div()
            .w_full()
            .flex()
            .flex_col()
            .min_h(self.room.height(view))
            .child(
                div()
                    .relative()
                    .w_full()
                    .flex()
                    .flex_col()
                    .children(rows)
                    .child(
                        canvas(move |b, _, _| held.set(b.size.height), |_, _, _, _| {})
                            .absolute()
                            .top_0()
                            .left_0()
                            .size_full(),
                    ),
            )
            .into_any_element()
    }

    /// The reader moved up: the room under the view goes, before the list lays its rows out
    /// again (where the view stands is from the top: nothing on screen moves).
    pub(super) fn trim_room(&mut self) {
        if self.room == Room::Gone || self.following_end() {
            return;
        }
        // The room is the turn's: none once its row is gone (a window opened, pages given back).
        let last = self.rows.len().checked_sub(1);
        if last.and_then(|l| self.rows.get(l)) != Some(super::Row::Turn) {
            self.room = Room::Gone;
            return;
        }
        let view = (self.list_height.get() - self.list_top()).max(px(0.));
        let room = self.room.height(view);
        // From the turn's top to the view's bottom; the turn not laid out is far under the view.
        let seen = self
            .rows
            .len()
            .checked_sub(1)
            .and_then(|last| self.row_bounds(last))
            .map_or(px(-1.), |b| self.list.viewport_bounds().bottom() - b.top());
        if let Some(trimmed) = trimmed(room, self.turn_held.get(), seen) {
            self.room = trimmed;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_room_under_the_view_goes_and_what_shows_stays() {
        let (room, held) = (px(676.), px(150.));
        // Following the end, the view's bottom is the room's: nothing goes.
        assert_eq!(trimmed(room, held, px(676.)), None);
        // Moved up 60: the 60 under the view go.
        assert_eq!(trimmed(room, held, px(616.)), Some(Room::Upto(px(616.))));
        // The turn ended: what shows stays, a taller view later adds nothing.
        assert_eq!(Room::Full.frozen(px(676.)), Room::Upto(px(676.)));
        assert_eq!(Room::Full.frozen(px(676.)).height(px(900.)), px(676.));
        assert_eq!(Room::Full.frozen(px(0.)), Room::Full, "not laid out yet");
        assert_eq!(Room::Gone.frozen(px(676.)), Room::Gone);
        // Up to the reply's end and past it: no room left.
        assert_eq!(trimmed(room, held, px(150.)), Some(Room::Gone));
        assert_eq!(trimmed(room, held, px(-40.)), Some(Room::Gone));
        // A reply taller than the room: there was none to keep.
        assert_eq!(trimmed(room, px(900.), px(800.)), Some(Room::Gone));
        // The view's height bounds what is kept: a smaller window, a room as tall as it.
        assert_eq!(Room::Upto(px(616.)).height(px(500.)), px(500.));
        assert_eq!(Room::Full.height(px(500.)), px(500.));
        assert_eq!(Room::Gone.height(px(500.)), px(0.));
    }
}
