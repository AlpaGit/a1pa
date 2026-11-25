//! Geometry of a laid-out `TextArea`: logical lines soft-wrapped into visual rows, and the mapping
//! between text offsets and positions. Positions are in content space: x from the left edge,
//! y from the top of the first row (before scrolling).

use std::ops::Range;

use gpui::{Bounds, Pixels, Point, WrappedLine, point, px, size};

/// One visual row: a slice of a logical line between two soft wraps.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Row {
    /// Index of the logical line.
    pub line: usize,
    /// Absolute byte range of the row in the text. Rows of a line are contiguous: a soft wrap
    /// boundary is both the end of one row and the start of the next.
    pub range: Range<usize>,
    /// Whether this row ends its logical line (so its end offset belongs to it).
    pub last_in_line: bool,
}

/// Builds the rows of the text from, for each logical line, its absolute start, its length and
/// the line-relative offsets where it wraps.
pub(crate) fn build_rows(lines: &[(usize, usize, Vec<usize>)]) -> Vec<Row> {
    let mut rows = Vec::new();
    for (line, (start, len, wraps)) in lines.iter().enumerate() {
        let mut row_start = 0;
        for &wrap in wraps.iter().filter(|&&w| w > 0 && w < *len) {
            rows.push(Row {
                line,
                range: start + row_start..start + wrap,
                last_in_line: false,
            });
            row_start = wrap;
        }
        rows.push(Row {
            line,
            range: start + row_start..start + len,
            last_in_line: true,
        });
    }
    rows
}

/// The row that shows the caret at `offset`. At a soft wrap the caret goes to the start of the
/// next row, like every text editor.
pub(crate) fn row_for_offset(rows: &[Row], offset: usize) -> usize {
    rows.iter()
        .position(|row| {
            row.range.contains(&offset) || (row.last_in_line && offset == row.range.end)
        })
        .unwrap_or_else(|| rows.len().saturating_sub(1))
}

/// Where a move of `by` rows from row `row` of `rows` lands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Landing {
    Row(usize),
    /// Past the first row: the start of the text.
    Start,
    /// Past the last row: the end of the text.
    End,
}

pub(crate) fn land(row: usize, by: isize, rows: usize) -> Landing {
    match row.checked_add_signed(by) {
        None => Landing::Start,
        Some(to) if to >= rows => Landing::End,
        Some(to) => Landing::Row(to),
    }
}

/// How many rows Page Up or Page Down moves in a field `viewport` tall showing `content`: the
/// rows it shows whole, one at least. None when the text fits: the key then pages what holds
/// the field.
pub(crate) fn page_rows(content: Pixels, viewport: Pixels, line_height: Pixels) -> Option<isize> {
    if content <= viewport || line_height <= px(0.) {
        return None;
    }
    // A float's cast saturates: a field shows a few dozen rows.
    Some(((viewport / line_height).floor() as isize).max(1))
}

/// The text of a `TextArea`, shaped at a given width.
pub(crate) struct TextLayout {
    pub lines: Vec<WrappedLine>,
    /// Absolute offset of each logical line.
    pub line_starts: Vec<usize>,
    pub rows: Vec<Row>,
    pub line_height: Pixels,
    /// True when the lines show the placeholder: every offset is then 0.
    pub placeholder: bool,
}

impl TextLayout {
    pub fn new(lines: Vec<WrappedLine>, line_height: Pixels, placeholder: bool) -> Self {
        let mut line_starts = Vec::with_capacity(lines.len());
        let mut described = Vec::with_capacity(lines.len());
        let mut start = 0;
        for line in &lines {
            line_starts.push(start);
            let wraps = line
                .wrap_boundaries()
                .iter()
                .map(|boundary| line.runs()[boundary.run_ix].glyphs[boundary.glyph_ix].index)
                .collect();
            described.push((start, line.len(), wraps));
            start += line.len() + 1;
        }
        let rows = build_rows(&described);
        Self {
            lines,
            line_starts,
            rows,
            line_height,
            placeholder,
        }
    }

    pub fn content_height(&self) -> Pixels {
        self.line_height * self.rows.len().max(1) as f32
    }

    /// Horizontal position of `offset` within its row.
    fn x_in_row(&self, row: &Row, offset: usize) -> Pixels {
        let line = &self.lines[row.line];
        let line_start = self.line_starts[row.line];
        let layout = &line.unwrapped_layout;
        layout.x_for_index(offset - line_start) - layout.x_for_index(row.range.start - line_start)
    }

    /// Top-left corner of the caret at `offset`.
    pub fn caret_position(&self, offset: usize) -> Point<Pixels> {
        if self.placeholder || self.rows.is_empty() {
            return point(px(0.), px(0.));
        }
        let ix = row_for_offset(&self.rows, offset);
        let row = &self.rows[ix];
        let offset = offset.clamp(row.range.start, row.range.end);
        point(self.x_in_row(row, offset), self.line_height * ix as f32)
    }

    /// Offset at `position`. `closest` picks the nearest caret position (clicks); otherwise the
    /// character under the point (double-click on a word).
    pub fn offset_for_position(&self, position: Point<Pixels>, closest: bool) -> usize {
        if self.placeholder || self.rows.is_empty() {
            return 0;
        }
        let ix = if position.y < px(0.) {
            0
        } else {
            ((position.y / self.line_height) as usize).min(self.rows.len() - 1)
        };
        self.offset_in_row(ix, position.x, closest)
    }

    /// Offset at horizontal position `x` within row `ix`, kept inside the row so the caret does
    /// not jump to the next one.
    pub fn offset_in_row(&self, ix: usize, x: Pixels, closest: bool) -> usize {
        let row = &self.rows[ix];
        let line = &self.lines[row.line];
        let line_start = self.line_starts[row.line];
        let layout = &line.unwrapped_layout;
        let row_x = layout.x_for_index(row.range.start - line_start);
        let target = row_x + x.max(px(0.));
        let local = if closest {
            layout.closest_index_for_x(target)
        } else {
            layout.index_for_x(target).unwrap_or(line.len())
        };
        let mut offset = (line_start + local).clamp(row.range.start, row.range.end);
        if offset == row.range.end && !row.last_in_line && offset > row.range.start {
            // The end of a wrapped row is drawn at the start of the next one; stay on this row.
            let text = &line.text[..offset - line_start];
            offset -= text.chars().next_back().map_or(0, char::len_utf8);
        }
        offset
    }

    /// Highlight rectangles of `range`, one per row it touches.
    pub fn selection_bounds(&self, range: Range<usize>) -> Vec<Bounds<Pixels>> {
        if self.placeholder || range.is_empty() {
            return Vec::new();
        }
        // A selected line break shows as a sliver past the end of its line.
        let newline = self.line_height / 4.;
        let mut out = Vec::new();
        for (ix, row) in self.rows.iter().enumerate() {
            let start = range.start.max(row.range.start);
            let end = range.end.min(row.range.end);
            let crosses_break = row.last_in_line && range.end > row.range.end;
            if start > end || (start == end && !crosses_break) {
                continue;
            }
            if range.start > row.range.end || (range.start == row.range.end && !row.last_in_line) {
                continue;
            }
            let x0 = self.x_in_row(row, start);
            let mut x1 = self.x_in_row(row, end);
            if crosses_break {
                x1 += newline;
            }
            out.push(Bounds::new(
                point(x0, self.line_height * ix as f32),
                size(x1 - x0, self.line_height),
            ));
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows() -> Vec<Row> {
        // "hello wide world\nend": line 0 wraps after "hello " and "wide ".
        build_rows(&[(0, 16, vec![6, 11]), (17, 3, vec![])])
    }

    #[test]
    fn rows_follow_wraps_and_lines() {
        let rows = rows();
        let ranges: Vec<_> = rows.iter().map(|row| row.range.clone()).collect();
        assert_eq!(ranges, vec![0..6, 6..11, 11..16, 17..20]);
        assert_eq!(
            rows.iter().map(|r| r.last_in_line).collect::<Vec<_>>(),
            vec![false, false, true, true]
        );
    }

    #[test]
    fn empty_lines_still_have_a_row() {
        let rows = build_rows(&[(0, 0, vec![]), (1, 0, vec![])]);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[1].range, 1..1);
    }

    #[test]
    fn caret_at_a_soft_wrap_goes_to_the_next_row() {
        let rows = rows();
        assert_eq!(row_for_offset(&rows, 0), 0);
        assert_eq!(row_for_offset(&rows, 6), 1);
        assert_eq!(row_for_offset(&rows, 11), 2);
        assert_eq!(row_for_offset(&rows, 16), 2);
        assert_eq!(row_for_offset(&rows, 17), 3);
        assert_eq!(row_for_offset(&rows, 20), 3);
        assert_eq!(row_for_offset(&rows, 99), 3);
    }

    /// A page moves by the rows the field shows whole, and past either end of the text it lands
    /// on that end; a text that fits has no page of its own.
    #[test]
    fn a_page_moves_by_the_rows_shown() {
        let line = px(24.);
        assert_eq!(page_rows(px(240.), px(240.), line), None, "it fits");
        assert_eq!(page_rows(px(480.), px(240.), line), Some(10));
        assert_eq!(
            page_rows(px(480.), px(250.), line),
            Some(10),
            "a row cut off"
        );
        assert_eq!(page_rows(px(480.), px(12.), line), Some(1));
        assert_eq!(land(15, -10, 40), Landing::Row(5));
        assert_eq!(land(5, 10, 40), Landing::Row(15));
        assert_eq!(land(3, -10, 40), Landing::Start);
        assert_eq!(land(29, 10, 40), Landing::Row(39), "the last row");
        assert_eq!(land(30, 10, 40), Landing::End);
    }

    #[test]
    fn degenerate_wraps_are_ignored() {
        let rows = build_rows(&[(0, 4, vec![0, 4])]);
        assert_eq!(rows.len(), 1);
    }
}
