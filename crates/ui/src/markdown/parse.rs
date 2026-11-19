//! CommonMark (plus tables, strikethrough and task lists) parsed into the [`super::model`] the
//! renderer walks. Pure Rust, tested.
//!
//! Streaming: when text is only appended, the blocks that more text can no longer change are
//! kept and [`Document::reparse_tail`] re-parses the rest, usually just the last block. A test
//! checks that streaming a document character by character always equals a full parse. (One known
//! exception, a link reference defined after its use, is rare in model output and only affects
//! that link.)

use pulldown_cmark::{Event, Options, Parser, TagEnd};

mod build;
mod changes;
mod figures;
mod message;

use build::{Builder, Container};

use super::model::{Block, Inline, SpanStyle};

/// A parsed document, with the source offset of each top-level block for incremental updates.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Document {
    pub blocks: Vec<Block>,
    starts: Vec<usize>,
    reading: Reading,
}

/// How a document's source is read. A tag: copied as one.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Reading {
    /// A reply's Markdown.
    #[default]
    Reply,
    /// A user's message (`lines`): a line break inside a paragraph is kept as one, not read as a
    /// space.
    Lines,
    /// Words as written, no Markdown read in them (`plain`).
    Plain,
    /// A file's changed lines (`changes`).
    Changes,
}

impl Document {
    pub fn parse(source: &str) -> Self {
        let (blocks, starts) = parse_from(source, 0, false);
        Self {
            blocks,
            starts,
            reading: Reading::Reply,
        }
    }

    /// A user's message: read as a reply is, with the same parser and options, except where
    /// that would show something else than what was typed (`message`: line breaks and the indent
    /// after them, backslashes, dollars, a message that would draw nothing).
    pub fn lines(source: &str) -> Self {
        let (blocks, starts) = parse_from(source, 0, true);
        Self {
            blocks: message::or_as_written(blocks, source),
            starts,
            reading: Reading::Lines,
        }
    }

    /// Words shown as they are written, in one paragraph, its line breaks kept: no Markdown read
    /// in them (a decision the agent asks, as its card always showed it).
    pub fn plain(source: &str) -> Self {
        let text = source.trim_end();
        let mut inline = Inline::default();
        inline.push(text, SpanStyle::default());
        Self {
            // One paragraph, made once per text read; none for no words.
            blocks: match text.is_empty() {
                true => Vec::new(),
                false => vec![Block::Paragraph(inline)],
            },
            starts: vec![0],
            reading: Reading::Plain,
        }
    }

    /// A file's changed lines, one per line of `source`, the first character of each its sign
    /// (`+` added, `-` removed, anything else kept): drawn as code, the signs beside it. Nothing
    /// else is read in them.
    pub fn changes(source: &str) -> Self {
        Self {
            blocks: changes::read(source),
            // One block at most, read whole each time: its start, made once per text read.
            starts: vec![0],
            reading: Reading::Changes,
        }
    }

    /// Whether this is a user's message (`lines`).
    pub fn is_message(&self) -> bool {
        self.reading == Reading::Lines
    }

    /// Reads another text in place of this one, the same way (a reply's, a message's, as
    /// written, or a file's changed lines).
    pub fn reparse(&mut self, source: &str) {
        *self = match self.reading {
            Reading::Reply => Self::parse(source),
            Reading::Lines => Self::lines(source),
            Reading::Plain => Self::plain(source),
            Reading::Changes => Self::changes(source),
        };
    }

    /// Updates the document after `source` grew at its end: settled blocks are kept, the rest is
    /// parsed again. `source` must start with the text parsed before.
    pub fn reparse_tail(&mut self, source: &str) {
        // A message, words as written or changed lines are never streamed: read whole, which
        // keeps their rules whole.
        if self.reading != Reading::Reply {
            return self.reparse(source);
        }
        let first = self.first_unsettled(source);
        let from = self
            .starts
            .get(first)
            .map_or(0, |&start| line_start(source, start.min(source.len())));
        self.blocks.truncate(first);
        self.starts.truncate(first);
        let (blocks, starts) = parse_from(&source[from..], from, false);
        self.blocks.extend(blocks);
        self.starts.extend(starts);
    }

    /// Index of the first block that more text could still change. The last block always can.
    /// A block right after another one, with no blank line between, may still turn out to
    /// continue it (a line that becomes a table row, a paragraph that becomes a setext heading),
    /// and a list can take one more item even after a blank line. Anything else is settled.
    fn first_unsettled(&self, source: &str) -> usize {
        let Some(mut ix) = self.starts.len().checked_sub(1) else {
            return 0;
        };
        while ix > 0 {
            let separated = follows_blank_line(source, self.starts[ix]);
            if separated && !matches!(self.blocks[ix - 1], Block::List { .. }) {
                break;
            }
            ix -= 1;
        }
        ix
    }
}

/// The start of the line containing `offset`, so a re-parse sees the block's indentation.
fn line_start(source: &str, offset: usize) -> usize {
    let mut offset = offset.min(source.len());
    while !source.is_char_boundary(offset) {
        offset -= 1;
    }
    source[..offset].rfind('\n').map_or(0, |ix| ix + 1)
}

/// Whether the line before the one containing `offset` is blank.
fn follows_blank_line(source: &str, offset: usize) -> bool {
    let line = line_start(source, offset);
    let Some(before) = line.checked_sub(1).map(|end| &source[..end]) else {
        return true;
    };
    let previous = before.rfind('\n').map_or(0, |ix| ix + 1);
    before[previous..].trim().is_empty()
}

/// The parser's options, the same for the replies and the composer's Markdown.
pub(crate) fn options() -> Options {
    Options::ENABLE_TABLES
        | Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_TASKLISTS
        | Options::ENABLE_MATH
}

fn parse_from(source: &str, base: usize, lines: bool) -> (Vec<Block>, Vec<usize>) {
    let mut builder = Builder {
        lines,
        ..Builder::default()
    };
    let mut depth = 0usize;
    // Formulas written `\(...\)` and `\[...\]` read as `$...$` and `$$...$$`, same length; a
    // message reads no formula.
    let source = match lines {
        true => std::borrow::Cow::Borrowed(source),
        false => super::math::source::dollars(source),
    };
    let source = source.as_ref();
    let options = match lines {
        true => message::options(),
        false => options(),
    };
    for (event, range) in Parser::new_ext(source, options).into_offset_iter() {
        match &event {
            Event::Start(_) => {
                if depth == 0 {
                    builder.top_start = base + range.start;
                }
                depth += 1;
            }
            Event::End(_) => depth = depth.saturating_sub(1),
            Event::Rule if depth == 0 => builder.top_start = base + range.start,
            _ => {}
        }
        match &event {
            Event::End(TagEnd::CodeBlock) => {
                // How deep in quotes the block is: each of its lines after the first carries
                // as many marks.
                let quotes = builder
                    .stack
                    .iter()
                    .filter(|c| matches!(c, Container::Quote(_)))
                    .count();
                builder.code_closed = figures::fence_closed(&source[range.clone()], quotes);
            }
            // A closing dollar right before a digit closes a price, not a formula
            // (`($20) and ($30)`): the formula's dollars are text again.
            Event::InlineMath(_) => {
                builder.price = source[range.end..].starts_with(|c: char| c.is_ascii_digit());
            }
            // A message keeps the backslash that escaped a sign, as it was typed.
            Event::Text(_)
                if lines && builder.code.is_none() && message::escaped_at(source, range.start) =>
            {
                builder.text("\\");
            }
            _ => {}
        }
        let soft = matches!(event, Event::SoftBreak);
        builder.event(event);
        // A message keeps the spaces that begin a line it broke, outside lists and quotes (whose
        // own indent they are).
        if soft && lines && builder.stack.is_empty() {
            let indent = message::indent_after(source, range.start);
            if !indent.is_empty() {
                builder.text(indent);
            }
        }
    }
    builder.finish()
}

#[cfg(test)]
mod tests;
