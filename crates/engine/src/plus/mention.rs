//! `@` in the composer, the same rule in every interface: an `@` at the start of a word offers
//! the other conversations found by what follows it (the most recent first, as the "+" menu's
//! list finds them, `context::others`), and the one picked is named in the field (`@Title`) while
//! its key points join the draft as a text file, by the "+" menu's path (`context`). It is an
//! ordinary message of the user's, logged as it is: the memory does not change its ways
//! (docs/MEMORY.md §5.4).
//!
//! A mention made stays made: once its conversation's key points are joined, or once words
//! follow a whole title that no longer title begins, the list does not come back for it (a text
//! put back in the field, an Enter meant to send).

use std::ops::Range;

use super::context::{Shape, eligible, name, others};
use crate::conversations::Meta;
use crate::search::fold;

/// The lines of each kind the list offers at most (files, conversations): what is typed after
/// the `@` finds them.
pub const ROWS: usize = 8;

/// What may follow an `@` and still be looked up, in bytes: past it, the words are a sentence.
const LONGEST: usize = 100;

/// The `@` being typed before the caret: its byte in the field, the caret's, and the words
/// between them.
#[derive(Debug, PartialEq, Eq)]
pub struct At<'a> {
    pub start: usize,
    pub end: usize,
    pub query: &'a str,
}

/// What the list offers: the bytes of the field a pick replaces (the `@`, what follows it up to
/// the end of the word or of the mention there), and the conversations found.
#[derive(Debug)]
pub struct Offer<'a> {
    pub replaced: Range<usize>,
    pub found: Vec<&'a Meta>,
}

/// The `@` the caret at byte `caret` of `text` is typing after, if any: the last one on its line
/// before the caret, at the start of a word (an address's `@` is not one), followed by a word
/// rather than a space, and not too far back.
pub fn at(text: &str, caret: usize) -> Option<At<'_>> {
    let before = text.get(..caret)?;
    let line = before.rfind('\n').map_or(0, |n| n + 1);
    let start = line + before[line..].rfind('@')?;
    let word = text[..start]
        .chars()
        .next_back()
        .is_none_or(char::is_whitespace);
    let query = &text[start + 1..caret];
    (word && !query.starts_with(char::is_whitespace) && query.len() <= LONGEST).then_some(At {
        start,
        end: caret,
        query,
    })
}

/// What the list offers while the caret at `caret` of `text` types after an `@`, in a draft whose
/// files are named `joined`; None when nothing is found, or when the mention there is made (see
/// the module).
pub fn offered<'a>(
    list: &'a [Meta],
    here: Option<&str>,
    text: &str,
    caret: usize,
    joined: &[&str],
) -> Option<Offer<'a>> {
    let at = at(text, caret)?;
    // Allocated: the words typed and every title that may be named, folded once a change of the
    // field (never a frame: each interface keeps the offer while the field stays as it is).
    let typed = fold(at.query);
    let titled: Vec<(&Meta, String)> = list
        .iter()
        .filter(|m| eligible(m, here))
        .map(|m| (m, fold(m.title.trim())))
        .collect();
    let so_far = typed.trim_end();
    let longer = titled
        .iter()
        .any(|(_, t)| t.len() > so_far.len() && t.starts_with(so_far));
    for (m, t) in &titled {
        let Some(rest) = typed.strip_prefix(t.as_str()) else {
            continue;
        };
        if !(rest.is_empty() || rest.starts_with(char::is_whitespace)) {
            continue;
        }
        // Allocated: the name its key points have in a draft, to look for among the files.
        let named = name(Shape::Points, &m.title);
        if joined.contains(&named.as_str()) || (!rest.is_empty() && !longer) {
            return None;
        }
    }
    let found = others(list, here, at.query, ROWS);
    if found.is_empty() {
        return None;
    }
    Some(Offer {
        replaced: at.start..replaced_end(text, &at, &titled),
        found,
    })
}

/// Where a pick's replacement ends: past the caret, the end of the word it is in, or of a title
/// written whole after the `@` (a mention picked again, the caret inside it).
fn replaced_end(text: &str, at: &At<'_>, titled: &[(&Meta, String)]) -> usize {
    let after = &text[at.end..];
    let word = at.end + after.find(char::is_whitespace).unwrap_or(after.len());
    let named = &text[at.start + 1..];
    let mention = titled
        .iter()
        .map(|(m, _)| m.title.trim())
        .filter(|t| {
            named
                .strip_prefix(t)
                .is_some_and(|rest| rest.is_empty() || rest.starts_with(char::is_whitespace))
        })
        .map(|t| at.start + 1 + t.len())
        .max()
        .unwrap_or(0);
    word.max(mention)
}

/// What takes the place of the `@` and the words typed after it once conversation `title` is
/// picked: its name after an `@`, then a space unless the field goes on with one.
pub fn written(title: &str, after: &str) -> String {
    let space = if after.starts_with(char::is_whitespace) {
        ""
    } else {
        " "
    };
    // Allocated: the mention, once, put in the field.
    format!("@{}{space}", title.trim())
}
