//! What a reply holds besides text, as the parser meets it: formulas in a line and on their
//! own lines, and the end of a code block (a Mermaid diagram is read once it is closed).

use super::Builder;
use crate::markdown::model::{Block, CODE_PAD, Inline, SpanStyle};

impl Builder {
    /// A formula in a line: written in plain characters, in its faces (`math::plain`); one that
    /// could not be read stays as written, as code.
    pub(super) fn inline_math(&mut self, tex: &str) {
        self.after_display = false;
        let base = self.style;
        if std::mem::take(&mut self.price) {
            // Built for the text: the dollars and what they held, as written.
            let text = format!("${tex}$");
            return self.text(&text);
        }
        let Some(nodes) = crate::markdown::math::parse(tex) else {
            let style = SpanStyle { code: true, ..base };
            let inline = self.ensure_inline();
            inline.push(CODE_PAD, style);
            inline.push(tex, style);
            inline.push(CODE_PAD, style);
            return;
        };
        let inline = self.ensure_inline();
        for (text, face) in crate::markdown::math::plain::plain(&nodes) {
            let style = SpanStyle {
                math: true,
                emphasis: face.italic,
                strong: face.bold || base.strong,
                ..base
            };
            inline.push(&text, style);
        }
    }

    /// A formula on its own lines: a block of its own, between the text before it and the
    /// text after it; one that could not be read is a code block of its TeX.
    pub(super) fn display_math(&mut self, tex: &str) {
        // In a table's cell or a title, a formula on its own lines has no lines of its own: it
        // is written in the line.
        if self.table.is_some() || self.heading.is_some() {
            return self.inline_math(tex);
        }
        // The paragraph so far, its line break before the formula left out.
        if let Some(mut inline) = self.inline.take() {
            let kept = inline.text.trim_end().len();
            inline.text.truncate(kept);
            for span in &mut inline.spans {
                span.range.end = span.range.end.min(kept);
            }
            inline.spans.retain(|span| !span.range.is_empty());
            if !inline.is_empty() {
                self.push_block(Block::Paragraph(inline));
            }
        }
        let block = match crate::markdown::math::parse(tex) {
            Some(nodes) => Block::Math {
                nodes: nodes.into(),
                // Owned: the block keeps its TeX, copied as written.
                tex: tex.trim().to_owned(),
            },
            // Owned: the block keeps its TeX, shown as code.
            None => Block::Code {
                lang: Some("latex".to_owned()),
                code: tex.trim().to_owned(),
                closed: true,
            },
        };
        self.push_block(block);
        // The text after it, if any, is a paragraph of its own; in a tight list item (no
        // paragraph's tags), one the item's end gathers.
        self.inline = Some(Inline::default());
        self.implicit = !self.in_paragraph;
        self.after_display = true;
    }
}

/// A line of a block `quotes` quotes deep, the marks of its quotes off (and the space after
/// each).
fn unquoted(line: &str, quotes: usize) -> &str {
    let mut rest = line;
    for _ in 0..quotes {
        let marked = rest.trim_start_matches([' ', '\t']);
        let Some(after) = marked.strip_prefix('>') else {
            break;
        };
        rest = after.strip_prefix(' ').unwrap_or(after);
    }
    rest.trim()
}

/// Whether a fenced code block's text ends with its closing fence; in `quotes` quotes, each of
/// its lines after the first starts with their marks.
pub(super) fn fence_closed(block: &str, quotes: usize) -> bool {
    let body = block.trim_end();
    let mut lines = body.lines();
    let Some(open) = lines.next().map(str::trim) else {
        return false;
    };
    let Some(mark) = open.chars().next().filter(|c| *c == '`' || *c == '~') else {
        return false;
    };
    let run = open.len() - open.trim_start_matches(mark).len();
    let Some(last) = lines.last().map(|l| unquoted(l, quotes)) else {
        return false;
    };
    last.len() >= run && last.chars().all(|c| c == mark)
}
