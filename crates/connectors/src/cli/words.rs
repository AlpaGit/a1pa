//! A user turn as a CLI reads it: words for the model, never a command of the CLI's.
//!
//! Claude Code takes a turn whose text starts with `/` (after its whitespace, the last text block
//! of a `stream-json` message) as one of its slash commands (`/compact`, `/clear`, a skill),
//! run instead of reaching the model; Codex's own interface does the same with its commands. A
//! user's message that starts so (`/goal …`) is the user's words all the same: it goes behind a
//! line that says what follows, the text itself unchanged.

use std::borrow::Cow;

/// The line a text that would read as a command goes behind.
const WORDS: &str = "The user's message, word for word:\n\n";

/// `text` as a turn's words: as it is, unless it starts with `/` past its whitespace (a byte
/// order mark counted as such, as Claude Code trims it).
pub(crate) fn as_words(text: &str) -> Cow<'_, str> {
    let start = text.trim_start_matches(|c: char| c.is_whitespace() || c == '\u{feff}');
    if start.starts_with('/') {
        // Allocated: only for a text that would read as a command, once per turn.
        Cow::Owned(format!("{WORDS}{text}"))
    } else {
        Cow::Borrowed(text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A text that starts with `/` goes behind a line, word for word; any other goes as it is.
    #[test]
    fn a_leading_slash_never_reaches_the_cli() {
        for text in [
            "/goal ship it",
            "  /compact",
            "\n/clear",
            "\u{feff}/model x",
        ] {
            let words = as_words(text);
            assert!(!words.trim_start().starts_with('/'), "{words:?}");
            assert!(words.ends_with(text), "{words:?}");
        }
        assert!(matches!(as_words("a/b"), Cow::Borrowed("a/b")));
        assert!(matches!(as_words("hello"), Cow::Borrowed("hello")));
    }
}
