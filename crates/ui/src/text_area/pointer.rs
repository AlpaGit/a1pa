//! The pointer's gestures in a `TextArea`. A press places the caret (on a chip, unfolds it; two
//! presses take a word, three a line), a drag selects, and a press on the selected text drags
//! it: let go elsewhere in the field, the text moves there (copied with Ctrl, Option on macOS),
//! its landing place drawn as a caret meanwhile; let go without a drag, the caret goes where the
//! press was; Escape drops the drag. A drag past the top or bottom of the field (a drag of text:
//! into the band along them) scrolls it on a timer, faster the farther the pointer is, one frame
//! asked per frame while it scrolls and none once it stops.

use std::ops::Range;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui::{Bounds, Context, MouseDownEvent, MouseUpEvent, Pixels, Point, Window, point, px};

use super::TextArea;
use super::keymap::copies;
use super::layout::TextLayout;
use crate::focus::note_pointer;

/// What a pointer drag does: extends the selection, or carries the selected text.
// Clone: a drag reads its state while it changes it (a range at most).
#[derive(Clone, Debug)]
pub(super) enum Selecting {
    Chars,
    /// Started by a double-click on this word.
    Words(Range<usize>),
    /// Started by a triple-click on this line.
    Lines(Range<usize>),
    /// Started by a press on the selected text.
    Text {
        /// Where the press was, in window coordinates.
        from: Point<Pixels>,
        /// Where the caret goes on a release without a drag.
        caret: usize,
        /// The pointer left the press's neighborhood: a drag, until it ends.
        dragged: bool,
        /// Where the text would land (None: the pointer is not over the field).
        drop: Option<usize>,
    },
}

/// How far the pointer goes from a press on the selected text before it drags it: the system's
/// drag rectangle at 100 %.
const DRAG_START: Pixels = px(4.);
/// The band along a field's top and bottom where a drag of text scrolls it.
const DROP_BAND: Pixels = px(12.);
/// The longest step an edge scroll takes at once: a frame that comes late scrolls no further.
const EDGE_STEP_MAX: Duration = Duration::from_millis(50);

/// How fast a drag `reach` past an edge scrolls the view, per second: four rows a second at the
/// edge, one more for every 4 px farther, forty at most.
fn edge_speed(reach: Pixels, line_height: Pixels) -> Pixels {
    line_height * (4. + reach.abs() / px(4.)).min(40.)
}

/// How far `pointer` is past the field's top (negative) or bottom, for a drag that `selects`
/// (beyond the edge) or carries text (into the band inside it, over the field): None elsewhere.
fn edge_reach(pointer: Point<Pixels>, bounds: Bounds<Pixels>, selects: bool) -> Option<Pixels> {
    let (top, bottom) = match selects {
        true => (bounds.top(), bounds.bottom()),
        false if !bounds.contains(&pointer) => return None,
        false => (bounds.top() + DROP_BAND, bounds.bottom() - DROP_BAND),
    };
    match () {
        _ if pointer.y < top => Some(pointer.y - top),
        _ if pointer.y > bottom => Some(pointer.y - bottom),
        _ => None,
    }
}

impl TextArea {
    /// The text that would land where the pointer is, while selected text is dragged over the
    /// field: drawn as a caret there.
    pub(crate) fn drop_at(&self) -> Option<usize> {
        match self.selecting {
            Some(Selecting::Text {
                dragged: true,
                drop,
                ..
            }) => drop,
            _ => None,
        }
    }

    /// Selected text is being dragged: the pointer is an arrow, as over the selection.
    pub(crate) fn drags_text(&self) -> bool {
        matches!(self.selecting, Some(Selecting::Text { dragged: true, .. }))
    }

    pub(super) fn mouse_down(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        window.focus(&self.focus_handle);
        note_pointer(window, cx);
        // Shared: the layout drawn last, read while the field changes (a count).
        let (Some(at), Some(layout)) = (
            self.content_point(event.position),
            self.last_layout.as_ref().map(Rc::clone),
        ) else {
            return;
        };
        let plain = event.click_count <= 1 && !event.modifiers.shift;
        // While an input method composes, a press places the caret: its text does not drag.
        let drags = plain && self.buffer.marked().is_none();
        match event.click_count {
            // A plain click on a chip unfolds it.
            0 | 1 if plain && self.unfold_clicked(at, &layout, cx) => {
                self.selecting = None;
            }
            0 | 1 if drags && on_selection(&layout, self.buffer.selection(), at) => {
                self.selecting = Some(Selecting::Text {
                    from: event.position,
                    caret: layout.offset_for_position(at, true),
                    dragged: false,
                    drop: None,
                });
            }
            0 | 1 => {
                let offset = layout.offset_for_position(at, true);
                if event.modifiers.shift {
                    self.buffer.select_to(offset);
                } else {
                    self.buffer.move_to(offset);
                }
                self.selecting = Some(Selecting::Chars);
            }
            2 => {
                let offset = layout.offset_for_position(at, false);
                let word = self.buffer.word_range_at(offset);
                self.buffer.set_selection(word.start, word.end);
                self.selecting = Some(Selecting::Words(word));
            }
            _ => {
                let offset = layout.offset_for_position(at, false);
                let line = self.buffer.line_range_at(offset);
                self.buffer.set_selection(line.start, line.end);
                self.selecting = Some(Selecting::Lines(line));
            }
        }
        self.goal_x = None;
        self.pause_blink(cx);
        cx.notify();
    }

    /// The pointer moved with the button held, to `position` (window coordinates).
    pub(super) fn mouse_drag(&mut self, position: Point<Pixels>, cx: &mut Context<Self>) {
        // Shared: the layout drawn last, read while the selection changes (a count).
        let (Some(bounds), Some(layout)) =
            (self.last_bounds, self.last_layout.as_ref().map(Rc::clone))
        else {
            return;
        };
        if let Some(Selecting::Text {
            from,
            dragged: false,
            ..
        }) = self.selecting
            && (position.x - from.x).abs() <= DRAG_START
            && (position.y - from.y).abs() <= DRAG_START
        {
            return;
        }
        // Past the top or bottom, the row on that edge: the view then scrolls on its own.
        let edge = on_edge(position, bounds);
        let over = bounds.contains(&position);
        if let Some(at) = self.content_point(edge) {
            self.drag_to(at, over, &layout);
        }
        self.pause_blink(cx);
        cx.notify();
    }

    /// The selection, or the drop of the text dragged, follows the pointer at `at` (content
    /// coordinates), over the field (`over`) or not.
    fn drag_to(&mut self, at: Point<Pixels>, over: bool, layout: &TextLayout) {
        match &mut self.selecting {
            None => {}
            Some(Selecting::Chars) => {
                let offset = layout.offset_for_position(at, true);
                self.buffer.select_to(offset);
            }
            Some(Selecting::Text { dragged, drop, .. }) => {
                *dragged = true;
                *drop = over.then(|| self.buffer.landing(layout.offset_for_position(at, true)));
            }
            Some(Selecting::Words(origin)) => {
                let offset = layout.offset_for_position(at, false);
                let unit = self.buffer.word_range_at(offset);
                extend(&mut self.buffer, origin, unit);
            }
            Some(Selecting::Lines(origin)) => {
                let offset = layout.offset_for_position(at, false);
                let unit = self.buffer.line_range_at(offset);
                extend(&mut self.buffer, origin, unit);
            }
        }
    }

    /// The button let go (`None`: away from the window, a release never heard). Dragged text
    /// lands where the button is let go, over the field; a press on the selection without a drag
    /// places the caret.
    pub(super) fn mouse_up(&mut self, release: Option<&MouseUpEvent>, cx: &mut Context<Self>) {
        self.edge_at = None;
        let Some(Selecting::Text { caret, dragged, .. }) = self.selecting.take() else {
            return;
        };
        match (release, dragged) {
            (Some(_), false) => {
                self.buffer.move_to(caret);
                self.goal_x = None;
                self.moved(cx);
            }
            // Where the release is, not the last move: a release may come without one.
            (Some(release), true)
                if self.landing(release.position).is_some_and(|to| {
                    self.buffer
                        .drop_selection(to, copies(&release.modifiers))
                        .is_some()
                }) =>
            {
                self.edited(cx)
            }
            _ => cx.notify(),
        }
    }

    /// Where text dropped at `position` (window coordinates) lands; None off the field.
    fn landing(&self, position: Point<Pixels>) -> Option<usize> {
        let (bounds, layout) = (self.last_bounds?, self.last_layout.as_ref()?);
        if !bounds.contains(&position) {
            return None;
        }
        let at = self.content_point(position)?;
        Some(self.buffer.landing(layout.offset_for_position(at, true)))
    }

    /// The window went inactive: a gesture under way stops where it is (its release may never
    /// come back), and a drag of text drops nothing.
    pub(super) fn let_go(&mut self) {
        self.selecting = None;
        self.edge_at = None;
    }

    /// Escape during a drag of text: the drag goes, nothing moves. False when no text is dragged.
    pub(super) fn drop_drag(&mut self, cx: &mut Context<Self>) -> bool {
        if !self.drags_text() {
            return false;
        }
        self.selecting = None;
        self.edge_at = None;
        cx.notify();
        true
    }

    /// Under a drag past the field's top or bottom (selected text: into the band along them),
    /// scrolls the view by the time since the last frame, then selects (or aims the drop) at the
    /// pointer's row on that edge. True while it goes on: the next frame is asked for.
    pub(crate) fn edge_scroll(
        &mut self,
        pointer: Point<Pixels>,
        bounds: Bounds<Pixels>,
        layout: &TextLayout,
        now: Instant,
    ) -> bool {
        let reach = match self.selecting {
            None | Some(Selecting::Text { dragged: false, .. }) => None,
            Some(Selecting::Text { .. }) => edge_reach(pointer, bounds, false),
            Some(_) => edge_reach(pointer, bounds, true),
        };
        let Some(reach) = reach else {
            self.edge_at = None;
            return false;
        };
        // Its first frame only starts the clock.
        let Some(since) = self.edge_at.replace(now) else {
            return true;
        };
        let step = edge_speed(reach, layout.line_height)
            * now
                .saturating_duration_since(since)
                .min(EDGE_STEP_MAX)
                .as_secs_f32();
        let max = (layout.content_height() - bounds.size.height).max(px(0.));
        let to = match reach < px(0.) {
            true => self.scroll_y - step,
            false => self.scroll_y + step,
        }
        .clamp(px(0.), max);
        if to == self.scroll_y {
            // At the end of the text: nothing left to scroll until the pointer moves again.
            self.edge_at = None;
            return false;
        }
        self.scroll_y = to;
        if let Some(at) = self.content_point(on_edge(pointer, bounds)) {
            self.drag_to(at, bounds.contains(&pointer), layout);
        }
        true
    }
}

/// `pointer` brought onto the field's rows: past its top or bottom, the row on that edge.
fn on_edge(pointer: Point<Pixels>, bounds: Bounds<Pixels>) -> Point<Pixels> {
    // Never a panic, even on a field squeezed to nothing: the bottom wins.
    let y = pointer.y.max(bounds.top()).min(bounds.bottom() - px(1.));
    point(pointer.x, y)
}

/// Whether `at` (content coordinates) is on the highlight of `selection`.
fn on_selection(layout: &TextLayout, selection: Range<usize>, at: Point<Pixels>) -> bool {
    // A few rectangles, once per press on a field with a selection.
    layout
        .selection_bounds(selection)
        .iter()
        .any(|rect| rect.contains(&at))
}

/// The selection grown by whole words or lines to `unit`, always keeping `origin`, the one first
/// pressed.
fn extend(buffer: &mut super::buffer::EditBuffer, origin: &Range<usize>, unit: Range<usize>) {
    if unit.start < origin.start {
        buffer.set_selection(origin.end, unit.start);
    } else {
        buffer.set_selection(origin.start, unit.end.max(origin.end));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::size;

    /// Past the edge, the view scrolls faster the farther the pointer is, up to a bound.
    #[test]
    fn an_edge_scrolls_faster_the_farther() {
        let line = px(24.);
        assert_eq!(edge_speed(px(0.), line), px(96.));
        assert_eq!(edge_speed(px(-40.), line), px(336.));
        assert_eq!(edge_speed(px(1000.), line), px(960.));
    }

    /// A selection scrolls past the edges, a drag of text in the band inside them, over the field.
    #[test]
    fn where_a_drag_scrolls() {
        let field = Bounds::new(point(px(0.), px(100.)), size(px(200.), px(240.)));
        let at = |y: f32| point(px(50.), px(y));
        assert_eq!(edge_reach(at(90.), field, true), Some(px(-10.)));
        assert_eq!(edge_reach(at(350.), field, true), Some(px(10.)));
        assert_eq!(edge_reach(at(105.), field, true), None);
        assert_eq!(edge_reach(at(105.), field, false), Some(px(-7.)));
        assert_eq!(edge_reach(at(335.), field, false), Some(px(7.)));
        assert_eq!(edge_reach(at(200.), field, false), None);
        assert_eq!(edge_reach(at(90.), field, false), None, "off the field");
    }
}
