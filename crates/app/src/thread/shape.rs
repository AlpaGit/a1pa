//! The thread's rows, kept in step with the model's items edit by edit. Items change at their
//! ends only (a page above, messages logged at the end, pages given back), so rows are matched by
//! the message they start at, from both ends: an event costs what changed, never what is loaded
//! (AGENTS.md §8). A row holds no text: it is read from the model when drawn.

use std::collections::VecDeque;
use std::ops::Range;

use crate::model::Item;

/// What a row of the list shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Row {
    /// An item of the thread, by its first message.
    Item(u64),
    /// A quiet line: an automatic switch, said before message `at`.
    Note(u64),
    /// Another a1pa process holds the conversation: a quiet line, never an error.
    Elsewhere,
    /// The reply being written (and its thought).
    Live,
    /// The agent's questions to the user, after what it wrote (`decisions`).
    Decisions,
    /// A failure, in place, with its action.
    Failure,
    /// The turn the user sent last, from their message on: one row at least as tall as the
    /// view, so their message stays at the top while the reply is short.
    Turn,
}

impl Row {
    /// Where a row of the conversation sits: an item just after the line said before it.
    fn key(self) -> u64 {
        match self {
            Row::Item(first) => first.saturating_mul(2).saturating_add(1),
            Row::Note(at) => at.saturating_mul(2),
            _ => u64::MAX,
        }
    }

    /// The first message of an item's row.
    fn item(self) -> Option<u64> {
        match self {
            Row::Item(first) => Some(first),
            _ => None,
        }
    }

    /// The message a row starts at (the line before a message: that message).
    pub(super) fn message(self) -> Option<u64> {
        match self {
            Row::Item(first) | Row::Note(first) => Some(first),
            _ => None,
        }
    }
}

/// What the rows are made of, as the model holds it now.
pub(super) struct Shape<'a> {
    pub items: &'a [Item],
    /// The automatic switch's line goes before the first item at or after this message.
    pub note: Option<u64>,
    /// The first message of the turn the user sent last, when its item is loaded.
    pub anchor: Option<u64>,
    pub elsewhere: bool,
    pub live: bool,
    pub decisions: bool,
    pub failure: bool,
}

/// The rows before the turn (or before the reply being written), in order, sorted by key.
struct Head<'a> {
    items: &'a [Item],
    /// The note's place among them, and its message.
    note: Option<(usize, u64)>,
}

impl Head<'_> {
    fn len(&self) -> usize {
        self.items.len() + usize::from(self.note.is_some())
    }

    fn get(&self, j: usize) -> Row {
        match self.note {
            Some((at, message)) if j == at => Row::Note(message),
            Some((at, _)) if j > at => Row::Item(self.items[j - 1].first()),
            _ => Row::Item(self.items[j].first()),
        }
    }

    /// How many of its rows sort before `key`.
    fn below(&self, key: u64) -> usize {
        self.items
            .partition_point(|i| Row::Item(i.first()).key() < key)
            + usize::from(self.note.is_some_and(|(_, at)| Row::Note(at).key() < key))
    }
}

impl<'a> Shape<'a> {
    fn head(&self) -> Head<'a> {
        let n = match self.anchor {
            Some(a) => self.items.partition_point(|i| i.first() < a),
            None => self.items.len(),
        };
        let items = &self.items[..n];
        let note = self
            .note_in_head()
            .map(|at| (items.partition_point(|i| i.first() < at), at));
        Head { items, note }
    }

    /// The note, when it falls before the turn.
    fn note_in_head(&self) -> Option<u64> {
        self.note.filter(|at| self.anchor.is_none_or(|a| *at <= a))
    }

    fn tail(&self) -> Vec<Row> {
        if self.anchor.is_some() {
            return vec![Row::Turn];
        }
        let mut tail = Vec::new();
        if self.elsewhere {
            tail.push(Row::Elsewhere);
        }
        if self.live {
            tail.push(Row::Live);
        }
        if self.decisions {
            tail.push(Row::Decisions);
        }
        if self.failure {
            tail.push(Row::Failure);
        }
        tail
    }

    /// What the turn row shows, from the user's message on.
    pub(super) fn turn(&self) -> Vec<Row> {
        let Some(anchor) = self.anchor else {
            return Vec::new();
        };
        let from = self.items.partition_point(|i| i.first() < anchor);
        let mut note = self.note.filter(|at| *at > anchor);
        let mut rows = Vec::new();
        for item in &self.items[from..] {
            if let Some(at) = note
                && item.first() >= at
            {
                rows.push(Row::Note(at));
                note = None;
            }
            rows.push(Row::Item(item.first()));
        }
        if let Some(at) = note {
            rows.push(Row::Note(at));
        }
        if self.elsewhere {
            rows.push(Row::Elsewhere);
        }
        if self.live {
            rows.push(Row::Live);
        }
        if self.decisions {
            rows.push(Row::Decisions);
        }
        if self.failure {
            rows.push(Row::Failure);
        }
        rows
    }
}

/// A change the list is told: the rows in `.0` were replaced by `.1` new ones.
pub(super) type Splice = (Range<usize>, usize);

/// The rows shown, the turn or the reply being written last.
#[derive(Default)]
pub(super) struct Rows {
    rows: VecDeque<Row>,
    /// How many rows end the list after the items (the turn, the reply, the failure).
    tail: usize,
    /// The note among the items, if it is there.
    note: Option<u64>,
    /// Where the turn starts, if it is shown.
    anchor: Option<u64>,
}

impl Rows {
    pub fn len(&self) -> usize {
        self.rows.len()
    }

    pub fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }

    pub fn get(&self, ix: usize) -> Option<Row> {
        self.rows.get(ix).copied()
    }

    fn head_len(&self) -> usize {
        self.rows.len() - self.tail
    }

    /// The rows from scratch (a conversation shown, its items replaced wholesale).
    pub fn build(&mut self, shape: &Shape) {
        let head = shape.head();
        self.rows = (0..head.len()).map(|j| head.get(j)).collect();
        let tail = shape.tail();
        self.tail = tail.len();
        self.rows.extend(tail);
        self.note = shape.note_in_head();
        self.anchor = shape.anchor;
    }

    /// Brings the rows in step with `shape`. Returns the splices to tell the list, in order,
    /// and the messages whose rows went.
    pub fn update(&mut self, shape: &Shape) -> (Vec<Splice>, Vec<u64>) {
        let mut splices = Vec::new();
        let mut gone = Vec::new();
        let head = shape.head();
        // The note moved (another switch): out of where it was; the new one comes with the
        // rows that follow it.
        let note = head.note.map(|(_, at)| at);
        if self.note != note
            && let Some(at) = self.note.take()
        {
            let k = self.rows.partition_point(|r| r.key() < Row::Note(at).key());
            if self.rows.get(k) == Some(&Row::Note(at)) {
                self.rows.remove(k);
                splices.push((k..k + 1, 0));
            }
        }
        let old_len = self.head_len();
        let new_len = head.len();
        match self.ends(&head, old_len, new_len) {
            Some(ends) => self.apply(&head, ends, &mut splices, &mut gone),
            None if old_len == 0 && new_len == 0 => {}
            None => {
                // Nothing in common: all the rows before the tail are new.
                gone.extend(self.rows.drain(..old_len).filter_map(Row::item));
                for j in (0..new_len).rev() {
                    self.rows.push_front(head.get(j));
                }
                splices.push((0..old_len, new_len));
            }
        }
        self.note = note;
        // The tail: only the rows that differ, between those that stayed at both ends. A turn
        // starting over is a new row: the last turn's items took its place above it.
        let at = new_len;
        let tail = shape.tail();
        let old: Vec<Row> = self.rows.range(at..).copied().collect();
        let turn_moved = self.anchor != shape.anchor
            && old.first() == Some(&Row::Turn)
            && tail.first() == Some(&Row::Turn);
        let (same, end) = if turn_moved {
            (0, 0)
        } else {
            let same = old.iter().zip(&tail).take_while(|(a, b)| a == b).count();
            let room = old.len().min(tail.len()) - same;
            let end = old
                .iter()
                .rev()
                .zip(tail.iter().rev())
                .take(room)
                .take_while(|(a, b)| a == b)
                .count();
            (same, end)
        };
        if same + end < old.len().max(tail.len()) {
            self.rows.truncate(at);
            self.rows.extend(tail.iter().copied());
            let count = tail.len() - same - end;
            match splices.last_mut() {
                // Rows the items gained or lost just before a tail row replaced: one splice. A
                // reader on that row (the reply being written, now logged; the turn, now the
                // last one's items) keeps their place in what took it (`splice_rows`); told
                // apart, they would be carried to the end or onto the new turn.
                Some((range, added)) if same == 0 && range.start + *added == at => {
                    range.end += old.len() - end;
                    *added += count;
                }
                _ => splices.push((at + same..at + old.len() - end, count)),
            }
        }
        self.tail = tail.len();
        self.anchor = shape.anchor;
        (splices, gone)
    }

    /// How the rows before the tail meet the new ones: removed and added at the front, a row
    /// replaced there (a message whose start came with a page above), removed and added at the
    /// back. None when they share nothing, or the middle did not stay as it was.
    fn ends(&self, head: &Head, old_len: usize, new_len: usize) -> Option<Ends> {
        if old_len == 0 || new_len == 0 {
            return None;
        }
        let first_old = self.rows[0].key();
        let last_old = self.rows[old_len - 1].key();
        let first_new = head.get(0).key();
        let last_new = head.get(new_len - 1).key();
        if first_new > last_old {
            return None;
        }
        if last_new < first_old {
            // The only row shown grew a start above it, with the page that brought it.
            let grew = old_len == 1
                && matches!(self.rows[0], Row::Item(_))
                && matches!(head.get(new_len - 1), Row::Item(_));
            return grew.then_some(Ends {
                removed: 0,
                added: new_len - 1,
                replaced: true,
                removed_back: 0,
                added_back: 0,
            });
        }
        let removed = self
            .rows
            .partition_point(|r| r.key() < first_new)
            .min(old_len);
        let mut added = head.below(first_old);
        let mut replaced = false;
        if removed < old_len && added < new_len && self.rows[removed] != head.get(added) {
            // The first row shown grew a start above it: the row is the same one, its message
            // now begins earlier.
            if removed == 0
                && added > 0
                && matches!(self.rows[0], Row::Item(_))
                && matches!(head.get(added - 1), Row::Item(_))
            {
                added -= 1;
                replaced = true;
            } else {
                return None;
            }
        }
        let kept = self
            .rows
            .partition_point(|r| r.key() <= last_new)
            .min(old_len);
        let removed_back = old_len - kept;
        let added_back = new_len - head.below(last_old.saturating_add(1));
        let middle_old = old_len.checked_sub(removed + removed_back)?;
        let middle_new = new_len.checked_sub(added + added_back)?;
        if middle_old != middle_new || removed + removed_back > old_len {
            return None;
        }
        if middle_old > 0
            && self.rows[old_len - removed_back - 1] != head.get(new_len - added_back - 1)
        {
            return None;
        }
        Some(Ends {
            removed,
            added,
            replaced,
            removed_back,
            added_back,
        })
    }

    fn apply(&mut self, head: &Head, e: Ends, splices: &mut Vec<Splice>, gone: &mut Vec<u64>) {
        let old_len = self.head_len();
        let new_len = head.len();
        if e.replaced {
            if let Some(m) = self.rows[0].item() {
                gone.push(m);
            }
            self.rows[0] = head.get(e.added);
        }
        if e.removed > 0 || e.added > 0 {
            gone.extend(self.rows.drain(..e.removed).filter_map(Row::item));
            for j in (0..e.added).rev() {
                self.rows.push_front(head.get(j));
            }
            splices.push((0..e.removed, e.added));
        }
        if e.removed_back > 0 || e.added_back > 0 {
            let at = old_len - e.removed - e.removed_back + e.added;
            gone.extend(
                self.rows
                    .drain(at..at + e.removed_back)
                    .filter_map(Row::item),
            );
            for j in 0..e.added_back {
                self.rows
                    .insert(at + j, head.get(new_len - e.added_back + j));
            }
            splices.push((at..at + e.removed_back, e.added_back));
        }
    }

    /// The row showing message `index`: the last one starting at or before it, the turn from
    /// its first message on.
    pub fn row_of(&self, index: u64) -> Option<usize> {
        if let Some(anchor) = self.anchor
            && index >= anchor
        {
            let head = self.head_len();
            return self
                .rows
                .range(head..)
                .position(|r| *r == Row::Turn)
                .map(|k| head + k);
        }
        self.rows
            .partition_point(|r| r.message().is_some_and(|m| m <= index))
            .checked_sub(1)
    }
}

/// How the rows before the tail changed, at each end.
struct Ends {
    removed: usize,
    added: usize,
    replaced: bool,
    removed_back: usize,
    added_back: usize,
}

#[cfg(test)]
#[path = "shape_tests.rs"]
mod tests;
