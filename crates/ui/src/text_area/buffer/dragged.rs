//! The selection dragged and dropped elsewhere in the field: moved, or copied (Ctrl held). One
//! undo step; the pieces it holds go with it (a copy shares their texts); the text dropped ends
//! selected, as the system's fields leave it. Nothing drops while an input method composes: the
//! range it is writing would move under it.

use std::ops::Range;
use std::rc::Rc;

use super::{EditBuffer, EditKind, Piece};

impl EditBuffer {
    /// Where text dropped at `to` lands: on a character's boundary, out of a piece.
    pub fn landing(&self, to: usize) -> usize {
        self.snap(self.clamp(to))
    }

    /// Whether dropping the selection at `to` would do nothing: a move onto itself or its edges,
    /// a copy inside it (a copy at an edge doubles it), or an input method composing.
    pub fn drops_on_itself(&self, to: usize, copy: bool) -> bool {
        let s = &self.selection;
        let to = self.landing(to);
        s.is_empty()
            || self.marked.is_some()
            || match copy {
                true => s.start < to && to < s.end,
                false => s.start <= to && to <= s.end,
            }
    }

    /// Moves the selection to `to` (copies it there with `copy`), out of a piece, as one undo
    /// step. Where the text dropped now is (selected), or None when it would do nothing.
    pub fn drop_selection(&mut self, to: usize, copy: bool) -> Option<Range<usize>> {
        if self.drops_on_itself(to, copy) {
            return None;
        }
        let to = self.landing(to);
        // Copied: a range, two offsets, kept while the text changes.
        let from = self.selection.clone();
        let len = from.len();
        // Owned: the text leaves its place before it takes the new one; once per drop.
        let dropped = self.text[from.clone()].to_owned();
        self.note_deleting(&dropped);
        self.record(EditKind::Other, to, &dropped);
        // Where the text lands once it has left its place.
        let at = if !copy && to > from.end { to - len } else { to };
        let moved = |o: usize| match copy {
            true if o >= to => o + len,
            true => o,
            false if from.start <= o && o < from.end => at + (o - from.start),
            false if from.end <= o && o < to => o - len,
            false if to <= o && o < from.start => o + len,
            false => o,
        };
        // A copy's pieces: the texts shared, a few at most.
        let copies: Vec<Piece> = match copy {
            true => self
                .pieces
                .iter()
                .filter(|p| from.start <= p.range.start && p.range.end <= from.end)
                .map(|p| {
                    let start = at + (p.range.start - from.start);
                    Piece {
                        range: start..start + p.range.len(),
                        text: Rc::clone(&p.text),
                    }
                })
                .collect(),
            false => Vec::new(),
        };
        for p in &mut self.pieces {
            let start = moved(p.range.start);
            p.range = start..start + p.range.len();
        }
        self.pieces.extend(copies);
        self.pieces.sort_unstable_by_key(|p| p.range.start);
        if !copy {
            self.text.replace_range(from, "");
        }
        self.text.insert_str(at, &dropped);
        self.selection = at..at + len;
        self.reversed = false;
        self.last_edit = None;
        Some(at..at + len)
    }
}
