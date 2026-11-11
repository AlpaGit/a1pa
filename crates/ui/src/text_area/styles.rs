//! Markdown read as it is typed (the composer's), by the parser the replies are read with
//! (pulldown-cmark, the same options): strong and emphasized words, inline code and code blocks,
//! struck words, headings, quotes, list marks and links, each drawn as a reply would draw it. The
//! marks themselves stay, faint, and read as text again while the caret is in what they mark:
//! they never hide, so nothing moves when the caret comes in or goes (AGENTS.md section 3.5).
//! Read once per change of the text, kept with it; a caret that moves only sweeps again.

use std::ops::Range;

use pulldown_cmark::{CodeBlockKind, Event, HeadingLevel, Parser, Tag};

/// How a stretch of the field's text is drawn.
// Copy: a few flags, combined by value as stretches overlap.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Paint {
    pub bold: bool,
    pub italic: bool,
    pub code: bool,
    /// Inline code, on its own background as in a reply.
    pub chip: bool,
    pub strike: bool,
    /// A mark (`**`, a backtick, `#`, `>`): faint.
    pub faint: bool,
    /// A list's mark, a quote's words, a small heading: muted.
    pub muted: bool,
}

impl Paint {
    fn or(&mut self, o: Paint) {
        self.bold |= o.bold;
        self.italic |= o.italic;
        self.code |= o.code;
        self.chip |= o.chip;
        self.strike |= o.strike;
        self.faint |= o.faint;
        self.muted |= o.muted;
    }
}

const FAINT: Paint = Paint {
    bold: false,
    italic: false,
    code: false,
    chip: false,
    strike: false,
    faint: true,
    muted: false,
};

/// A mark and what it marks: the mark is faint unless the caret is in `span`.
struct Mark {
    range: Range<usize>,
    span: Range<usize>,
}

/// A text's Markdown as read, before the caret is known: kept while the text stays the same, so
/// that a caret moving reads nothing again.
pub struct Read {
    stretches: Vec<(Range<usize>, Paint)>,
    marks: Vec<Mark>,
}

impl Read {
    /// What is drawn otherwise than plain with the caret at `caret` (None: the field has no
    /// focus, every mark is faint), in order and apart.
    pub fn paint(&self, caret: Option<usize>) -> Vec<(Range<usize>, Paint)> {
        let near = |m: &&Mark| caret.is_some_and(|c| m.span.start <= c && c <= m.span.end);
        let faint = self
            .marks
            .iter()
            .filter(|m| !near(m))
            .map(|m| (&m.range, FAINT));
        sweep(self.stretches.iter().map(|(r, p)| (r, *p)).chain(faint))
    }
}

/// What a container read so far draws: its kind, its range, and the ranges of what it holds.
struct Open {
    kind: Option<Kind>,
    range: Range<usize>,
    held: Vec<Range<usize>>,
}

/// The containers drawn otherwise than plain; the others (a paragraph, a list, a table) pass
/// what they hold to the one around them.
#[derive(Clone, Copy)]
enum Kind {
    Strong,
    Emphasis,
    Strike,
    Heading(bool),
    Quote,
    Item,
    Fence,
    Indented,
    Link,
}

/// The Markdown of `text`.
pub fn read(text: &str) -> Read {
    // Owned: what the text holds, gathered once, then swept for each caret.
    let mut out = Read {
        stretches: Vec::new(),
        marks: Vec::new(),
    };
    // Owned: the containers open, a few deep.
    let mut open: Vec<Open> = Vec::new();
    for (event, range) in
        Parser::new_ext(text, crate::markdown::parse::options()).into_offset_iter()
    {
        match event {
            Event::Start(tag) => open.push(Open {
                kind: kind(&tag),
                range,
                // Owned: a container's parts, a few each.
                held: Vec::new(),
            }),
            Event::End(_) => {
                let Some(mut o) = open.pop() else { continue };
                // Part of what is around it: a container drawn otherwise as a whole, a plain one
                // (a paragraph, a list) by its parts, so that a quote's `>` on each line stays a
                // mark of the quote.
                if let Some(around) = open.last_mut() {
                    match o.kind {
                        // Copied: the range's two ends.
                        Some(_) => around.held.push(o.range.clone()),
                        None => around.held.append(&mut o.held),
                    }
                }
                close(text, o, &mut out);
            }
            Event::Code(_) => {
                // Inline code: its two runs of backticks, of one length, are its marks; what they
                // hold is drawn as code.
                let slice = &text[range.start..range.end];
                let n = slice
                    .bytes()
                    .take_while(|b| *b == b'`')
                    .count()
                    .min(slice.len() / 2);
                let inner = range.start + n..range.end - n;
                for mark in [range.start..inner.start, inner.end..range.end] {
                    out.marks.push(Mark {
                        range: mark,
                        // Copied: a range's two ends.
                        span: range.clone(),
                    });
                }
                let chip = Paint {
                    code: true,
                    chip: true,
                    ..Paint::default()
                };
                push(&mut out, inner, chip);
                if let Some(around) = open.last_mut() {
                    around.held.push(range);
                }
            }
            Event::Rule => out.marks.push(Mark {
                // Copied: a range's two ends.
                span: range.clone(),
                range: trimmed(text, range),
            }),
            _ => {
                if let Some(around) = open.last_mut() {
                    around.held.push(range);
                }
            }
        }
    }
    out
}

fn kind(tag: &Tag<'_>) -> Option<Kind> {
    Some(match tag {
        Tag::Strong => Kind::Strong,
        Tag::Emphasis => Kind::Emphasis,
        Tag::Strikethrough => Kind::Strike,
        Tag::Heading { level, .. } => Kind::Heading(*level >= HeadingLevel::H4),
        Tag::BlockQuote(_) => Kind::Quote,
        Tag::Item => Kind::Item,
        Tag::CodeBlock(CodeBlockKind::Fenced(_)) => Kind::Fence,
        Tag::CodeBlock(CodeBlockKind::Indented) => Kind::Indented,
        Tag::Link { .. } => Kind::Link,
        _ => return None,
    })
}

/// A container read to its end: what it holds drawn as it draws, its marks (what it holds not)
/// faint, a list's marks muted. A plain container hands what it holds to the one around it.
fn close(text: &str, o: Open, out: &mut Read) {
    let Some(kind) = o.kind else {
        return;
    };
    let style = match kind {
        Kind::Strong => Paint {
            bold: true,
            ..Paint::default()
        },
        Kind::Emphasis => Paint {
            italic: true,
            ..Paint::default()
        },
        Kind::Strike => Paint {
            strike: true,
            ..Paint::default()
        },
        Kind::Heading(small) => Paint {
            bold: true,
            muted: small,
            ..Paint::default()
        },
        Kind::Quote => Paint {
            muted: true,
            ..Paint::default()
        },
        Kind::Fence | Kind::Indented => Paint {
            code: true,
            ..Paint::default()
        },
        Kind::Item | Kind::Link => Paint::default(),
    };
    for held in &o.held {
        // Copied: a range's two ends.
        push(out, trimmed(text, held.clone()), style);
    }
    // What the container holds not: its marks (`**`, `# `, `> `, a fence, a list's `- `).
    let mut at = o.range.start;
    for (start, end) in o
        .held
        .iter()
        .map(|h| (h.start, h.end))
        .chain(std::iter::once((o.range.end, o.range.end)))
    {
        let mark = trimmed(text, at..start.max(at));
        at = at.max(end);
        if text[mark.start..mark.end].trim().is_empty() {
            continue;
        }
        match kind {
            Kind::Item => push(
                out,
                mark,
                Paint {
                    muted: true,
                    ..Paint::default()
                },
            ),
            // An indented block's indentation is no mark.
            Kind::Indented => {}
            _ => out.marks.push(Mark {
                range: mark,
                // Copied: a range's two ends.
                span: o.range.clone(),
            }),
        }
    }
}

/// `range` without the line ends it closes on.
fn trimmed(text: &str, range: Range<usize>) -> Range<usize> {
    let kept = text[range.start..range.end]
        .trim_end_matches(['\n', '\r'])
        .len();
    range.start..range.start + kept
}

fn push(out: &mut Read, range: Range<usize>, paint: Paint) {
    if !range.is_empty() && paint != Paint::default() {
        out.stretches.push((range, paint));
    }
}

/// The stretches flattened: what each piece of the text is drawn as, in order and apart.
fn sweep<'a>(
    stretches: impl Iterator<Item = (&'a Range<usize>, Paint)>,
) -> Vec<(Range<usize>, Paint)> {
    // Owned: the stretches in order of their starts, swept once.
    let mut by_start: Vec<(&Range<usize>, Paint)> =
        stretches.filter(|(r, _)| !r.is_empty()).collect();
    by_start.sort_by_key(|(r, _)| r.start);
    // Owned: the edges where a paint changes, sorted once.
    let mut edges: Vec<usize> = by_start
        .iter()
        .flat_map(|(r, _)| [r.start, r.end])
        .collect();
    edges.sort_unstable();
    edges.dedup();
    // Owned: the result, one stretch per change at most.
    let mut out: Vec<(Range<usize>, Paint)> = Vec::with_capacity(edges.len());
    // Owned: the stretches over the current piece, a few at once.
    let mut active: Vec<(&Range<usize>, Paint)> = Vec::new();
    let mut next = 0;
    for w in edges.windows(2) {
        let (a, b) = (w[0], w[1]);
        while next < by_start.len() && by_start[next].0.start <= a {
            active.push(by_start[next]);
            next += 1;
        }
        active.retain(|(r, _)| r.end > a);
        if active.is_empty() {
            continue;
        }
        let mut paint = Paint::default();
        for (_, p) in &active {
            paint.or(*p);
        }
        match out.last_mut() {
            Some((r, p)) if r.end == a && *p == paint => r.end = b,
            _ => out.push((a..b, paint)),
        }
    }
    out
}

/// A text's Markdown as read, and as drawn for a caret: read again only when the text changes.
#[derive(Default)]
pub struct Cache {
    /// The text the reading belongs to (compared at each frame, a few microseconds for a long
    /// draft; copied once per change).
    text: String,
    read: Option<Read>,
    caret: Option<Option<usize>>,
    paints: Vec<(Range<usize>, Paint)>,
}

impl Cache {
    /// The Markdown of `text` as drawn with the caret at `caret`.
    pub fn paints_mut(&mut self, text: &str, caret: Option<usize>) -> &mut [(Range<usize>, Paint)] {
        if self.read.is_none() || self.text != text {
            self.text.clear();
            self.text.push_str(text);
            self.read = Some(read(text));
            self.caret = None;
        }
        if self.caret != Some(caret)
            && let Some(read) = &self.read
        {
            self.paints = read.paint(caret);
            self.caret = Some(caret);
        }
        &mut self.paints
    }
}

#[cfg(test)]
mod tests;
