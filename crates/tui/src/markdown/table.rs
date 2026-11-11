//! Tables: in columns when they fit, else each row as a record, its cells named by the
//! header's.

use ratatui::text::{Line, Span};

use super::links::SEP;
use super::{Renderer, Table, prefix_width};
use crate::theme;
use crate::wrap::{self, width};

/// What starts a record's lines after its first, under its cell's name.
const RECORD_INDENT: &str = "  ";

impl Renderer {
    pub(super) fn render_table(&mut self, t: Table) {
        self.space();
        let (first, rest) = self.prefixes();
        let room = self.width.saturating_sub(prefix_width(&rest));
        let cols = t.rows.iter().map(Vec::len).max().unwrap_or(0);
        let cell_w = |c: &[Span<'_>]| c.iter().map(|s| width(&s.content)).sum::<usize>();
        let mut widths = vec![0usize; cols];
        for row in &t.rows {
            for (k, cell) in row.iter().enumerate() {
                widths[k] = widths[k].max(cell_w(cell));
            }
        }
        let total = widths.iter().sum::<usize>() + 3 * cols.saturating_sub(1);
        let mut lines: Vec<Line<'static>> = Vec::new();
        // For a copy: the lines of decoration only (the rule under the header), and where each
        // row in columns has its separators, as lines of `lines`.
        let mut rules: Vec<usize> = Vec::new();
        let mut seps: Vec<(usize, Vec<u16>)> = Vec::new();
        // Owned for the lines' links, filled while the lines are made (their places are known
        // only then): the lines cut for the width, which a copy joins again, and a record's lines
        // after its first, which start with its two cells of indent, in order; as lines of
        // `lines`.
        let mut cuts: Vec<wrap::Cut> = Vec::new();
        let mut indented: Vec<usize> = Vec::new();
        // Every table has its header (the parser's `TableHead`): a table too wide for columns
        // shows each row as a record, its cells named by the header's.
        let records = total > room && t.head > 0;
        if records {
            // Allocated: the header's names, read once for every record.
            let head: Vec<String> = t.rows[t.head - 1]
                .iter()
                .map(|c| c.iter().map(|s| s.content.as_ref()).collect())
                .collect();
            for (r, row) in t.rows.iter().enumerate().skip(t.head) {
                if r > t.head {
                    lines.push(Line::default());
                }
                for (k, cell) in row.iter().enumerate() {
                    // Allocated: the cell's spans after its name, copied out of the row the table
                    // keeps (the lines own theirs).
                    let mut spans = Vec::new();
                    if let Some(name) = head.get(k).filter(|n| !n.trim().is_empty()) {
                        spans.push(Span::styled(format!("{name}: "), theme::faint()));
                    }
                    spans.extend(cell.iter().cloned());
                    let wrapped = wrap::wrap_tagged(
                        spans.iter().map(|s| (s, None)),
                        room,
                        &[],
                        &[Span::raw(RECORD_INDENT)],
                    );
                    let base = lines.len();
                    cuts.extend(wrapped.cuts.into_iter().map(|c| wrap::Cut {
                        line: c.line + base,
                        ..c
                    }));
                    indented.extend(base + 1..base + wrapped.lines.len());
                    lines.extend(wrapped.lines);
                }
            }
        }
        // Else in columns.
        for (r, row) in t.rows.iter().enumerate().filter(|_| !records) {
            let head = r < t.head;
            let restyle = |s: &Span<'static>| {
                if head {
                    s.clone().patch_style(theme::strong())
                } else {
                    s.clone()
                }
            };
            let mut spans = Vec::new();
            // Owned: where this row's separators are, a few cells.
            let mut at = Vec::with_capacity(cols.saturating_sub(1));
            let mut x = 0usize;
            for (k, w) in widths.iter().enumerate() {
                if k > 0 {
                    at.push(u16::try_from(x).unwrap_or(u16::MAX));
                    spans.push(Span::styled(" │ ", theme::faint()));
                    x += usize::from(SEP);
                }
                x += w;
                let cell = row.get(k).map(Vec::as_slice).unwrap_or(&[]);
                spans.extend(cell.iter().map(restyle));
                let fill = w - cell_w(cell);
                if fill > 0 && k + 1 < cols {
                    spans.push(Span::raw(" ".repeat(fill)));
                }
            }
            seps.push((lines.len(), at));
            lines.push(Line::from(spans));
            if head && r + 1 == t.head {
                let rule: Vec<String> = widths.iter().map(|w| "─".repeat(*w)).collect();
                rules.push(lines.len());
                lines.push(Line::from(Span::styled(rule.join("─┼─"), theme::faint())));
            }
        }
        let at = self.out.len();
        let lead = |k: usize| u16::try_from(prefix_width(if k == 0 { &first } else { &rest }));
        // Where each row's separators are: owned by the links of the lines, moved there.
        for (k, mut row) in seps {
            let lead = lead(k).unwrap_or(u16::MAX - 1);
            for s in &mut row {
                *s = s.saturating_add(lead);
            }
            self.found.tabs.push((at + k, row));
        }
        // Owned: a lead a row at most, then moved into the links.
        let mut leads: Vec<(usize, u16)> = Vec::with_capacity(lines.len());
        for k in &rules {
            leads.push((at + k, u16::MAX));
        }
        // The other rows: their prefix (a quote's bars, a list's indent), as a code block's, and a
        // record's indent after its first line.
        let indent = u16::try_from(width(RECORD_INDENT)).unwrap_or(0);
        for k in 0..lines.len() {
            let mut prefix = lead(k).unwrap_or(u16::MAX - 1);
            if indented.binary_search(&k).is_ok() {
                prefix = prefix.saturating_add(indent);
            }
            if prefix > 0 && !rules.contains(&k) {
                leads.push((at + k, prefix));
            }
        }
        self.found.leads.extend(leads);
        self.found.cuts.extend(cuts.into_iter().map(|c| wrap::Cut {
            line: c.line + at,
            ..c
        }));
        for (k, line) in lines.into_iter().enumerate() {
            let mut spans = if k == 0 { first.clone() } else { rest.clone() };
            spans.extend(line.spans);
            self.out.push(Line::from(spans));
        }
        self.blank = true;
    }
}
