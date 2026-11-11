//! A block of code as lines: on a background of its own, or behind a quiet gutter, its language
//! over its text, its long lines going on below at the same indent (never cut off); a copy leaves
//! out its gutter and its language (`Links::leads`) and joins its long lines again (`cuts`).

use ratatui::text::{Line, Span};

use super::{Renderer, chunks, pad, prefix_width};
use crate::{theme, wrap};

impl Renderer {
    pub(super) fn code_block(&mut self, lang: &str, text: &str) {
        self.space();
        let (first, rest) = self.prefixes();
        let inner = self.width.saturating_sub(prefix_width(&rest)).max(8);
        // Each row, and whether it goes on from the one before (a long line cut), after a space
        // there or not: a copy trims each row's end (its padding), then puts that space back.
        let mut rows: Vec<(Vec<Span<'static>>, Option<bool>)> = Vec::new();
        // On a background of its own; else behind a quiet gutter, the language over its text.
        let on_background = theme::code_has_background();
        let gutter: u16 = if on_background { 1 } else { 2 };
        if !lang.is_empty() {
            let label = if on_background {
                format!(" {lang}")
            } else {
                format!("  {lang}")
            };
            rows.push((pad(&label, inner, theme::code_label()), None));
        }
        let labeled = !lang.is_empty();
        let text = text.strip_suffix('\n').unwrap_or(text);
        for line in text.split('\n') {
            let line = line.replace('\t', "    ");
            let line = line.trim_end_matches('\r');
            // Long lines go on below, at the same indent: code is never cut off.
            let mut before: Option<bool> = None;
            for chunk in chunks(line, inner.saturating_sub(2).max(1)) {
                let goes_on = before;
                before = Some(chunk.ends_with(' '));
                let row = if on_background {
                    pad(&format!(" {chunk}"), inner, theme::code())
                } else {
                    vec![
                        Span::styled("│ ", theme::edge()),
                        Span::styled(chunk, theme::code()),
                    ]
                };
                rows.push((row, goes_on));
            }
        }
        for (k, (row, goes_on)) in rows.into_iter().enumerate() {
            let prefix = if k == 0 { &first } else { &rest };
            // A copy leaves out the gutter, and the language's row whole.
            let lead = if labeled && k == 0 {
                u16::MAX
            } else {
                u16::try_from(prefix_width(prefix)).unwrap_or(u16::MAX) + gutter
            };
            let at = self.out.len();
            self.found.leads.push((at, lead));
            if let Some(space) = goes_on.filter(|_| at > 0) {
                self.found.cuts.push(wrap::Cut {
                    line: at - 1,
                    space,
                });
            }
            // Copied: the prefix starts each of the block's rows.
            let mut spans = prefix.clone();
            spans.extend(row);
            self.out.push(Line::from(spans));
        }
        self.blank = true;
    }
}
