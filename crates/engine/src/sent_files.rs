//! A user's message as the front ends show it: its own words, then the files a1pa wrote after
//! them when it was sent (`attach`): a text file whole, under its name and a fence; another file
//! named with where a1pa keeps it; a note for one the store had lost. The window, the terminal
//! and the phone show them as the composer shows a draft's files, never as the fences a model
//! reads.
//!
//! Read in the text alone, with no disk: the files are the pieces that end the message, each
//! after a blank line, in the very shape a1pa writes them. A text file's fence carries `MARK`
//! (`notes.md:` then ```` ```file ````), so any name is one, `Makefile` too; a message logged
//! before the mark existed has a bare fence, read as a file only under a name that reads as a
//! file's (`named_like_a_file`): a label typed before a block of the user's own (`Error:`) keeps
//! its block as words. A block typed by hand in a file's shape at the very end of a message
//! shows as a file too: its words stay one click away, and the message is copied as written.

use std::ops::Range;

use crate::files::{KEPT_AT, SHOWN};

/// What follows the opening fence of a text file a1pa joins to a message (its info string): the
/// block is a file, whatever its name. Four bytes a file, and a model reads the block as before.
pub(crate) const MARK: &str = "file";

/// The files at the end of a message, and where its own words end.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SentFiles {
    /// The message's own words are `text[..words]` (their last line ends kept as written).
    pub words: usize,
    /// In their order; never empty.
    pub files: Vec<SentFile>,
}

/// One file of a message, by byte ranges in its text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SentFile {
    pub name: Range<usize>,
    pub kind: SentKind,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SentKind {
    /// A text file: its words.
    Text(Range<usize>),
    /// Another file (a PDF, an archive): its size as written, and where a1pa keeps it, from its
    /// data folder (`files/<id>.<ext>`).
    Kept {
        size: Range<usize>,
        at: Range<usize>,
    },
    /// A file the store had lost when the message was sent.
    Lost,
}

/// The files that end `text`, if any. Each place after a blank line is tried, the first first:
/// the files start at the first one from which the rest of the text is files alone.
pub fn split(text: &str) -> Option<SentFiles> {
    let b = text.as_bytes();
    // Every place two line ends lead to (a third one starts another: `look\n`, then the blank
    // line before a file).
    let after_blank = (2..text.len()).filter(|&p| b[p - 2] == b'\n' && b[p - 1] == b'\n');
    std::iter::once(0).chain(after_blank).find_map(|at| {
        files_from(text, at).map(|files| SentFiles {
            words: at.saturating_sub(2),
            files,
        })
    })
}

/// The files from byte `at` to the end of `text`, each after a blank line; None when anything
/// else comes in between or after.
fn files_from(text: &str, mut at: usize) -> Option<Vec<SentFile>> {
    // Allocated: the message's files, a few, once per message shown.
    let mut out = Vec::new();
    loop {
        let (file, end) = piece_at(text, at)?;
        out.push(file);
        if end == text.len() {
            return Some(out);
        }
        at = end + text[end..].starts_with("\n\n").then_some(2)?;
    }
}

/// The file written at byte `at` of `text`, and where it ends.
fn piece_at(text: &str, at: usize) -> Option<(SentFile, usize)> {
    let rest = text.get(at..)?;
    if rest.starts_with('[') {
        return note_at(text, at);
    }
    let block = block_at(text, at)?;
    if !block.marked && !named_like_a_file(&text[block.name.clone()]) {
        return None;
    }
    Some((
        SentFile {
            name: block.name,
            kind: SentKind::Text(block.content),
        },
        block.end,
    ))
}

/// Whether the name of a block with a bare fence (a message logged before `MARK`) reads as a
/// file's: with an extension (`notes.md`, `My notes.txt`), a dot file (`.env`), or a piece of a
/// file by its place (`src/main.rs:12-18`). A label typed before a block (`Error`, `Voici le log `)
/// is none; nor is a file named without an extension (`Makefile`) in such a message, which then
/// shows as written: the price of telling them apart without reading the disk.
fn named_like_a_file(name: &str) -> bool {
    let digits = |n: &str| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit());
    // A piece of a file: its place, then its lines.
    let place = match name.rsplit_once(':') {
        Some((place, lines)) if lines.split('-').all(digits) => place,
        _ => name,
    };
    if place.is_empty() || place.ends_with(char::is_whitespace) {
        return false;
    }
    let last = place.rsplit(['/', '\\']).next().unwrap_or(place);
    last.rsplit_once('.').is_some_and(|(stem, ext)| {
        (1..=16).contains(&ext.len())
            && ext.bytes().all(|b| b.is_ascii_alphanumeric())
            && (!stem.is_empty() || !last.contains(char::is_whitespace))
    })
}

/// A note `attach` writes for a file it does not put in the text: `[file <name>, <size>, kept
/// at files/<id>]` or `[<name> could not be read]`, alone on its line.
fn note_at(text: &str, at: usize) -> Option<(SentFile, usize)> {
    let end = text[at..].find('\n').map_or(text.len(), |n| at + n);
    let inner = text[at..end].strip_prefix('[')?.strip_suffix(']')?;
    let start = at + 1;
    if let Some(name) = inner.strip_suffix(" could not be read")
        && !name.is_empty()
    {
        let file = SentFile {
            name: start..start + name.len(),
            kind: SentKind::Lost,
        };
        return Some((file, end));
    }
    let body = inner.strip_prefix("file ")?;
    let (left, kept) = body.rsplit_once(", ")?;
    let place = kept.strip_prefix(KEPT_AT)?.strip_prefix(' ')?;
    let id = place.strip_prefix(SHOWN)?;
    let (hex, ext) = id.split_once('.').unwrap_or((id, ""));
    let named = hex.len() == 32
        && hex.bytes().all(|b| b.is_ascii_hexdigit())
        && ext.bytes().all(|b| b.is_ascii_alphanumeric());
    let (name, size) = left.rsplit_once(", ")?;
    if !named || name.is_empty() || !is_size(size) {
        return None;
    }
    // Byte offsets of each piece, from where each slice sits in `text`.
    let offset = |s: &str| s.as_ptr() as usize - text.as_ptr() as usize;
    let file = SentFile {
        name: offset(name)..offset(name) + name.len(),
        kind: SentKind::Kept {
            size: offset(size)..offset(size) + size.len(),
            at: offset(place)..offset(place) + place.len(),
        },
    };
    Some((file, end))
}

/// A size as `attach` writes it: `12 B`, `3 KB`, `1.5 MB`.
fn is_size(s: &str) -> bool {
    let Some((n, unit)) = s.split_once(' ') else {
        return false;
    };
    let digits = |d: &str| !d.is_empty() && d.bytes().all(|b| b.is_ascii_digit());
    match unit {
        "B" | "KB" => digits(n),
        "MB" => n
            .split_once('.')
            .is_some_and(|(a, b)| digits(a) && digits(b)),
        _ => false,
    }
}

/// A text file as `attach` writes it into a message, by byte ranges: `<name>:` alone on a line,
/// a fence of backticks longer than any run in its words and `MARK` after it (bare in a message
/// logged before the mark), its words, the fence alone on a line.
pub(crate) struct Block {
    pub name: Range<usize>,
    pub content: Range<usize>,
    pub end: usize,
    /// Its fence carries `MARK`: a file a1pa joined, whatever its name.
    pub marked: bool,
}

/// The text file written at byte `at` of `text` (the start of a line).
pub(crate) fn block_at(text: &str, at: usize) -> Option<Block> {
    let line_end = at + text[at..].find('\n')?;
    let name_end = line_end.checked_sub(1).filter(|&c| c > at)?;
    if text.as_bytes()[name_end] != b':' {
        return None;
    }
    let open = line_end + 1;
    let fence_len = text[open..].bytes().take_while(|b| *b == b'`').count();
    if fence_len < 3 {
        return None;
    }
    let fence = &text[open..open + fence_len];
    let after_fence = &text[open + fence_len..];
    let marked = after_fence
        .strip_prefix(MARK)
        .is_some_and(|r| r.starts_with('\n'));
    let info = if marked { MARK.len() } else { 0 };
    let body_at = open + fence_len + info + 1;
    let body = after_fence[info..].strip_prefix('\n')?;
    let mut look = 0;
    let close = loop {
        // Never closed: no file here (a fence the user left open).
        let found = look + body[look..].find(fence)?;
        let alone = (found == 0 || body[..found].ends_with('\n'))
            && body[found + fence_len..]
                .chars()
                .next()
                .is_none_or(|c| c == '\n');
        if alone {
            break found;
        }
        look = found + fence_len;
    };
    // The words end before the line end that comes before the closing fence.
    let words_end = if close > 0 { close - 1 } else { 0 };
    Some(Block {
        name: at..name_end,
        content: body_at..body_at + words_end,
        end: body_at + close + fence_len,
        marked,
    })
}

#[cfg(test)]
mod tests;
