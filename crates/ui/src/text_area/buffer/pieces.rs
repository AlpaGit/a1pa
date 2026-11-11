//! Pieces: runs of the text that stand for a longer text and act as one character (a long paste
//! folded in the composer). The caret never goes inside one; an edit that touches one takes it
//! whole; moving over one skips it; a selection takes it whole; what is copied of it is the text
//! it stands for. Each keeps that text shared (`Rc`): the undo history snapshots the pieces at
//! every step without copying what they stand for.

use std::borrow::Cow;
use std::ops::Range;
use std::rc::Rc;

use super::{EditBuffer, EditKind};

/// A run of the field's text (its label) standing for `text`.
// Clone: each undo step keeps the pieces as they were (a range and a shared text each).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Piece {
    /// Where its label is in the field's text: never empty, on character boundaries.
    pub range: Range<usize>,
    /// What it stands for.
    pub text: Rc<str>,
}

impl EditBuffer {
    /// The pieces of the text, in its order.
    pub fn pieces(&self) -> &[Piece] {
        &self.pieces
    }

    /// The piece `offset` falls strictly inside of.
    fn inside(&self, offset: usize) -> Option<&Piece> {
        self.pieces
            .iter()
            .find(|p| p.range.start < offset && offset < p.range.end)
    }

    /// The piece that ends at `offset`, or starts there.
    pub(super) fn ending_at(&self, offset: usize) -> Option<&Piece> {
        self.pieces.iter().find(|p| p.range.end == offset)
    }

    pub(super) fn starting_at(&self, offset: usize) -> Option<&Piece> {
        self.pieces.iter().find(|p| p.range.start == offset)
    }

    /// `offset` out of a piece, at its nearer edge.
    pub(super) fn snap(&self, offset: usize) -> usize {
        match self.inside(offset) {
            Some(p) if offset - p.range.start <= p.range.end - offset => p.range.start,
            Some(p) => p.range.end,
            None => offset,
        }
    }

    /// `offset` out of a piece, at its start (`back`) or its end.
    pub(super) fn snap_to(&self, offset: usize, back: bool) -> usize {
        match self.inside(offset) {
            Some(p) if back => p.range.start,
            Some(p) => p.range.end,
            None => offset,
        }
    }

    /// `range` grown to take whole every piece it touches; an empty one inside a piece goes to
    /// its end (what is typed there goes after it).
    pub(super) fn cover(&self, range: Range<usize>) -> Range<usize> {
        if range.is_empty() {
            let at = self
                .inside(range.start)
                .map_or(range.start, |p| p.range.end);
            return at..at;
        }
        let mut out = range;
        for p in &self.pieces {
            if p.range.start < out.end && p.range.end > out.start {
                out.start = out.start.min(p.range.start);
                out.end = out.end.max(p.range.end);
            }
        }
        out
    }

    /// Whether `range` takes a piece.
    pub(super) fn takes_piece(&self, range: &Range<usize>) -> bool {
        self.pieces
            .iter()
            .any(|p| p.range.start < range.end && p.range.end > range.start)
    }

    /// The pieces once `new_len` bytes took the place of `range` (whole pieces only): those it
    /// took go, those after it move with the text.
    pub(super) fn edit_pieces(&mut self, range: &Range<usize>, new_len: usize) {
        self.pieces
            .retain(|p| !(p.range.start < range.end && p.range.end > range.start));
        for p in &mut self.pieces {
            if p.range.start >= range.end {
                let start = p.range.start - range.end + range.start + new_len;
                p.range = start..start + p.range.len();
            }
        }
    }

    /// The text with every piece unfolded (borrowed when it holds none).
    pub fn full_text(&self) -> Cow<'_, str> {
        self.full_of(0..self.text.len())
    }

    /// `range` of the text, each piece wholly in it unfolded (borrowed when there is none).
    pub fn full_of(&self, range: Range<usize>) -> Cow<'_, str> {
        let range = self.clamp(range.start)..self.clamp(range.end);
        let inner = || {
            self.pieces
                .iter()
                .filter(|p| range.start <= p.range.start && p.range.end <= range.end)
        };
        if inner().next().is_none() {
            return Cow::Borrowed(&self.text[range]);
        }
        let grown: usize = inner().map(|p| p.text.len()).sum();
        // Allocated once: the text unfolded, as long as it is.
        let mut out = String::with_capacity(range.len() + grown);
        let mut at = range.start;
        for p in inner() {
            out.push_str(&self.text[at..p.range.start]);
            out.push_str(&p.text);
            at = p.range.end;
        }
        out.push_str(&self.text[at..range.end]);
        Cow::Owned(out)
    }

    /// The selection, its pieces unfolded: what is copied.
    pub fn selected_full(&self) -> Cow<'_, str> {
        // Copied: a range, two offsets.
        self.full_of(self.selection.clone())
    }

    /// Types `label` over the selection as a piece standing for `text`: its own undo step.
    pub fn insert_piece(&mut self, label: &str, text: Rc<str>) {
        if label.is_empty() {
            return;
        }
        self.replace(None, label, EditKind::Other);
        let end = self.selection.end;
        let start = end - label.len();
        let at = self.pieces.partition_point(|p| p.range.start < start);
        self.pieces.insert(
            at,
            Piece {
                range: start..end,
                text,
            },
        );
    }

    /// Unfolds piece `ix` in place: its text takes the place of its label, the selection kept
    /// where it was in the text around it. Its own undo step. Where the text now is.
    pub fn unfold(&mut self, ix: usize) -> Option<Range<usize>> {
        self.unfold_all(&[ix])
    }

    /// Unfolds piece `ix`, the history already saved.
    fn unfold_one(&mut self, ix: usize) -> Option<Range<usize>> {
        // Shared, not copied: the text goes into the field, the history keeps the piece.
        let text = Rc::clone(&self.pieces.get(ix)?.text);
        // Copied: a range, two offsets, kept while the pieces change.
        let range = self.pieces[ix].range.clone();
        let (anchor, head) = (self.anchor(), self.head());
        self.text.replace_range(range.clone(), &text);
        self.edit_pieces(&range, text.len());
        let moved = |o: usize| {
            if o >= range.end {
                o - range.end + range.start + text.len()
            } else {
                o.min(range.start)
            }
        };
        self.set_selection(moved(anchor), moved(head));
        self.marked = None;
        Some(range.start..range.start + text.len())
    }

    /// The pieces an unfold asked here acts on: those the selection takes, else the one beside
    /// the caret (before it first), else every one.
    pub fn pieces_to_unfold(&self) -> Vec<usize> {
        // Copied: a range, two offsets.
        let sel = self.selection.clone();
        let taken = |p: &Piece| p.range.start < sel.end && p.range.end > sel.start;
        // A few indices, once per gesture: the caller unfolds them.
        let pick: Vec<usize> = if sel.is_empty() {
            // The one before the caret, else the one after it.
            self.pieces
                .iter()
                .position(|p| p.range.end == sel.start)
                .or_else(|| self.pieces.iter().position(|p| p.range.start == sel.start))
                .into_iter()
                .collect()
        } else {
            (0..self.pieces.len())
                .filter(|&ix| taken(&self.pieces[ix]))
                .collect()
        };
        if pick.is_empty() {
            // Built once per gesture: every piece.
            return (0..self.pieces.len()).collect();
        }
        pick
    }

    /// Unfolds the pieces at `ixs` (in order, apart), the last first so the others keep their
    /// place: one undo step. The range the first unfolded now holds.
    pub fn unfold_all(&mut self, ixs: &[usize]) -> Option<Range<usize>> {
        let first = self.pieces.get(*ixs.first()?)?.range.start;
        let apart = ixs.windows(2).all(|w| w[0] < w[1]);
        if !apart || ixs.iter().any(|&ix| ix >= self.pieces.len()) {
            return None;
        }
        self.record(EditKind::Other, first, "");
        let mut unfolded = None;
        for &ix in ixs.iter().rev() {
            unfolded = self.unfold_one(ix);
        }
        self.last_edit = None;
        unfolded
    }

    /// Replaces everything with `full`, each of `folds` folded into its piece, caret at the end,
    /// history cleared (a load, not an edit). A fold that does not stand for its place in `full`
    /// (out of its bounds, across another, not its text) stays unfolded: the text is whole either
    /// way, never a label in place of what it stood for.
    pub fn set_text_folded(&mut self, full: &str, folds: Vec<Fold>) {
        // Built once per load: the text as the field shows it, as short as its folds make it.
        let mut shown = String::with_capacity(full.len().min(4096));
        let mut pieces = Vec::with_capacity(folds.len());
        let mut at = 0;
        for f in folds {
            let fits = f.range.start >= at
                && f.range.start < f.range.end
                && !f.label.is_empty()
                // Copied: a range, two offsets.
                && full.get(f.range.clone()) == Some(&*f.text);
            if !fits {
                continue;
            }
            shown.push_str(&full[at..f.range.start]);
            let start = shown.len();
            shown.push_str(&f.label);
            pieces.push(Piece {
                range: start..shown.len(),
                text: f.text,
            });
            at = f.range.end;
        }
        shown.push_str(&full[at..]);
        *self = Self::new(shown);
        self.pieces = pieces;
    }
}

/// A run of a text to load folded (`set_text_folded`): where it is in the whole text, the label
/// the field shows for it, and the text it stands for (shared, never copied again).
pub struct Fold {
    pub range: Range<usize>,
    pub label: String,
    pub text: Rc<str>,
}
