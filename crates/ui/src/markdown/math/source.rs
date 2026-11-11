//! Formulas written between `\(` and `\)`, or `\[` and `\]` (as many models write them), read
//! as the `$...$` and `$$...$$` the Markdown parser knows. The text keeps its length (each mark
//! is two bytes either way), so that every offset into it still holds. Code, links and HTML are
//! left alone (found by a first reading of the Markdown, never guessed); a mark without its pair
//! stays as written, and `\[` opens a formula only at the start of a line (`array\[0\]` is text).

use std::borrow::Cow;
use std::ops::Range;

use pulldown_cmark::{Event, Options, Parser, Tag};

/// `text` with its paired `\(...\)` as `${...}$` and `\[...\]` as `$$...$$`.
pub fn dollars(text: &str) -> Cow<'_, str> {
    if !text.contains("\\(") && !text.contains("\\[") {
        return Cow::Borrowed(text);
    }
    let kept = untouchable(text);
    let bytes = text.as_bytes();
    // Where each mark to change stands, and what it becomes: a few per reply.
    let mut changes: Vec<(usize, &'static str)> = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        if let Some(r) = kept.iter().find(|r| r.contains(&i)) {
            i = r.end;
            continue;
        }
        if bytes[i] != b'\\' {
            i += 1;
            continue;
        }
        let (closer, open, close) = match bytes.get(i + 1) {
            Some(b'(') => ("\\)", "${", "}$"),
            Some(b'[') if starts_line(text, i) => ("\\]", "$$", "$$"),
            // An escape of something else: both characters passed.
            _ => {
                i += 2;
                continue;
            }
        };
        let from = i + 2;
        // Within its paragraph, and before anything left alone.
        let mut end = text[from..].find("\n\n").map_or(text.len(), |n| from + n);
        if let Some(next) = kept.iter().map(|r| r.start).filter(|s| *s >= from).min() {
            end = end.min(next);
        }
        match find_closer(&text[from..end], closer) {
            Some(at) => {
                changes.push((i, open));
                changes.push((from + at, close));
                i = from + at + 2;
            }
            None => i += 2,
        }
    }
    if changes.is_empty() {
        return Cow::Borrowed(text);
    }
    // Owned: the text with its marks changed, the same length (two ASCII bytes for two, each
    // change on a backslash, so every cut falls between characters).
    let mut out = String::with_capacity(text.len());
    let mut done = 0;
    for (at, with) in changes {
        out.push_str(&text[done..at]);
        out.push_str(with);
        done = at + 2;
    }
    out.push_str(&text[done..]);
    Cow::Owned(out)
}

/// The parts no formula is read in: code spans and blocks, links (text and address), HTML.
fn untouchable(text: &str) -> Vec<Range<usize>> {
    // A reading of the Markdown, its formulas off: the few ranges it finds, in order.
    let mut out: Vec<Range<usize>> = Parser::new_ext(text, Options::ENABLE_TABLES)
        .into_offset_iter()
        .filter_map(|(event, range)| match event {
            Event::Code(_)
            | Event::Html(_)
            | Event::InlineHtml(_)
            | Event::Start(Tag::CodeBlock(_) | Tag::Link { .. } | Tag::Image { .. }) => Some(range),
            _ => None,
        })
        .collect();
    out.sort_by_key(|r| r.start);
    out
}

/// Whether only spaces, or the marks of a quote, stand before `at` on its line.
fn starts_line(text: &str, at: usize) -> bool {
    let line = text[..at].rfind('\n').map_or(0, |n| n + 1);
    text[line..at]
        .chars()
        .all(|c| matches!(c, ' ' | '\t' | '>'))
}

/// Where `closer` (`\)` or `\]`) first stands in `text`, its backslash not itself escaped.
fn find_closer(text: &str, closer: &str) -> Option<usize> {
    let mut i = 0;
    while let Some(at) = text[i..].find(closer) {
        let start = i + at;
        let slashes = text[..start].len() - text[..start].trim_end_matches('\\').len();
        if slashes.is_multiple_of(2) {
            return Some(start);
        }
        i = start + 1;
    }
    None
}
