//! Text selected in a rendered reply: a press and a drag select, a double click takes a word, a
//! triple click a paragraph (a heading, a cell, a code block), Shift and a press extend. One
//! selection in the window at a time: a new one clears the last. Copied as plain text.
//!
//! The renderer lists the pieces of text it draws, in their order, with their layout; a place in
//! the reply is a piece and a byte in it ([`Spot`]). What maps a place to a piece and a byte
//! (`range_in`, `copied`, `word_at`, `nearest`, `dragged`) is pure.

use std::cell::RefCell;
use std::ops::Range;
use std::rc::Rc;

use gpui::{App, Bounds, Entity, Pixels, Point, SharedString, TextLayout, WeakEntity, actions};
use unicode_segmentation::UnicodeSegmentation;

use super::Markdown;
use super::model::CODE_PAD;

actions!(
    markdown,
    [
        /// Copies the text selected in a reply.
        CopySelection,
        /// Quotes the text selected in a reply in the message being written.
        QuoteSelection
    ]
);

/// A place in the rendered text: a piece (in the order they are drawn) and a byte in it. Two
/// numbers: copied as a number is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Spot {
    pub piece: usize,
    pub at: usize,
}

impl Spot {
    pub fn new(piece: usize, at: usize) -> Self {
        Self { piece, at }
    }
}

/// What sets a piece apart from the one before it, in the text copied. A tag: copied as one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Joint {
    /// A paragraph, a heading, a code block: a blank line.
    Block,
    /// A list item, a table's row: a line break.
    Line,
    /// A table's cell after the first of its row: a tab.
    Cell,
}

impl Joint {
    fn text(self) -> &'static str {
        match self {
            Joint::Block => "\n\n",
            Joint::Line => "\n",
            Joint::Cell => "\t",
        }
    }
}

/// A piece's words, as copied.
#[derive(Debug)]
pub struct PieceText {
    pub text: SharedString,
    pub joint: Joint,
    /// Written before it when it is copied from its start: a list item's marker (`- `, `2. `).
    pub lead: Option<SharedString>,
    /// Where inline code is: the pads drawn around it (`CODE_PAD`) are never copied.
    pub code: Vec<Range<usize>>,
}

/// The pieces of text a frame drew, in order: their words, which the reply keeps to copy, and
/// their layouts, which only that frame's listeners keep (AGENTS.md §8: a reply kept in the
/// cache keeps no glyphs). Two handles, shared with the listeners (`Rc`, one thread).
#[derive(Clone)]
pub(super) struct Pieces {
    pub words: Rc<Vec<PieceText>>,
    pub layouts: Rc<Vec<TextLayout>>,
}

impl Pieces {
    /// The length of piece `ix`, 0 past the end.
    pub fn len_of(&self, ix: usize) -> usize {
        self.words.get(ix).map_or(0, |w| w.text.len())
    }

    /// The word at `spot`, as two spots.
    pub fn word_of(&self, spot: Spot) -> (Spot, Spot) {
        let text = self.words.get(spot.piece).map_or("", |w| &w.text);
        let word = word_at(text, spot.at);
        (
            Spot::new(spot.piece, word.start),
            Spot::new(spot.piece, word.end),
        )
    }
}

/// How a drag goes on: by characters, by words from the word first pressed (its two ends), by
/// whole pieces from the piece first pressed. A few numbers: copied as they are.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Unit {
    Chars,
    Words(Spot, Spot),
    Pieces(usize),
}

/// The text selected in one reply: from `anchor` (where the press was) to `head` (where the
/// pointer is), and how a drag going on extends it. A few numbers: copied as they are.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Selection {
    pub anchor: Spot,
    pub head: Spot,
    pub dragging: Option<Unit>,
}

impl Selection {
    /// Its start and end, in reading order.
    pub fn ordered(&self) -> (Spot, Spot) {
        if self.anchor <= self.head {
            (self.anchor, self.head)
        } else {
            (self.head, self.anchor)
        }
    }

    pub fn is_empty(&self) -> bool {
        self.anchor == self.head
    }

    /// Whether `spot` falls inside it (its ends included).
    pub fn holds(&self, spot: Spot) -> bool {
        let (start, end) = self.ordered();
        !self.is_empty() && start <= spot && spot <= end
    }
}

/// The bytes of piece `ix` (its `text`) between `start` and `end`, if any: on character
/// boundaries, whatever the spots say (a streamed piece parsed again may differ under them).
pub(super) fn range_in(ix: usize, text: &str, (start, end): (Spot, Spot)) -> Option<Range<usize>> {
    if ix < start.piece || ix > end.piece {
        return None;
    }
    let snap = |at: usize| {
        let mut at = at.min(text.len());
        while !text.is_char_boundary(at) {
            at -= 1;
        }
        at
    };
    let from = if ix == start.piece { snap(start.at) } else { 0 };
    let to = if ix == end.piece {
        snap(end.at)
    } else {
        text.len()
    };
    (from < to).then_some(from..to)
}

/// The plain text from `start` to `end`: each piece's words, set apart by its joint, a list
/// item's marker before it, the pads of inline code left out.
pub fn copied<'a>(
    pieces: impl IntoIterator<Item = &'a PieceText>,
    (start, end): (Spot, Spot),
) -> String {
    // Built once per copy: the text the clipboard or the quote takes.
    let mut out = String::new();
    for (ix, piece) in pieces.into_iter().enumerate() {
        let Some(range) = range_in(ix, &piece.text, (start, end)) else {
            continue;
        };
        if !out.is_empty() {
            out.push_str(piece.joint.text());
        }
        if range.start == 0
            && let Some(lead) = &piece.lead
        {
            out.push_str(lead);
        }
        let mut at = range.start;
        for (k, c) in piece.text[range.clone()].char_indices() {
            let k = range.start + k;
            let pad = CODE_PAD.contains(c) && piece.code.iter().any(|code| code.contains(&k));
            if pad {
                out.push_str(&piece.text[at..k]);
                at = k + c.len_utf8();
            }
        }
        out.push_str(&piece.text[at..range.end]);
    }
    out
}

/// The word, run of spaces or punctuation mark at byte `at` of `text` (a double click).
pub(super) fn word_at(text: &str, at: usize) -> Range<usize> {
    let mut at = at.min(text.len());
    while !text.is_char_boundary(at) {
        at -= 1;
    }
    let mut segments = text.split_word_bound_indices().peekable();
    while let Some((start, segment)) = segments.next() {
        let end = start + segment.len();
        if at < end || segments.peek().is_none() {
            return start..end;
        }
    }
    at..at
}

/// Where a point is beside a piece: on it, before its start or after its end. A tag: copied.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Side {
    On,
    Start,
    End,
}

/// The piece nearest `point`, of pieces whose bounds are given in reading order: the one under
/// it; else, of those level with it, the nearest across; else the end of the last piece above
/// it, or the start of the first one (above them all).
pub(super) fn nearest(
    bounds: impl Iterator<Item = Bounds<Pixels>>,
    point: Point<Pixels>,
) -> Option<(usize, Side)> {
    let mut level: Option<(usize, Pixels)> = None;
    let mut above: Option<usize> = None;
    let mut below: Option<usize> = None;
    for (ix, b) in bounds.enumerate() {
        // Its bottom edge is the next line's: on it, the layout would read the line's start.
        let inside = point.x >= b.left()
            && point.x <= b.right()
            && point.y >= b.top()
            && point.y < b.bottom();
        if inside {
            return Some((ix, Side::On));
        }
        if point.y >= b.top() && point.y < b.bottom() {
            let gap = if point.x < b.left() {
                b.left() - point.x
            } else {
                point.x - b.right()
            };
            if level.is_none_or(|(_, best)| gap < best) {
                level = Some((ix, gap));
            }
        } else if b.bottom() <= point.y {
            above = Some(ix);
        } else if below.is_none() {
            below = Some(ix);
        }
    }
    if let Some((ix, _)) = level {
        return Some((ix, Side::On));
    }
    match (above, below) {
        (Some(ix), _) => Some((ix, Side::End)),
        (None, Some(ix)) => Some((ix, Side::Start)),
        (None, None) => None,
    }
}

/// The selection after a drag reaches `spot`, by the drag's unit. `len_of` gives a piece's
/// length and `word_of` the word at a spot, both read from the reply.
pub(super) fn dragged(
    selection: Selection,
    spot: Spot,
    len_of: impl Fn(usize) -> usize,
    word_of: impl Fn(Spot) -> (Spot, Spot),
) -> Selection {
    let (anchor, head) = match selection.dragging {
        None | Some(Unit::Chars) => (selection.anchor, spot),
        Some(Unit::Words(start, end)) => {
            let (from, to) = word_of(spot);
            if spot < start {
                (end, from)
            } else {
                (start, to.max(end))
            }
        }
        Some(Unit::Pieces(piece)) => {
            if spot.piece < piece {
                (Spot::new(piece, len_of(piece)), Spot::new(spot.piece, 0))
            } else {
                (
                    Spot::new(piece, 0),
                    Spot::new(spot.piece, len_of(spot.piece)),
                )
            }
        }
    };
    Selection {
        anchor,
        head,
        ..selection
    }
}

/// The place under `point` in pieces laid out by the last frame (a press or a drag there).
/// Every piece listed was drawn in that frame: the reply listing them was painted, and its
/// listeners go with it.
pub(super) fn spot_at(pieces: &Pieces, point: Point<Pixels>) -> Option<Spot> {
    let (ix, side) = nearest(pieces.layouts.iter().map(TextLayout::bounds), point)?;
    let (words, layout) = (pieces.words.get(ix)?, pieces.layouts.get(ix)?);
    let len = words.text.len();
    let at = match side {
        Side::Start => 0,
        Side::End => len,
        Side::On => closest(layout, &words.text, point),
    };
    Some(Spot::new(ix, at.min(len)))
}

/// The character boundary nearest `point` in a laid out text: the layout gives the character
/// under it, and the boundary after that one when the point is nearer it.
fn closest(layout: &TextLayout, text: &str, point: Point<Pixels>) -> usize {
    match layout.index_for_position(point) {
        Err(at) => at,
        Ok(at) => {
            let Some(c) = text.get(at..).and_then(|rest| rest.chars().next()) else {
                return at;
            };
            let next = at + c.len_utf8();
            match (
                layout.position_for_index(at),
                layout.position_for_index(next),
            ) {
                (Some(a), Some(b)) if a.y == b.y && point.x - a.x > b.x - point.x => next,
                _ => at,
            }
        }
    }
}

thread_local! {
    /// The reply holding the selection, if any: one pointer, on the UI thread.
    static HELD: RefCell<Option<WeakEntity<Markdown>>> = const { RefCell::new(None) };
    /// The reply whose selection is being dragged, with the pieces its last frame drew: what a
    /// drag goes on with when the thread moves under a pointer at rest (`drag_on`). Kept only
    /// while the button is down: its glyphs go with the release.
    static DRAGGED: RefCell<Option<(WeakEntity<Markdown>, Pieces)>> = const { RefCell::new(None) };
}

/// The reply `entity`, its selection dragged, drew `pieces` in this frame.
pub(super) fn note_drag(entity: &WeakEntity<Markdown>, pieces: &Pieces) {
    // Shared: a weak handle and the frame's pieces (counted handles), replaced at each frame.
    DRAGGED.with(|d| *d.borrow_mut() = Some((entity.clone(), pieces.clone())));
}

/// The drag ended: its pieces go.
pub(super) fn forget_drag() {
    DRAGGED.with(|d| d.borrow_mut().take());
}

/// The reply being dragged and its last pieces, taken: the drag is over.
pub(super) fn take_drag() -> Option<(WeakEntity<Markdown>, Pieces)> {
    DRAGGED.with(|d| d.borrow_mut().take())
}

/// The reply being dragged and the pieces it drew last, if a drag goes on.
pub(super) fn in_drag() -> Option<(WeakEntity<Markdown>, Pieces)> {
    // Shared: counted handles, for the call.
    DRAGGED.with(|d| d.borrow().clone())
}

/// `holder` takes the selection: the reply that held it until now loses its own.
pub(super) fn hold(holder: WeakEntity<Markdown>, cx: &mut App) {
    // A second weak handle, kept by the holder's slot (the first is compared below).
    let last = HELD.with(|h| h.borrow_mut().replace(holder.clone()));
    if let Some(last) = last
        && last != holder
    {
        last.update(cx, |md, cx| md.clear_selection(cx)).ok();
    }
}

/// The reply holding a selection, if it still exists and its selection is not empty.
pub fn held(cx: &App) -> Option<Entity<Markdown>> {
    let held = HELD.with(|h| h.borrow().as_ref().and_then(WeakEntity::upgrade))?;
    held.read(cx).has_selection().then_some(held)
}

/// The reply whose selection is being dragged (its button still down), empty or not.
pub fn dragging(cx: &App) -> Option<Entity<Markdown>> {
    HELD.with(|h| h.borrow().as_ref().and_then(WeakEntity::upgrade))
        .filter(|md| md.read(cx).selection.is_some_and(|s| s.dragging.is_some()))
}

/// The offer to quote, wherever it floats, goes (the reply scrolled: it would float apart from
/// its text); the selection stays.
pub fn hide_offer(cx: &mut App) {
    if let Some(held) = HELD.with(|h| h.borrow().as_ref().and_then(WeakEntity::upgrade)) {
        held.update(cx, |md, cx| md.hide_offer(cx));
    }
}

/// The text selected in the window, if any (a reply holds it).
pub fn selected_text(cx: &App) -> Option<String> {
    held(cx).and_then(|md| md.read(cx).selected_text())
}

/// The selection, wherever it is, is cleared.
pub fn clear_selection(cx: &mut App) {
    if let Some(held) = HELD.with(|h| h.borrow().as_ref().and_then(WeakEntity::upgrade)) {
        held.update(cx, |md, cx| md.clear_selection(cx));
    }
}

#[cfg(test)]
#[path = "select_tests.rs"]
mod tests;
