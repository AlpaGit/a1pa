//! Actions of the `TextArea` and their key bindings, per platform (AGENTS.md §7, §10).

use gpui::{App, KeyBinding, actions};

actions!(
    text_area,
    [
        Backspace,
        Delete,
        DeleteWordLeft,
        DeleteWordRight,
        Left,
        Right,
        Up,
        Down,
        WordLeft,
        WordRight,
        Home,
        End,
        DocStart,
        DocEnd,
        SelectLeft,
        SelectRight,
        SelectUp,
        SelectDown,
        SelectWordLeft,
        SelectWordRight,
        SelectHome,
        SelectEnd,
        SelectDocStart,
        SelectDocEnd,
        /// A page up or down in a draft taller than the field; the key goes on otherwise.
        PageUp,
        PageDown,
        SelectPageUp,
        SelectPageDown,
        SelectAll,
        Copy,
        Cut,
        Paste,
        Undo,
        Redo,
        /// Submits, or inserts a line break when Enter is configured to do so.
        Enter,
        /// Always inserts a line break.
        ShiftEnter,
        /// Always submits.
        SecondaryEnter,
        Escape,
        ShowCharacterPalette,
        /// Pastes the clipboard's text alone, where a paste would take more (a picture).
        PastePlain,
        /// Opens the field's context menu, as a right click does.
        ShowContextMenu,
        /// Unfolds the pieces the selection takes, or the one beside the caret, or every one.
        UnfoldPiece,
    ]
);

/// The key context of every text field: a key bound outside of it (`!TextArea`) never takes its
/// typing.
pub const KEY_CONTEXT: &str = "TextArea";

pub(crate) fn init(cx: &mut App) {
    let c = Some(KEY_CONTEXT);
    cx.bind_keys([
        KeyBinding::new("backspace", Backspace, c),
        KeyBinding::new("shift-backspace", Backspace, c),
        KeyBinding::new("delete", Delete, c),
        KeyBinding::new("left", Left, c),
        KeyBinding::new("right", Right, c),
        KeyBinding::new("up", Up, c),
        KeyBinding::new("down", Down, c),
        KeyBinding::new("shift-left", SelectLeft, c),
        KeyBinding::new("shift-right", SelectRight, c),
        KeyBinding::new("shift-up", SelectUp, c),
        KeyBinding::new("shift-down", SelectDown, c),
        KeyBinding::new("pageup", PageUp, c),
        KeyBinding::new("pagedown", PageDown, c),
        KeyBinding::new("shift-pageup", SelectPageUp, c),
        KeyBinding::new("shift-pagedown", SelectPageDown, c),
        KeyBinding::new("enter", Enter, c),
        KeyBinding::new("shift-enter", ShiftEnter, c),
        KeyBinding::new("secondary-enter", SecondaryEnter, c),
        KeyBinding::new("escape", Escape, c),
        KeyBinding::new("secondary-a", SelectAll, c),
        KeyBinding::new("shift-f10", ShowContextMenu, c),
        KeyBinding::new("menu", ShowContextMenu, c),
        KeyBinding::new("secondary-c", Copy, c),
        KeyBinding::new("secondary-x", Cut, c),
        KeyBinding::new("secondary-v", Paste, c),
        KeyBinding::new("secondary-shift-v", PastePlain, c),
        KeyBinding::new("secondary-z", Undo, c),
        KeyBinding::new("secondary-shift-z", Redo, c),
    ]);
    platform::bind(cx);
}

/// The keys a field's menu shows beside Redo, as each platform's own fields say them; whether a
/// drop of dragged text copies it, by the modifiers held as it is let go.
pub(crate) use platform::{REDO_KEYS, copies};

#[cfg(target_os = "macos")]
mod platform {
    use super::*;

    pub(crate) const REDO_KEYS: &str = "cmd-shift-z";

    pub(crate) fn copies(held: &gpui::Modifiers) -> bool {
        held.alt
    }

    pub(super) fn bind(cx: &mut App) {
        let c = Some(KEY_CONTEXT);
        cx.bind_keys([
            KeyBinding::new("alt-left", WordLeft, c),
            KeyBinding::new("alt-right", WordRight, c),
            KeyBinding::new("alt-shift-left", SelectWordLeft, c),
            KeyBinding::new("alt-shift-right", SelectWordRight, c),
            KeyBinding::new("alt-backspace", DeleteWordLeft, c),
            KeyBinding::new("alt-delete", DeleteWordRight, c),
            KeyBinding::new("cmd-left", Home, c),
            KeyBinding::new("cmd-right", End, c),
            KeyBinding::new("cmd-shift-left", SelectHome, c),
            KeyBinding::new("cmd-shift-right", SelectEnd, c),
            KeyBinding::new("ctrl-a", Home, c),
            KeyBinding::new("ctrl-e", End, c),
            KeyBinding::new("home", Home, c),
            KeyBinding::new("end", End, c),
            KeyBinding::new("cmd-up", DocStart, c),
            KeyBinding::new("cmd-down", DocEnd, c),
            KeyBinding::new("cmd-shift-up", SelectDocStart, c),
            KeyBinding::new("cmd-shift-down", SelectDocEnd, c),
            KeyBinding::new("ctrl-cmd-space", ShowCharacterPalette, c),
        ]);
    }
}

#[cfg(not(target_os = "macos"))]
mod platform {
    use super::*;

    pub(crate) const REDO_KEYS: &str = "ctrl-y";

    pub(crate) fn copies(held: &gpui::Modifiers) -> bool {
        held.control
    }

    pub(super) fn bind(cx: &mut App) {
        let c = Some(KEY_CONTEXT);
        cx.bind_keys([
            KeyBinding::new("ctrl-left", WordLeft, c),
            KeyBinding::new("ctrl-right", WordRight, c),
            KeyBinding::new("ctrl-shift-left", SelectWordLeft, c),
            KeyBinding::new("ctrl-shift-right", SelectWordRight, c),
            KeyBinding::new("ctrl-backspace", DeleteWordLeft, c),
            KeyBinding::new("ctrl-delete", DeleteWordRight, c),
            KeyBinding::new("home", Home, c),
            KeyBinding::new("end", End, c),
            KeyBinding::new("shift-home", SelectHome, c),
            KeyBinding::new("shift-end", SelectEnd, c),
            KeyBinding::new("ctrl-home", DocStart, c),
            KeyBinding::new("ctrl-end", DocEnd, c),
            KeyBinding::new("ctrl-shift-home", SelectDocStart, c),
            KeyBinding::new("ctrl-shift-end", SelectDocEnd, c),
            KeyBinding::new("ctrl-y", Redo, c),
            KeyBinding::new("ctrl-insert", Copy, c),
            KeyBinding::new("shift-insert", Paste, c),
            KeyBinding::new("shift-delete", Cut, c),
        ]);
    }
}
