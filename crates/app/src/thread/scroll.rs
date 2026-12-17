//! Where the thread is read: following the end until the user moves up, a page at a time from
//! the keyboard, back where it was left, on a search hit, and the end brought back.

use std::time::Duration;

use alpaa_engine::reading::ReadAt;
use gpui::{App, Bounds, Context, ListOffset, Pixels, point, px};

use super::PILL_DELAY;
use super::PREFETCH;
use super::REMEMBERED;
use super::ThreadView;
use super::shape::Row;
use crate::model::Item;

/// A place the user stopped scrolling at is kept on disk this long after (a crash keeps it too).
const KEEP_PLACE_AFTER: Duration = Duration::from_secs(1);

/// Where a page up or down goes.
#[derive(Debug, PartialEq)]
pub(super) enum PageMove {
    /// This far from the top of what is measured.
    To(Pixels),
    /// The end: the list follows it again.
    End,
}

/// A page from `top` (where the view's top is, from the top of what is measured), `step` long,
/// `end` the furthest the list scrolls. A window's end is not the conversation's: a page down
/// stops there, never past it (the list would follow it, and the page loaded next would carry
/// the reader along).
pub(super) fn page_move(
    up: bool,
    top: Pixels,
    step: Pixels,
    end: Pixels,
    windowed: bool,
) -> PageMove {
    if up {
        PageMove::To((top - step).max(px(0.)))
    } else if windowed {
        PageMove::To((top + step).min(end))
    } else if top + step >= end - px(1.) {
        PageMove::End
    } else {
        PageMove::To(top + step)
    }
}

impl ThreadView {
    /// The list sticks to its end, or the user left it: "Jump to bottom" shows a moment later,
    /// and goes at once.
    pub(super) fn set_following(&mut self, following: bool, cx: &mut Context<Self>) {
        if self.following == following {
            return;
        }
        self.following = following;
        if following {
            self.pill = false;
            self._pill_timer = None;
        } else {
            self._pill_timer = Some(cx.spawn(async move |this, cx| {
                cx.background_executor().timer(PILL_DELAY).await;
                this.update(cx, |this, cx| {
                    this.pill = !this.following;
                    cx.notify();
                })
                .ok();
            }));
        }
        cx.notify();
    }

    /// Tells the list rows changed. GPUI brings a view whose top lies in a replaced row back to
    /// that row's start: a reply growing under someone reading it would throw them back to its
    /// question at every frame. The rows before keep their index, so the reader keeps their
    /// place (a view following the end has none to keep).
    pub(super) fn splice_rows(&self, range: std::ops::Range<usize>, count: usize) {
        let top = self.list.logical_scroll_top();
        let reading = top.item_ix < self.list.item_count() && range.contains(&top.item_ix);
        self.list.splice(range.clone(), count);
        if reading && top.item_ix < range.start + count {
            self.list.scroll_to(top);
        }
    }

    /// What a row of an item shows, as far as its height goes: its text's length, or for steps
    /// their last message. None for a row whose item is not loaded.
    pub(super) fn item_shape(&self, first: u64, cx: &App) -> Option<u64> {
        let t = self.model.read(cx).thread_of(self.id.as_deref())?;
        Some(match &t.items[t.item_index(first)?] {
            Item::User { text, .. } | Item::Agent { text, .. } | Item::Other { text, .. } => {
                text.len() as u64
            }
            Item::Steps { last, .. } => *last,
        })
    }

    /// Rows above the view whose item changed since they were measured (a turn's steps that
    /// gained calls, a reply that gained a page) are told to the list. GPUI keeps the height it
    /// measured for a row out of view and measures it again only once it shows, after it placed
    /// the view: a row that grew meanwhile would throw the reader up by what it grew. Only the
    /// rows just above the view: what changes in place is the turn at work.
    pub(super) fn remeasure_above(&mut self, cx: &App) {
        /// The rows above the view looked at: a turn's own, and more.
        const NEAR: usize = 64;
        let Some(top) = self.drawn.first() else {
            return;
        };
        for ix in top.saturating_sub(NEAR)..top {
            let Some(Row::Item(first)) = self.rows.get(ix) else {
                continue;
            };
            let now = self.item_shape(first, cx);
            if now.is_some()
                && self
                    .measured_as
                    .get(&first)
                    .is_some_and(|was| Some(*was) != now)
            {
                // Measured again when it is next laid out (in the list's overdraw, above the
                // view: the reader stays where they are).
                self.measured_as.remove(&first);
                self.splice_rows(ix..ix + 1, 1);
            }
        }
    }

    /// The list follows its end, but that end is a window's: the place is held as a position
    /// from the top, so rows loaded after it leave the reader where they are.
    pub(super) fn pin_top(&self) {
        let max = self.list.max_offset_for_scrollbar().height;
        let top = if max > px(0.) {
            max + self.list_top()
        } else {
            px(0.)
        };
        self.list.scroll_to(ListOffset {
            item_ix: 0,
            offset_in_item: px(0.),
        });
        self.list.scroll_by(top);
    }

    /// The message a row starts at; none for the lines
    /// that hold no message.
    fn row_message(&self, ix: usize) -> Option<u64> {
        match self.rows.get(ix)? {
            Row::Item(first) => Some(first),
            _ => None,
        }
    }

    /// The reader is at the conversation's end: no place to keep. At a window's end they are
    /// not, and their place is made a position from the top first.
    fn reads_the_end(&self) -> bool {
        if self.following {
            return true;
        }
        if !self.following_end() {
            return false;
        }
        if self.in_window {
            self.pin_top();
            return false;
        }
        true
    }

    /// The message the reader reads, at the top of the view; None at the end.
    pub(super) fn reading_message(&self) -> Option<u64> {
        if self.reads_the_end() {
            return None;
        }
        let top = self.list.logical_scroll_top().item_ix;
        (0..=top.min(self.rows.len().checked_sub(1)?))
            .rev()
            .find_map(|k| self.row_message(k))
    }

    /// Keeps where the user was reading a conversation they leave (nothing: at the end): in RAM
    /// for this run, and on disk for the next.
    pub(super) fn remember(&mut self, id: String, cx: &App) {
        // Left before its place was back: that place stays the one to come back to.
        let restoring = self
            .restoring
            .as_ref()
            .filter(|(r, _)| *r == id)
            .map(|(_, at)| *at);
        let place = restoring.or_else(|| self.place());
        if restoring.is_none() {
            self.model.read(cx).engine.set_reading(&id, place);
        }
        self.visits.retain(|v| *v != id);
        let Some(at) = place else {
            self.positions.remove(&id);
            return;
        };
        self.positions.insert(id.clone(), at);
        self.visits.push_back(id);
        while self.visits.len() > REMEMBERED {
            if let Some(old) = self.visits.pop_front() {
                self.positions.remove(&old);
            }
        }
    }

    /// Where the user reads the conversation shown: the message at the top of the view and how
    /// far into it. None at the end (nothing is kept then).
    pub(super) fn place(&self) -> Option<ReadAt> {
        if self.reads_the_end() {
            return None;
        }
        let top = self.list.logical_scroll_top();
        let last = self.rows.len().checked_sub(1)?;
        let ix = top.item_ix.min(last);
        // The row at the top, else the nearest one above that holds a message.
        let (row_ix, message) = (0..=ix)
            .rev()
            .find_map(|k| self.row_message(k).map(|m| (k, m)))?;
        let offset = if row_ix == top.item_ix {
            f32::from(top.offset_in_item).round() as i32
        } else {
            0
        };
        Some(ReadAt { message, offset })
    }

    /// The user scrolled: the place goes to disk once they stop, so a crash keeps it too.
    pub(super) fn keep_place_soon(&mut self, cx: &mut Context<Self>) {
        self._keep_place = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(KEEP_PLACE_AFTER).await;
            this.update(cx, |this, cx| this.keep_place(cx)).ok();
        }));
    }

    /// The place in the conversation shown, to disk now (at quit, after a scroll). Not while a
    /// place from an earlier run is still on its way: it would be lost before it is shown.
    pub fn keep_place(&mut self, cx: &mut Context<Self>) {
        self._keep_place = None;
        if self.restoring.is_some() {
            return;
        }
        if let Some(id) = self.id.clone() {
            let place = self.place();
            self.model.read(cx).engine.set_reading(&id, place);
        }
    }

    /// Back where the user left the conversation, once its messages are there: those around
    /// the place are loaded first if they are not.
    pub(super) fn restore_place(&mut self, cx: &mut Context<Self>) {
        let Some((id, at)) = self.restoring.clone() else {
            return;
        };
        if self.id.as_deref() != Some(id.as_str()) {
            self.restoring = None;
            return;
        }
        // A search opened a message here: it wins over where the user had left the reading.
        if self
            .model
            .read(cx)
            .reveal
            .as_ref()
            .is_some_and(|(r, _)| *r == id)
            || self.flash.as_ref().is_some_and(|f| f.conversation == id)
        {
            self.restoring = None;
            return;
        }
        let model = self.model.read(cx);
        let Some(t) = model.thread_of(self.id.as_deref()) else {
            return;
        };
        if t.count.is_none() || (t.count != Some(0) && t.roots.is_empty()) || t.replacing() {
            return;
        }
        let index = at.message;
        if t.count.is_some_and(|n| index >= n) {
            // The conversation is shorter than the place (cut since): its end.
            self.restoring = None;
            self.list.reset(self.rows.len());
            self.set_following(true, cx);
            return;
        }
        if index < t.loaded_from || t.loaded_to.is_some_and(|to| index >= to) {
            self.model
                .update(cx, |m, _| m.load_around(self.id.as_deref(), index));
            return;
        }
        // Read last in a turn's details: they open, the place in view.
        self.folds.open_at(index);
        let row = self.rows.row_of(index);
        let exact = row.is_some_and(|r| self.row_message(r) == Some(index));
        self.restoring = None;
        if let Some(ix) = row {
            self.stop_glide();
            let offset = if exact { at.offset } else { 0 };
            self.list.scroll_to(ListOffset {
                item_ix: ix,
                offset_in_item: px(offset as f32),
            });
            self.set_following(false, cx);
        }
        cx.notify();
    }

    /// Brings the message a search found into view, once its conversation has it loaded.
    pub(super) fn reveal(&mut self, cx: &mut Context<Self>) {
        let model = self.model.read(cx);
        let Some((id, index)) = model.reveal.clone() else {
            return;
        };
        if self.id.as_deref() != Some(id.as_str()) {
            return;
        }
        let Some(t) = model.thread_of(self.id.as_deref()) else {
            return;
        };
        if t.count.is_none() || (t.count != Some(0) && t.roots.is_empty()) || t.replacing() {
            return;
        }
        if index < t.loaded_from || t.loaded_to.is_some_and(|to| index >= to) {
            self.model
                .update(cx, |m, _| m.load_around(self.id.as_deref(), index));
            return;
        }
        // Found in a turn's folded details: they open, the message in view.
        self.folds.open_at(index);
        let row = self.rows.row_of(index);
        self.model.update(cx, |m, _| m.reveal = None);
        if let Some(ix) = row {
            self.stop_glide();
            self.list.scroll_to(ListOffset {
                item_ix: ix,
                offset_in_item: px(0.),
            });
            self.set_following(false, cx);
        }
        cx.notify();
    }

    /// A page up or down, from the keyboard; down to the end, the list follows it again. The
    /// keys move the list without its scroll handler: the pages above, and below a window, are
    /// asked for here, before the reader reaches them.
    pub fn page(&mut self, up: bool, cx: &mut Context<Self>) {
        self.stop_glide();
        let step = self.list.viewport_bounds().size.height * 0.8;
        // Where the view's top is, from the top of what is measured. A list following its end
        // counts from below its last row: a step from there would land under the end, and the
        // next layout would bring it back. Its top is the furthest it can scroll.
        let end = self.list.max_offset_for_scrollbar().height + self.list_top();
        let top = if self.following_end() {
            end
        } else {
            -self.list.scroll_px_offset_for_scrollbar().y
        };
        let windowed = self.windowed(cx);
        match page_move(up, top, step, end, windowed) {
            PageMove::To(to) => {
                self.list.scroll_to(ListOffset {
                    item_ix: 0,
                    offset_in_item: px(0.),
                });
                // Never quite 0: a seek forward goes past the rows not measured yet (they count
                // for nothing), to the top of what is measured. At 0 the list would stay on the
                // first row loaded, up to a page above.
                self.list.scroll_by(to.max(px(1.)));
                self.set_following(false, cx);
            }
            PageMove::End => {
                self.list.scroll_to(ListOffset {
                    item_ix: self.rows.len(),
                    offset_in_item: px(0.),
                });
                self.set_following(true, cx);
            }
        }
        let first = self.list.logical_scroll_top().item_ix;
        if up && first < PREFETCH {
            self.model
                .update(cx, |m, _| m.load_older(self.id.as_deref()));
        }
        if !up && windowed && first + PREFETCH >= self.rows.len() {
            self.model
                .update(cx, |m, _| m.load_newer(self.id.as_deref()));
        }
        self.keep_place_soon(cx);
        cx.notify();
    }

    /// The thread shows a window around a search hit, not the conversation's end.
    pub(super) fn windowed(&self, cx: &App) -> bool {
        self.model
            .read(cx)
            .thread_of(self.id.as_deref())
            .is_some_and(|t| t.windowed())
    }

    /// The list sticks to its end (GPUI then holds no top of its own).
    pub(super) fn following_end(&self) -> bool {
        self.list.logical_scroll_top().item_ix >= self.list.item_count()
    }

    pub fn jump_to_bottom(&mut self, cx: &mut Context<Self>) {
        self.stop_glide();
        // From a window: the conversation's end comes back.
        self.model
            .update(cx, |m, _| m.back_to_end(self.id.as_deref()));
        self.list.reset(self.rows.len());
        self.set_following(true, cx);
        self.keep_place_soon(cx);
        cx.notify();
    }

    /// Where row `ix` is drawn in the window, once it is laid out (GPUI's own answer leaves the
    /// list's top padding out).
    pub(super) fn row_bounds(&self, ix: usize) -> Option<Bounds<Pixels>> {
        self.list.bounds_for_item(ix).map(|b| Bounds {
            origin: point(b.origin.x, b.origin.y + self.list_top()),
            size: b.size,
        })
    }

    /// The list shows its last row's end: nothing to jump to (the list may have come back to its
    /// end on its own, when what was below shrank). A row's end is its content's: the space
    /// that frames it under it is not a line to read.
    pub(super) fn at_end(&self, cx: &App) -> bool {
        let Some(last) = self.rows.len().checked_sub(1) else {
            return true;
        };
        if self.windowed(cx) {
            return false;
        }
        self.following_end()
            || self.row_bounds(last).is_some_and(|b| {
                b.bottom() - alpaa_ui::space::S4 <= self.list.viewport_bounds().bottom() + px(1.)
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pages_stop_at_a_window_end_and_follow_the_conversation_end() {
        let (step, end) = (px(400.), px(2_000.));
        assert_eq!(
            page_move(true, px(300.), step, end, false),
            PageMove::To(px(0.))
        );
        assert_eq!(
            page_move(true, px(1_000.), step, end, true),
            PageMove::To(px(600.))
        );
        assert_eq!(
            page_move(false, px(1_000.), step, end, false),
            PageMove::To(px(1_400.))
        );
        // The conversation's end: followed again.
        assert_eq!(
            page_move(false, px(1_700.), step, end, false),
            PageMove::End
        );
        // A window's end: reached, never passed, never followed.
        assert_eq!(
            page_move(false, px(1_700.), step, end, true),
            PageMove::To(end)
        );
    }
}
