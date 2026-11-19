//! A file's changed lines, read from their text: one per line, its first character the sign.

use std::ops::Range;
use std::sync::Arc;

use crate::markdown::model::{Block, Changes};
use crate::markdown::tint::Tint;

/// Drawn beside a line a change removed: the minus sign, as wide as the plus.
const REMOVED: char = '\u{2212}';

/// The lines of `source` as one block: the first character of each says what the change did
/// with it (`+` added, `-` removed, anything else kept), the rest is its code. No block for no
/// line.
pub(super) fn read(source: &str) -> Vec<Block> {
    let source = source.strip_suffix('\n').unwrap_or(source);
    if source.is_empty() {
        return Vec::new();
    }
    // Built once per text read, never per frame: the code without its signs, the signs, and
    // the lines of each that take a color (a line kept takes none).
    let mut code = String::with_capacity(source.len());
    let mut signs = String::new();
    let mut tints: Vec<(Range<usize>, Tint)> = Vec::new();
    let mut sign_tints: Vec<(Range<usize>, Tint)> = Vec::new();
    for (n, line) in source.split('\n').enumerate() {
        if n > 0 {
            code.push('\n');
            signs.push('\n');
        }
        let mut chars = line.chars();
        let (sign, tint) = match chars.next() {
            Some('+') => ('+', Some(Tint::Inserted)),
            Some('-') => (REMOVED, Some(Tint::Deleted)),
            _ => (' ', None),
        };
        let start = code.len();
        // What follows the sign, whatever its width (an empty line has neither).
        code.push_str(chars.as_str());
        let sign_at = signs.len();
        signs.push(sign);
        if let Some(tint) = tint {
            if code.len() > start {
                tints.push((start..code.len(), tint));
            }
            sign_tints.push((sign_at..signs.len(), tint));
        }
    }
    // One block, made once per text read. `Arc`: the handle GPUI's text takes without a copy.
    vec![Block::Changes(Changes {
        code: Arc::from(code),
        signs: Arc::from(signs),
        tints: Arc::from(tints),
        sign_tints: Arc::from(sign_tints),
    })]
}
