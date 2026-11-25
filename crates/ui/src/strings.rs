//! Every user-visible word of the `ui` crate, in one place (AGENTS.md §9). The app says them in
//! the interface's language, from its own centralized texts (`set_words`, once at start; each
//! word is asked when it is drawn, so a change of language shows at once). Until then, and in
//! the crate's own gallery, English.

use std::sync::OnceLock;

/// A word the `ui` crate shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Word {
    CopyCode,
    Copied,
    Dismiss,
    /// A text field's context menu.
    Undo,
    Redo,
    Cut,
    Copy,
    Paste,
    PastePlain,
    /// Deletes the selection (the key's own name is `Delete`).
    DeleteText,
    /// Unfolds a folded paste in a field.
    Unfold,
    SelectAll,
    /// The offer floating under text selected in a reply.
    Quote,

    /// Key names, where the platform writes keys as words (macOS draws most as symbols).
    Ctrl,
    Alt,
    Shift,
    Enter,
    Backspace,
    Delete,
    Escape,
    Tab,
    Space,
    PageUp,
    PageDown,
    Home,
    End,
    Insert,
    Menu,
    /// The keyboard's own Back and Forward keys (a browser's).
    Back,
    Forward,
}

/// How the app says the words.
static WORDS: OnceLock<fn(Word) -> &'static str> = OnceLock::new();

/// The app's way of saying the words, in the interface's language as it is when each is drawn.
/// Set once; what is set after is left.
pub fn set_words(say: fn(Word) -> &'static str) {
    let _ = WORDS.set(say);
}

/// A word, as the app says it (English before it says how).
pub fn word(w: Word) -> &'static str {
    WORDS.get().map_or_else(|| english(w), |say| say(w))
}

fn english(w: Word) -> &'static str {
    match w {
        Word::CopyCode => "Copy code",
        Word::Copied => "Copied",
        Word::Dismiss => "Dismiss",
        Word::Undo => "Undo",
        Word::Redo => "Redo",
        Word::Cut => "Cut",
        Word::Copy => "Copy",
        Word::Paste => "Paste",
        Word::PastePlain => "Paste as plain text",
        Word::DeleteText => "Delete",
        Word::Unfold => "Unfold pasted text",
        Word::SelectAll => "Select all",
        Word::Quote => "Quote",

        Word::Ctrl => "Ctrl",
        Word::Alt => "Alt",
        Word::Shift => "Shift",
        Word::Enter => "Enter",
        Word::Backspace => "Backspace",
        Word::Delete => "Del",
        Word::Escape => "Esc",
        Word::Tab => "Tab",
        Word::Space => "Space",
        Word::PageUp => "PgUp",
        Word::PageDown => "PgDn",
        Word::Home => "Home",
        Word::End => "End",
        Word::Insert => "Ins",
        Word::Menu => "Menu",
        Word::Back => "Back",
        Word::Forward => "Forward",
    }
}

/// Names of keys in shortcut hints, following each platform's conventions (AGENTS.md §10).
pub mod keys {
    use super::{Word, word};

    #[cfg(target_os = "macos")]
    mod platform {
        use super::{Word, word};

        pub fn secondary() -> &'static str {
            "⌘"
        }
        pub fn ctrl() -> &'static str {
            "⌃"
        }
        pub fn alt() -> &'static str {
            "⌥"
        }
        pub fn shift() -> &'static str {
            "⇧"
        }
        pub fn enter() -> &'static str {
            "↩"
        }
        pub fn backspace() -> &'static str {
            "⌫"
        }
        pub fn delete() -> &'static str {
            "⌦"
        }
        pub fn tab() -> &'static str {
            "⇥"
        }
        pub fn escape() -> &'static str {
            word(Word::Escape)
        }
    }

    #[cfg(not(target_os = "macos"))]
    mod platform {
        use super::{Word, word};

        pub fn secondary() -> &'static str {
            word(Word::Ctrl)
        }
        pub fn ctrl() -> &'static str {
            word(Word::Ctrl)
        }
        pub fn alt() -> &'static str {
            word(Word::Alt)
        }
        pub fn shift() -> &'static str {
            word(Word::Shift)
        }
        pub fn enter() -> &'static str {
            word(Word::Enter)
        }
        pub fn backspace() -> &'static str {
            word(Word::Backspace)
        }
        pub fn delete() -> &'static str {
            word(Word::Delete)
        }
        pub fn tab() -> &'static str {
            word(Word::Tab)
        }
        pub fn escape() -> &'static str {
            word(Word::Escape)
        }
    }

    pub use platform::*;

    pub fn space() -> &'static str {
        word(Word::Space)
    }

    /// The keys every platform names in words, by GPUI's name for them.
    pub fn named(key: &str) -> Option<&'static str> {
        let w = match key {
            "pageup" => Word::PageUp,
            "pagedown" => Word::PageDown,
            "home" => Word::Home,
            "end" => Word::End,
            "insert" => Word::Insert,
            "menu" => Word::Menu,
            "back" => Word::Back,
            "forward" => Word::Forward,
            _ => return None,
        };
        Some(word(w))
    }

    pub const UP: &str = "↑";
    pub const DOWN: &str = "↓";
    pub const LEFT: &str = "←";
    pub const RIGHT: &str = "→";
}
