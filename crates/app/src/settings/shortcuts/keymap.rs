//! What the Shortcuts section reads of the keymap (`settings::shortcuts`): a key pressed while a
//! row listens, an action's keys as they apply, and what keys an action takes do to another.

use gpui::{Action, AsKeystroke, KeyBinding, Keymap, Keystroke, SharedString};

use alpaa_ui::shortcut_text;

use crate::strings as s;

/// What a key pressed while a row listens does. A modifier alone never comes here: the system
/// tells it apart from a key pressed (`ModifiersChangedEvent`).
#[derive(Debug, PartialEq)]
pub(super) enum Heard {
    /// A key that types or moves: more is waited for.
    Wait,
    /// Escape: the keys stay as they were.
    GiveUp,
    /// Tab: what was pressed is kept, and the focus goes on.
    Pass,
    /// Backspace or Delete: no key at all.
    Clear,
    /// A key that may start a sequence.
    First,
    /// The second key of a sequence.
    Second,
}

/// What `k` does while a row listens, `pending` whether a first key waits for its second.
pub(super) fn heard(pending: bool, k: &Keystroke) -> Heard {
    let m = k.modifiers;
    let bare = !(m.control || m.alt || m.platform || m.function);
    let key = k.key.as_str();
    match key {
        "escape" if bare && !m.shift => Heard::GiveUp,
        "tab" if bare => Heard::Pass,
        "backspace" | "delete" if bare && !m.shift => Heard::Clear,
        _ if bare && !alpaa_engine::keys::function_key(key) => Heard::Wait,
        _ if pending => Heard::Second,
        _ => Heard::First,
    }
}

/// Whether `binding` runs when `keys` are pressed (all of its keys, not only its first).
fn runs_on(binding: &KeyBinding, keys: &[impl AsKeystroke]) -> bool {
    binding.match_keystrokes(keys) == Some(false)
}

/// `action`'s keys as they apply in `keymap`, spelled as the hints spell them, each once, in the
/// keymap's order (a1pa's main key before the same on a French keyboard, the user's in the file's
/// order): a key another action took where this one is bound is left out.
pub(super) fn applied(keymap: &Keymap, action: &dyn Action) -> SharedString {
    // Allocated: a few words, once per action each time the keymap changes.
    let mut keys: Vec<String> = Vec::new();
    for binding in keymap.bindings_for_action(action) {
        let typed = binding.keystrokes();
        // The one these keys run where this binding is: the last added (the user's last).
        let taken = keymap
            .bindings()
            .rev()
            .find(|b| b.predicate() == binding.predicate() && runs_on(b, typed))
            .is_some_and(|b| !b.action().partial_eq(action));
        if taken {
            continue;
        }
        let spelled = spelled(typed);
        if !keys.contains(&spelled) {
            keys.push(spelled);
        }
    }
    match keys.is_empty() {
        true => s::shortcuts_none().into(),
        false => keys.join(s::shortcuts_or()).into(),
    }
}

/// Keys as the hints spell them ("Ctrl+K, Ctrl+S").
pub(super) fn spelled(keys: &[impl AsKeystroke]) -> String {
    // Allocated: the keys as written, then as spelled.
    let written: Vec<String> = keys.iter().map(|k| k.as_keystroke().unparse()).collect();
    shortcut_text(&written.join(" "))
}

/// The section's hint, the modifiers a key to set takes named as this platform's menus write
/// them ("Ctrl, Alt"; Cmd first on macOS, where it is the main one). Made once per section shown.
pub(super) fn hint() -> SharedString {
    // Allocated: a few words, once.
    let mut names: Vec<String> = Vec::new();
    for key in ["secondary", "ctrl", "alt"] {
        let name = shortcut_text(key);
        if !names.contains(&name) {
            names.push(name);
        }
    }
    s::shortcuts_hint()
        .replace("{modifiers}", &names.join(", "))
        .into()
}

/// What keys an action takes do to another action's.
#[derive(Debug, PartialEq)]
pub(super) enum Taken {
    /// The other runs on the same keys too.
    Also,
    /// They begin the other's two keys in a row: they wait a moment for its second.
    Waits,
    /// The other's key begins them: it now waits a moment for a second key.
    Delays,
}

/// What `keys`, given to `action`, do to another action of `keymap` (the last added first, as
/// GPUI reads them): it runs on them too, else they begin its keys, else its key begins them;
/// and that action. None: nothing.
pub(super) fn taken_by<'k>(
    keymap: &'k Keymap,
    action: &dyn Action,
    keys: &[Keystroke],
) -> Option<(Taken, &'k dyn Action)> {
    let other = |b: &&KeyBinding| !b.action().partial_eq(action) && !gpui::is_no_action(b.action());
    let bindings = || keymap.bindings().rev().filter(other);
    let first = keys.get(..1)?;
    let found = if let Some(b) = bindings().find(|b| runs_on(b, keys)) {
        Some((Taken::Also, b))
    } else if let Some(b) = bindings().find(|b| b.match_keystrokes(keys) == Some(true)) {
        Some((Taken::Waits, b))
    } else if keys.len() > 1 {
        bindings()
            .find(|b| runs_on(b, first))
            .map(|b| (Taken::Delays, b))
    } else {
        None
    };
    found.map(|(taken, b)| (taken, b.action()))
}

/// The words said under a row whose keys `keys` meet another action's as `taken` says, that
/// action named as the list names it (`named`; None: an action of a component's).
pub(super) fn taken_words(taken: Taken, named: Option<&str>, keys: &[Keystroke]) -> SharedString {
    let (words, unnamed) = match taken {
        Taken::Also => (s::shortcuts_also(), s::shortcuts_also_other()),
        Taken::Waits => (s::shortcuts_waits(), s::shortcuts_waits_other()),
        Taken::Delays => (s::shortcuts_delays(), s::shortcuts_delays_other()),
    };
    // Allocated: the row's words, once per key taken and per change of the keymap after.
    let words = match named {
        Some(label) => words.replace("{action}", label),
        None => unnamed.to_string(),
    };
    words
        .replace("{first}", &spelled(keys.get(..1).unwrap_or(keys)))
        .into()
}
