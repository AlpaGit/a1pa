//! What the user types: a text of several lines, a cursor, and the edits a terminal's keys make.
//! Lines wrap on words at the composer's width; up and down move by the lines as shown.

use unicode_segmentation::UnicodeSegmentation;

use crate::wrap::width;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Composer {
    pub text: String,
    /// A byte offset in `text`, on a grapheme boundary.
    pub cursor: usize,
    /// The column up and down aim for, kept while they repeat.
    goal: Option<usize>,
    /// The text as it was when the current run of deletions began (none since the last text
    /// typed or set): what a run that empties the field took away, for the history.
    run: Option<String>,
}

impl Composer {
    pub fn with(text: &str) -> Composer {
        Composer {
            text: text.to_string(),
            cursor: text.len(),
            goal: None,
            run: None,
        }
    }

    /// A deletion begins: the text before it is kept if no run of deletions was going on.
    fn deleting(&mut self) {
        if self.run.is_none() && !self.text.is_empty() {
            // Copied: the text as it was, once per run of deletions (not per key).
            self.run = Some(self.text.clone());
        }
    }

    /// After a deletion: the text the run of deletions took when it emptied the field (the
    /// history keeps it), else None.
    pub fn emptied(&mut self) -> Option<String> {
        match self.is_empty() {
            true => self.run.take(),
            false => None,
        }
    }

    /// Its text replaced (a draft taken in from another front end), the cursor at its end.
    pub fn replace(&mut self, text: &str) {
        *self = Composer::with(text);
    }

    pub fn is_empty(&self) -> bool {
        self.text.trim().is_empty()
    }

    /// The text, taken out: the composer is empty after.
    pub fn take(&mut self) -> String {
        self.cursor = 0;
        self.goal = None;
        self.run = None;
        std::mem::take(&mut self.text)
    }

    /// `text` put back before what the composer holds (a message that could not go).
    pub fn put_back(&mut self, text: &str) {
        if self.is_empty() {
            *self = Composer::with(text);
        } else {
            self.run = None;
            self.text = format!("{text}\n\n{}", self.text);
            self.cursor += text.len() + 2;
        }
    }

    /// Bytes `range` of the text replaced with `s` (a word the field offered to complete), the
    /// cursor after it.
    pub fn replace_range(&mut self, range: std::ops::Range<usize>, s: &str) {
        self.run = None;
        let start = range.start;
        self.text.replace_range(range, s);
        self.cursor = start + s.len();
        self.goal = None;
    }

    pub fn insert(&mut self, s: &str) {
        self.run = None;
        let s = s.replace("\r\n", "\n").replace('\r', "\n");
        self.text.insert_str(self.cursor, &s);
        self.cursor += s.len();
        self.goal = None;
    }

    pub fn backspace(&mut self) {
        self.deleting();
        if let Some(prev) = self.prev(self.cursor) {
            self.text.replace_range(prev..self.cursor, "");
            self.cursor = prev;
        }
        self.goal = None;
    }

    pub fn delete(&mut self) {
        self.deleting();
        if let Some(next) = self.next(self.cursor) {
            self.text.replace_range(self.cursor..next, "");
        }
        self.goal = None;
    }

    /// Deletes the word before the cursor, and the spaces after it.
    pub fn delete_word(&mut self) {
        self.deleting();
        let start = self.word_start(self.cursor);
        self.text.replace_range(start..self.cursor, "");
        self.cursor = start;
        self.goal = None;
    }

    /// Deletes from the start of the line to the cursor.
    pub fn delete_to_line_start(&mut self) {
        self.deleting();
        let start = self.text[..self.cursor].rfind('\n').map_or(0, |k| k + 1);
        let start = if start == self.cursor && start > 0 {
            start - 1
        } else {
            start
        };
        self.text.replace_range(start..self.cursor, "");
        self.cursor = start;
        self.goal = None;
    }

    pub fn left(&mut self) {
        if let Some(p) = self.prev(self.cursor) {
            self.cursor = p;
        }
        self.goal = None;
    }

    pub fn right(&mut self) {
        if let Some(n) = self.next(self.cursor) {
            self.cursor = n;
        }
        self.goal = None;
    }

    pub fn word_left(&mut self) {
        self.cursor = self.word_start(self.cursor);
        self.goal = None;
    }

    pub fn word_right(&mut self) {
        let rest = &self.text[self.cursor..];
        let skip_space = rest.len() - rest.trim_start().len();
        let after = &rest[skip_space..];
        let word = after.find(char::is_whitespace).unwrap_or(after.len());
        self.cursor += skip_space + word;
        self.goal = None;
    }

    pub fn home(&mut self) {
        self.cursor = self.text[..self.cursor].rfind('\n').map_or(0, |k| k + 1);
        self.goal = None;
    }

    pub fn end(&mut self) {
        self.cursor += self.text[self.cursor..]
            .find('\n')
            .unwrap_or(self.text.len() - self.cursor);
        self.goal = None;
    }

    /// One line up, as lines show at `width`; false on the first line.
    pub fn up(&mut self, width: usize) -> bool {
        self.vertical(width, -1)
    }

    /// One line down; false on the last line.
    pub fn down(&mut self, width: usize) -> bool {
        self.vertical(width, 1)
    }

    fn vertical(&mut self, w: usize, by: isize) -> bool {
        let rows = self.rows(w);
        let (row, col) = self.cursor_at(&rows);
        let target = row as isize + by;
        if target < 0 || target as usize >= rows.len() {
            return false;
        }
        let goal = *self.goal.get_or_insert(col);
        let (start, end) = rows[target as usize];
        let mut at = start;
        let mut cells = 0;
        for (k, g) in self.text[start..end].grapheme_indices(true) {
            let gw = width(g);
            if cells + gw > goal {
                break;
            }
            cells += gw;
            at = start + k + g.len();
        }
        self.cursor = at;
        true
    }

    /// The lines as shown at `w` cells: byte ranges of `text`, without their `\n`. Lines break
    /// after a space when they can, else where they are full.
    pub fn rows(&self, w: usize) -> Vec<(usize, usize)> {
        let w = w.max(1);
        let mut rows = Vec::new();
        let mut line_start = 0;
        for line in self.text.split('\n') {
            let mut start = line_start;
            let mut cells = 0;
            // The last place this row may break: after a space.
            let mut cut: Option<usize> = None;
            for (k, g) in line.grapheme_indices(true) {
                let at = line_start + k;
                let gw = width(g);
                if cells + gw > w && at > start {
                    let end = match cut {
                        Some(c) if c > start => c,
                        _ => at,
                    };
                    rows.push((start, end));
                    cells = width(&self.text[end..at]);
                    start = end;
                    cut = None;
                }
                cells += gw;
                if g == " " {
                    cut = Some(at + 1);
                }
            }
            rows.push((start, line_start + line.len()));
            line_start += line.len() + 1;
        }
        rows
    }

    /// The cursor's line and column among `rows`.
    pub fn cursor_at(&self, rows: &[(usize, usize)]) -> (usize, usize) {
        let row = rows
            .iter()
            .rposition(|&(s, _)| s <= self.cursor)
            .unwrap_or(0);
        let (start, _) = rows[row];
        (row, width(&self.text[start..self.cursor]))
    }

    fn prev(&self, at: usize) -> Option<usize> {
        self.text[..at]
            .grapheme_indices(true)
            .next_back()
            .map(|(k, _)| k)
    }

    fn next(&self, at: usize) -> Option<usize> {
        self.text[at..].graphemes(true).next().map(|g| at + g.len())
    }

    fn word_start(&self, at: usize) -> usize {
        let before = &self.text[..at];
        let trimmed = before.trim_end();
        trimmed.rfind(char::is_whitespace).map_or(0, |k| {
            k + trimmed[k..].chars().next().map_or(1, char::len_utf8)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edits_by_grapheme_and_word() {
        let mut c = Composer::default();
        c.insert("héllo wörld");
        c.backspace();
        assert_eq!(c.text, "héllo wörl");
        c.word_left();
        assert_eq!(&c.text[c.cursor..], "wörl");
        c.left();
        c.left();
        c.delete();
        assert_eq!(c.text, "héll wörl");
        c.end();
        c.delete_word();
        assert_eq!(c.text, "héll ");
        c.insert("a\r\nb");
        assert_eq!(c.text, "héll a\nb");
        c.home();
        assert_eq!(&c.text[c.cursor..], "b");
        c.delete_to_line_start();
        assert_eq!(c.text, "héll ab");
    }

    #[test]
    fn rows_wrap_on_words_and_the_cursor_follows() {
        let mut c = Composer::with("one two three\nfour");
        assert_eq!(c.rows(8), vec![(0, 8), (8, 13), (14, 18)]);
        // At the end: last row.
        assert_eq!(c.cursor_at(&c.rows(8)), (2, 4));
        assert!(c.up(8));
        assert_eq!(c.cursor_at(&c.rows(8)), (1, 4));
        assert!(c.up(8));
        assert_eq!(c.cursor_at(&c.rows(8)), (0, 4));
        assert!(!c.up(8));
        assert!(c.down(8));
        assert!(c.down(8));
        assert!(!c.down(8));
        assert_eq!(c.cursor, c.text.len());
    }

    #[test]
    fn a_word_longer_than_a_row_is_cut() {
        let c = Composer::with("abcdefghij");
        assert_eq!(c.rows(4), vec![(0, 4), (4, 8), (8, 10)]);
        assert_eq!(Composer::default().rows(4), vec![(0, 0)]);
    }

    /// A run of deletions that empties the field gives back the text it began on; typing ends
    /// the run, and a run that leaves words gives nothing.
    #[test]
    fn a_field_emptied_gives_the_text_its_deletions_began_on() {
        let mut c = Composer::with("a long draft");
        c.delete_word();
        assert_eq!(c.emptied(), None, "words left");
        c.delete_to_line_start();
        assert_eq!(c.emptied().as_deref(), Some("a long draft"));
        c.insert("new");
        c.backspace();
        c.backspace();
        c.backspace();
        assert_eq!(c.emptied().as_deref(), Some("new"));
        assert_eq!(c.emptied(), None, "once");
    }

    #[test]
    fn put_back_goes_before() {
        let mut c = Composer::with("now");
        c.put_back("before");
        assert_eq!(c.text, "before\n\nnow");
        let mut e = Composer::default();
        e.put_back("x");
        assert_eq!(e.text, "x");
    }
}
