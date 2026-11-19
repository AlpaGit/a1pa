//! The Markdown model the renderer walks: blocks, and inline text as one string with styled
//! spans. Built by `parse`, pure Rust.

use std::ops::Range;
use std::rc::Rc;
use std::sync::Arc;

use super::tint::Tints;
use super::{diagram, math};

/// The address of a command a reply writes in inline code (`/review`): a link only where the
/// reply's view knows the command (`Markdown::commands`), else code as written.
pub const COMMAND_LINK: &str = "a1pa-command:";

/// Whether inline code reads as a command at the start of a field: a `/`, a word without another
/// `/` (not a path), and words after it on the same line (a field runs one line).
pub(crate) fn command_like(code: &str) -> bool {
    let Some(rest) = code.strip_prefix('/') else {
        return false;
    };
    let word = rest.split(char::is_whitespace).next().unwrap_or("");
    !word.is_empty() && !word.contains('/') && !code.contains('\n')
}

/// The commands written in `blocks`, in reading order (their text, without the address).
pub(crate) fn commands_in(blocks: &[Block]) -> Vec<&str> {
    fn inline<'a>(i: &'a Inline, out: &mut Vec<&'a str>) {
        // Each link once, in the order its spans come.
        for (_, link) in i.link_ranges() {
            if let Some(cmd) = i.links.get(link).and_then(|u| u.strip_prefix(COMMAND_LINK)) {
                out.push(cmd);
            }
        }
    }
    fn walk<'a>(blocks: &'a [Block], out: &mut Vec<&'a str>) {
        for b in blocks {
            match b {
                Block::Paragraph(i) | Block::Heading { content: i, .. } => inline(i, out),
                Block::List { items, .. } => items.iter().for_each(|it| walk(&it.blocks, out)),
                Block::Quote(inner) => walk(inner, out),
                Block::Table(t) => t
                    .head
                    .iter()
                    .chain(t.rows.iter().flatten())
                    .for_each(|i| inline(i, out)),
                _ => {}
            }
        }
    }
    // Allocated: a few borrowed words, once per change of the document or of the question.
    let mut out = Vec::new();
    walk(blocks, &mut out);
    out
}

#[derive(Clone, Debug, PartialEq)]
pub enum Block {
    Paragraph(Inline),
    Heading {
        level: u8,
        content: Inline,
    },
    Code {
        lang: Option<String>,
        code: String,
        /// Its fence is closed: it is written whole (colored only then, `tint`).
        closed: bool,
    },
    List {
        start: Option<u64>,
        items: Vec<ListItem>,
    },
    Quote(Vec<Block>),
    Rule,
    Table(Table),
    /// A formula on its own lines (`$$...$$`), read (`math::parse`), and its TeX (copied as
    /// written); one that could not be read is a code block.
    Math {
        nodes: Rc<[math::Node]>,
        tex: String,
    },
    /// A Mermaid flowchart, read (`diagram::parse`), and its source (copied as written); one
    /// still being written, or that could not be read, is a code block.
    Diagram {
        chart: Rc<diagram::Flowchart>,
        source: String,
    },
    /// A file's changed lines (`Document::changes`): code, each line's sign beside it. Only the
    /// code is selected and copied.
    Changes(Changes),
}

/// A file's changed lines. `code` holds them one under the other, without their signs; `signs`
/// holds the sign of each, as many lines. Each is colored line by line (`tints`, `sign_tints`:
/// a line added or removed, a line kept takes none). Cloned with its block: four handles, no
/// text copied (`Arc`, the handle GPUI's text and the colors take as they are).
#[derive(Clone, Debug, PartialEq)]
pub struct Changes {
    pub code: Arc<str>,
    pub signs: Arc<str>,
    pub tints: Tints,
    pub sign_tints: Tints,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ListItem {
    /// `Some(done)` for a task list item.
    pub task: Option<bool>,
    pub blocks: Vec<Block>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Align {
    #[default]
    Left,
    Center,
    Right,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Table {
    pub aligns: Vec<Align>,
    pub head: Vec<Inline>,
    pub rows: Vec<Vec<Inline>>,
}

/// Styled text: `spans` cover `text` contiguously, in order.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Inline {
    pub text: String,
    pub spans: Vec<Span>,
    /// Link destinations, referenced by [`SpanStyle::link`].
    pub links: Vec<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Span {
    pub range: Range<usize>,
    pub style: SpanStyle,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SpanStyle {
    pub strong: bool,
    pub emphasis: bool,
    pub strike: bool,
    pub code: bool,
    pub link: Option<usize>,
    /// A formula written in a line of text (`$x^2$`, `math::plain`).
    pub math: bool,
}

/// Pads inline code inside its background, without a real space that would wrap or be copied.
pub const CODE_PAD: &str = "\u{202F}";

impl Inline {
    pub(crate) fn push(&mut self, text: &str, style: SpanStyle) {
        if text.is_empty() {
            return;
        }
        let start = self.text.len();
        self.text.push_str(text);
        let end = self.text.len();
        match self.spans.last_mut() {
            Some(last) if last.style == style => last.range.end = end,
            _ => self.spans.push(Span {
                range: start..end,
                style,
            }),
        }
    }

    /// Plain text with bare `http(s)://` URLs turned into links.
    pub(crate) fn push_linkified(&mut self, text: &str, style: SpanStyle) {
        let mut rest = text;
        while let Some((before, url, after)) = find_url(rest) {
            self.push(before, style);
            self.links.push(url.to_owned());
            let link = Some(self.links.len() - 1);
            self.push(url, SpanStyle { link, ..style });
            rest = after;
        }
        self.push(rest, style);
    }

    /// Clickable ranges and the index of their destination in `links`.
    pub fn link_ranges(&self) -> Vec<(Range<usize>, usize)> {
        let mut out: Vec<(Range<usize>, usize)> = Vec::new();
        for span in &self.spans {
            let Some(link) = span.style.link else {
                continue;
            };
            match out.last_mut() {
                Some((range, last)) if *last == link && range.end == span.range.start => {
                    range.end = span.range.end;
                }
                _ => out.push((span.range.clone(), link)),
            }
        }
        out
    }

    pub fn is_empty(&self) -> bool {
        self.text.is_empty()
    }
}

/// Splits `text` around its first bare URL: (before, url, after).
pub(crate) fn find_url(text: &str) -> Option<(&str, &str, &str)> {
    let mut from = 0;
    loop {
        let (start, scheme_len) = ["https://", "http://"]
            .iter()
            .filter_map(|scheme| {
                text[from..]
                    .find(scheme)
                    .map(|ix| (from + ix, scheme.len()))
            })
            .min_by_key(|(ix, _)| *ix)?;
        let tail = &text[start..];
        let mut end = tail
            .find(|c: char| c.is_whitespace() || matches!(c, '<' | '>' | '"' | '`'))
            .unwrap_or(tail.len());
        // Trailing punctuation belongs to the sentence; a closing parenthesis belongs to the URL
        // only when the URL opened one.
        while let Some(last) = tail[..end].chars().next_back() {
            let url = &tail[..end];
            let unbalanced = last == ')' && url.matches('(').count() < url.matches(')').count();
            if unbalanced || matches!(last, '.' | ',' | ';' | ':' | '!' | '?' | '\'' | ']' | '}') {
                end -= last.len_utf8();
            } else {
                break;
            }
        }
        if end > scheme_len {
            return Some((&text[..start], &tail[..end], &tail[end..]));
        }
        // A scheme with no address: keep looking after it.
        from = start + scheme_len;
    }
}
