//! How a user's message is read (`Document::lines`): the same parser and the same options as a
//! reply, except where a reply's reading would show something other than what was typed and
//! sent, as the composer showed it while it was typed. A line break typed inside a paragraph
//! stays a line break, with the spaces that begin the next line (a pasted stack trace keeps its
//! indent); a backslash before a sign stays (a Windows path such as `D:\work\.git` keeps every
//! backslash); dollars are not formulas (`echo $HOME/$USER`, `sed 's/\(a\)/\1/'`); and a message
//! that would draw nothing (`---`, `#`, a link's reference alone) is drawn as written.

use pulldown_cmark::Options;

use crate::markdown::model::{Block, Inline, SpanStyle};

/// A message's parser options: a reply's, without formulas.
pub(super) fn options() -> Options {
    let mut options = super::options();
    options.remove(Options::ENABLE_MATH);
    options
}

/// Whether the text starting at `at` begins with a sign that a backslash before it escaped: an
/// odd number of backslashes right before it (`\\` is itself an escaped backslash).
pub(super) fn escaped_at(source: &str, at: usize) -> bool {
    let Some(first) = source[at..].chars().next() else {
        return false;
    };
    let slashes = source[..at]
        .bytes()
        .rev()
        .take_while(|b| *b == b'\\')
        .count();
    first.is_ascii_punctuation() && slashes % 2 == 1
}

/// The spaces and tabs that begin the line after the line break found at or after `at`.
pub(super) fn indent_after(source: &str, at: usize) -> &str {
    let rest = &source[at.min(source.len())..];
    let Some(newline) = rest.find('\n') else {
        return "";
    };
    let rest = &rest[newline + 1..];
    let len = rest.len() - rest.trim_start_matches([' ', '\t']).len();
    &rest[..len]
}

/// The message's blocks, or, when they would draw nothing, its text as written in one paragraph.
pub(super) fn or_as_written(blocks: Vec<Block>, source: &str) -> Vec<Block> {
    if shows_something(&blocks) || source.trim().is_empty() {
        return blocks;
    }
    let mut inline = Inline::default();
    inline.push(source.trim_end(), SpanStyle::default());
    // One paragraph, made once per message read.
    vec![Block::Paragraph(inline)]
}

fn shows_something(blocks: &[Block]) -> bool {
    blocks.iter().any(|block| match block {
        Block::Paragraph(inline) => !inline.text.trim().is_empty(),
        Block::Heading { content, .. } => !content.text.trim().is_empty(),
        Block::Code { code, .. } => !code.trim().is_empty(),
        Block::List { items, .. } => items.iter().any(|item| shows_something(&item.blocks)),
        Block::Quote(blocks) => shows_something(blocks),
        Block::Rule => false,
        Block::Table(_) | Block::Math { .. } | Block::Diagram { .. } | Block::Changes(_) => true,
    })
}
