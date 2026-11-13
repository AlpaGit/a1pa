//! The text and selection of a `TextArea`, with every editing operation that does not depend on
//! layout. Pure Rust, fully unit-tested.
//!
//! Offsets are UTF-8 byte indices, always on a character boundary. The selection has an anchor
//! (where it started) and a head (where the caret is); `reversed` means the head is at the start.

use std::ops::Range;

use unicode_segmentation::UnicodeSegmentation;

mod pieces;

pub use pieces::{Fold, Piece};

/// Undo history depth. Snapshots are whole texts: a composer holds kilobytes (a long paste is a
/// piece, its text shared), so this stays small.
const UNDO_LIMIT: usize = 200;
/// The history's texts at most, in bytes: a long text kept in line (a paste unfolded) keeps a few
/// steps, never 200 copies of itself.
const UNDO_BYTES: usize = 8 << 20;

#[derive(Clone, Debug, PartialEq, Eq)]
struct Snapshot {
    text: String,
    selection: Range<usize>,
    reversed: bool,
    /// Shared texts: a snapshot copies no paste.
    pieces: Vec<Piece>,
}

/// How an edit was made, which decides whether it merges with the previous undo step.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditKind {
    /// Characters typed one by one (or composed by an IME).
    Typing,
    /// Characters deleted one by one.
    Deleting,
    /// Anything else (paste, cut, delete word): always its own undo step.
    Other,
}

#[derive(Clone, Debug, Default)]
pub struct EditBuffer {
    text: String,
    selection: Range<usize>,
    reversed: bool,
    marked: Option<Range<usize>>,
    /// Runs that stand for a longer text and act as one character (pieces).
    pieces: Vec<Piece>,
    undo_stack: Vec<Snapshot>,
    redo_stack: Vec<Snapshot>,
    /// The kind of the last edit and the caret right after it, while the next one may merge.
    last_edit: Option<(EditKind, usize)>,
    /// The text (each piece unfolded) a run of deletions began on, while it goes on: whatever
    /// deletes it (keys held, words, a selection), until something is written, undone or set.
    deleting: Option<String>,
}

impl EditBuffer {
    pub fn new(text: impl Into<String>) -> Self {
        let text = text.into();
        let end = text.len();
        Self {
            text,
            selection: end..end,
            ..Default::default()
        }
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn len(&self) -> usize {
        self.text.len()
    }

    pub fn is_empty(&self) -> bool {
        self.text.is_empty()
    }

    pub fn selection(&self) -> Range<usize> {
        self.selection.clone()
    }

    pub fn is_reversed(&self) -> bool {
        self.reversed
    }

    /// Where the caret is drawn.
    pub fn head(&self) -> usize {
        if self.reversed {
            self.selection.start
        } else {
            self.selection.end
        }
    }

    /// The fixed end of the selection.
    pub fn anchor(&self) -> usize {
        if self.reversed {
            self.selection.end
        } else {
            self.selection.start
        }
    }

    /// The range being composed by an input method, if any.
    pub fn marked(&self) -> Option<Range<usize>> {
        self.marked.clone()
    }

    pub fn unmark(&mut self) {
        self.marked = None;
    }

    /// Replaces everything, caret at the end, history cleared (a load, not an edit).
    pub fn set_text(&mut self, text: impl Into<String>) {
        *self = Self::new(text);
    }

    // Selection --------------------------------------------------------------------------------

    /// Moves the caret, collapsing the selection (out of a piece, at its nearer edge).
    pub fn move_to(&mut self, offset: usize) {
        let offset = self.snap(self.clamp(offset));
        self.selection = offset..offset;
        self.reversed = false;
        self.last_edit = None;
    }

    /// Moves the head, keeping the anchor.
    pub fn select_to(&mut self, offset: usize) {
        let head = self.clamp(offset);
        let anchor = self.anchor();
        self.set_selection(anchor, head);
    }

    /// Selects from `anchor` to `head` (in either order), each piece it touches whole.
    pub fn set_selection(&mut self, anchor: usize, head: usize) {
        let (anchor, head) = (self.clamp(anchor), self.clamp(head));
        self.reversed = head < anchor;
        self.selection = match anchor == head {
            true => {
                let at = self.snap(head);
                at..at
            }
            false => self.cover(anchor.min(head)..anchor.max(head)),
        };
        self.last_edit = None;
    }

    pub fn select_all(&mut self) {
        self.set_selection(0, self.text.len());
    }

    /// The nearest character boundary at or before `offset`, within the text.
    pub fn clamp(&self, offset: usize) -> usize {
        let mut offset = offset.min(self.text.len());
        while !self.text.is_char_boundary(offset) {
            offset -= 1;
        }
        offset
    }

    // Boundaries -------------------------------------------------------------------------------

    /// The caret's place one character back: a piece counts as one.
    pub fn prev_grapheme(&self, offset: usize) -> usize {
        let offset = self.clamp(offset);
        if let Some(p) = self.ending_at(offset) {
            return p.range.start;
        }
        let prev = self.text[..offset]
            .grapheme_indices(true)
            .next_back()
            .map_or(0, |(ix, _)| ix);
        self.snap_to(prev, true)
    }

    /// The caret's place one character on: a piece counts as one.
    pub fn next_grapheme(&self, offset: usize) -> usize {
        let offset = self.clamp(offset);
        if let Some(p) = self.starting_at(offset) {
            return p.range.end;
        }
        let next = self.text[offset..]
            .graphemes(true)
            .next()
            .map_or(offset, |g| offset + g.len());
        self.snap_to(next, false)
    }

    /// Start of the word before `offset` (skipping spaces and punctuation), or 0: a piece is
    /// one word.
    pub fn prev_word(&self, offset: usize) -> usize {
        let offset = self.clamp(offset);
        let prev = self
            .text
            .split_word_bound_indices()
            .rev()
            .find(|(start, word)| *start < offset && is_word(word))
            .map_or(0, |(start, _)| start);
        self.snap_to(prev, true)
    }

    /// End of the word after `offset` (skipping spaces and punctuation), or the end of the text:
    /// a piece is one word.
    pub fn next_word(&self, offset: usize) -> usize {
        let offset = self.clamp(offset);
        let next = self
            .text
            .split_word_bound_indices()
            .find(|(start, word)| start + word.len() > offset && is_word(word))
            .map_or(self.text.len(), |(start, word)| start + word.len());
        self.snap_to(next, false)
    }

    /// The word, run of spaces or punctuation mark containing `offset` (for double-click): a
    /// piece is one.
    pub fn word_range_at(&self, offset: usize) -> Range<usize> {
        let offset = self.clamp(offset);
        if let Some(p) = self
            .pieces
            .iter()
            .find(|p| p.range.start <= offset && offset < p.range.end)
        {
            // Copied: a range, two offsets.
            return p.range.clone();
        }
        let mut segments = self.text.split_word_bound_indices().peekable();
        while let Some((start, segment)) = segments.next() {
            let end = start + segment.len();
            if offset < end || segments.peek().is_none() {
                return start..end;
            }
        }
        offset..offset
    }

    /// The logical line containing `offset`, without its line break (for triple-click).
    pub fn line_range_at(&self, offset: usize) -> Range<usize> {
        let offset = self.clamp(offset);
        let start = self.text[..offset].rfind('\n').map_or(0, |ix| ix + 1);
        let end = self.text[offset..]
            .find('\n')
            .map_or(self.text.len(), |ix| offset + ix);
        start..end
    }

    // Editing ----------------------------------------------------------------------------------

    /// Replaces `range` (or the marked range, or the selection) with `new_text`, caret after it.
    pub fn replace(&mut self, range: Option<Range<usize>>, new_text: &str, kind: EditKind) {
        // Copied below: ranges, two offsets each.
        let range = range
            .map(|r| self.clamp(r.start)..self.clamp(r.end))
            .or_else(|| self.marked.clone())
            .unwrap_or_else(|| self.selection.clone());
        let range = self.cover(range.start.min(range.end)..range.start.max(range.end));
        if range.is_empty() && new_text.is_empty() {
            return;
        }
        // A piece taken is its own undo step, never merged into the keys around it.
        let kind = match self.takes_piece(&range) {
            true => EditKind::Other,
            false => kind,
        };
        self.note_deleting(new_text);
        self.record(kind, range.start, new_text);
        self.text.replace_range(range.clone(), new_text);
        self.edit_pieces(&range, new_text.len());
        let caret = range.start + new_text.len();
        self.selection = caret..caret;
        self.reversed = false;
        self.marked = None;
        self.last_edit = Some((kind, caret));
    }

    /// Like [`Self::replace`], but leaves `new_text` marked as being composed by an input method,
    /// with the selection at `selected` (relative to `new_text`), as the platform asks.
    pub fn replace_and_mark(
        &mut self,
        range: Option<Range<usize>>,
        new_text: &str,
        selected: Option<Range<usize>>,
    ) {
        // Copied below: ranges, two offsets each.
        let range = range
            .map(|r| self.clamp(r.start)..self.clamp(r.end))
            .or_else(|| self.marked.clone())
            .unwrap_or_else(|| self.selection.clone());
        let range = self.cover(range.start.min(range.end)..range.start.max(range.end));
        self.note_deleting(new_text);
        self.record(EditKind::Typing, range.start, new_text);
        self.text.replace_range(range.clone(), new_text);
        self.edit_pieces(&range, new_text.len());
        let start = range.start;
        self.marked = (!new_text.is_empty()).then(|| start..start + new_text.len());
        let selection = selected
            .map(|s| start + s.start.min(new_text.len())..start + s.end.min(new_text.len()))
            .unwrap_or(start + new_text.len()..start + new_text.len());
        self.selection = self.clamp(selection.start)..self.clamp(selection.end);
        self.reversed = false;
        self.last_edit = Some((EditKind::Typing, self.selection.end));
    }

    /// Types `text` over the selection.
    pub fn insert(&mut self, text: &str, kind: EditKind) {
        self.replace(None, text, kind);
    }

    /// Deletes the selection, or the grapheme before the caret.
    pub fn backspace(&mut self) {
        if self.selection.is_empty() {
            let start = self.prev_grapheme(self.selection.start);
            self.replace(Some(start..self.selection.start), "", EditKind::Deleting);
        } else {
            self.replace(None, "", EditKind::Other);
        }
    }

    /// Deletes the selection, or the grapheme after the caret.
    pub fn delete(&mut self) {
        if self.selection.is_empty() {
            let end = self.next_grapheme(self.selection.end);
            self.replace(Some(self.selection.end..end), "", EditKind::Deleting);
        } else {
            self.replace(None, "", EditKind::Other);
        }
    }

    pub fn delete_word_left(&mut self) {
        if self.selection.is_empty() {
            let start = self.prev_word(self.selection.start);
            self.replace(Some(start..self.selection.start), "", EditKind::Other);
        } else {
            self.replace(None, "", EditKind::Other);
        }
    }

    pub fn delete_word_right(&mut self) {
        if self.selection.is_empty() {
            let end = self.next_word(self.selection.end);
            self.replace(Some(self.selection.end..end), "", EditKind::Other);
        } else {
            self.replace(None, "", EditKind::Other);
        }
    }

    // History ----------------------------------------------------------------------------------

    #[cfg(test)]
    pub fn can_undo(&self) -> bool {
        !self.undo_stack.is_empty()
    }

    #[cfg(test)]
    pub fn can_redo(&self) -> bool {
        !self.redo_stack.is_empty()
    }

    /// Before an edit writing `new_text`: a deletion begins a run (the text it began on kept),
    /// or goes on with one; anything written ends it.
    fn note_deleting(&mut self, new_text: &str) {
        match new_text.is_empty() {
            // Allocated: the text unfolded, once per run of deletions.
            true if self.deleting.is_none() => self.deleting = Some(self.full_text().into_owned()),
            true => {}
            false => self.deleting = None,
        }
    }

    /// When a run of deletions left nothing but blanks: the text it began on, taken (once). An
    /// undo that empties the field is not a deletion: it gives nothing.
    pub fn take_emptied(&mut self) -> Option<String> {
        match self.text.trim().is_empty() {
            true => self.deleting.take(),
            false => None,
        }
    }

    pub fn undo(&mut self) -> bool {
        let Some(snapshot) = self.undo_stack.pop() else {
            return false;
        };
        let current = self.snapshot();
        self.redo_stack.push(current);
        self.restore(snapshot);
        true
    }

    pub fn redo(&mut self) -> bool {
        let Some(snapshot) = self.redo_stack.pop() else {
            return false;
        };
        let current = self.snapshot();
        self.undo_stack.push(current);
        self.restore(snapshot);
        true
    }

    fn snapshot(&self) -> Snapshot {
        Snapshot {
            // Copied: the step keeps the text as it was (bounded by `UNDO_BYTES`).
            text: self.text.clone(),
            selection: self.selection.clone(),
            reversed: self.reversed,
            // Shared texts: the pieces' copies cost their ranges.
            pieces: self.pieces.clone(),
        }
    }

    fn restore(&mut self, snapshot: Snapshot) {
        self.text = snapshot.text;
        self.selection = snapshot.selection;
        self.reversed = snapshot.reversed;
        self.pieces = snapshot.pieces;
        self.marked = None;
        self.last_edit = None;
        self.deleting = None;
    }

    /// Saves the state before an edit, unless the edit continues the current undo step: typing
    /// merges until a word ends, deleting merges while the caret does not jump.
    fn record(&mut self, kind: EditKind, at: usize, new_text: &str) {
        let continues = match self.last_edit {
            Some((last, caret)) if last == kind && kind != EditKind::Other => match kind {
                EditKind::Typing => caret == at && !self.word_ended_at(at, new_text),
                EditKind::Deleting => caret == at || caret == self.selection.end,
                EditKind::Other => false,
            },
            _ => false,
        } || self.marked.is_some();
        if continues {
            return;
        }
        let snapshot = self.snapshot();
        self.undo_stack.push(snapshot);
        if self.undo_stack.len() > UNDO_LIMIT {
            self.undo_stack.remove(0);
        }
        let mut bytes: usize = self.undo_stack.iter().map(|s| s.text.len()).sum();
        while bytes > UNDO_BYTES && self.undo_stack.len() > 1 {
            bytes -= self.undo_stack.remove(0).text.len();
        }
        self.redo_stack.clear();
    }

    /// True when typing `next` at `at` starts a new word after whitespace.
    fn word_ended_at(&self, at: usize, next: &str) -> bool {
        let prev_is_space = self.text[..at]
            .chars()
            .next_back()
            .is_some_and(char::is_whitespace);
        let next_is_space = next.chars().next().is_some_and(char::is_whitespace);
        prev_is_space && !next_is_space
    }
}

fn is_word(segment: &str) -> bool {
    segment.chars().any(char::is_alphanumeric)
}

/// UTF-8 offset of the UTF-16 offset `utf16` in `text` (platform input APIs speak UTF-16).
pub fn offset_from_utf16(text: &str, utf16: usize) -> usize {
    let mut utf8 = 0;
    let mut count = 0;
    for ch in text.chars() {
        if count >= utf16 {
            break;
        }
        count += ch.len_utf16();
        utf8 += ch.len_utf8();
    }
    utf8
}

/// UTF-16 offset of the UTF-8 offset `utf8` in `text`.
pub fn offset_to_utf16(text: &str, utf8: usize) -> usize {
    let mut utf16 = 0;
    let mut count = 0;
    for ch in text.chars() {
        if count >= utf8 {
            break;
        }
        count += ch.len_utf8();
        utf16 += ch.len_utf16();
    }
    utf16
}

#[cfg(test)]
mod tests;
