//! Shortcut hints: holding Cmd/Ctrl a moment shows the keys of the actions on screen, until it is
//! let go (AGENTS.md §3: what is needed shows when it is needed, then goes). The window decides
//! when; controls that have a shortcut read it here and show their keys over themselves, taking
//! no room.
//!
//! The keys a hint shows are a1pa's, unless the user gave the action other keys (`keys.toml`):
//! the window tells which (`set_renamed`), and every hint, tooltip and menu shows the user's keys
//! in place of a1pa's, or none for a key the user took away (`shown_keys`).

use std::borrow::Cow;
use std::sync::RwLock;

use gpui::{App, Global, Keystroke, SharedString};

#[derive(Default)]
struct ShortcutHints(bool);

impl Global for ShortcutHints {}

/// Whether the shortcut hints show.
pub fn shortcut_hints(cx: &App) -> bool {
    cx.try_global::<ShortcutHints>().is_some_and(|h| h.0)
}

/// Shows or hides the shortcut hints; true if that changed something.
pub fn set_shortcut_hints(on: bool, cx: &mut App) -> bool {
    if shortcut_hints(cx) == on {
        return false;
    }
    cx.set_global(ShortcutHints(on));
    true
}

/// What the user's keys change in the hints: empty for nearly everyone.
#[derive(Default, Debug, PartialEq, Eq)]
pub struct Renamed {
    /// a1pa's keys, as `spelled` writes them, and the keys shown in their place (None: they run
    /// that action no more).
    pub keys: Vec<(String, Option<String>)>,
    /// The actions the user gave keys, by full name, and the first of them as `spelled` writes
    /// it (None: the action has no key any more).
    pub actions: Vec<(String, Option<String>)>,
}

/// Read on the window's thread when a control is built, written when the user's keys apply.
static RENAMED: RwLock<Renamed> = RwLock::new(Renamed {
    keys: Vec::new(),
    actions: Vec::new(),
});

/// The keys shown in place of a1pa's, from now on.
pub fn set_renamed(renamed: Renamed) {
    if let Ok(mut map) = RENAMED.write() {
        *map = renamed;
    }
}

/// The keys a hint shows for `keys`, a1pa's (GPUI keystroke syntax, keystrokes apart by a
/// space): the user's in their place, None for keys that run the action no more, else as given.
pub fn shown_keys(keys: &str) -> Option<Cow<'_, str>> {
    let Ok(map) = RENAMED.read() else {
        return Some(Cow::Borrowed(keys));
    };
    if map.keys.is_empty() {
        return Some(Cow::Borrowed(keys));
    }
    // Spelled as the map spells them, once per control built while the user changed keys (a
    // few dozen a frame at most, each a few characters).
    let spelled: Option<Vec<String>> = keys
        .split(' ')
        .filter(|part| !part.is_empty())
        .map(|part| Keystroke::parse(part).ok().map(|k| spelled(&k)))
        .collect();
    let Some(spelled) = spelled.map(|parts| parts.join(" ")) else {
        return Some(Cow::Borrowed(keys));
    };
    match map.keys.iter().find(|(from, _)| *from == spelled) {
        // Owned: the user's keys, out of the lock.
        Some((_, to)) => to.clone().map(Cow::Owned),
        None => Some(Cow::Borrowed(keys)),
    }
}

/// The keys the user gave action `name` (its full name, `a1pa::NewConversation`): Some(None) when
/// it has none any more, None when the user left it alone (a1pa's keys stand).
pub fn keys_for(name: &str) -> Option<Option<String>> {
    let map = RENAMED.read().ok()?;
    map.actions
        .iter()
        .find(|(action, _)| action == name)
        // Owned: the user's keys, out of the lock.
        .map(|(_, keys)| keys.clone())
}

/// `shown_keys`, as a hint's text (a shared string, as controls keep it).
pub(crate) fn shown(keys: SharedString) -> Option<SharedString> {
    match shown_keys(&keys)? {
        Cow::Borrowed(_) => Some(keys),
        Cow::Owned(user) => Some(user.into()),
    }
}

/// A keystroke as hints write it: the modifier of shortcuts (Cmd on macOS, Ctrl elsewhere) first,
/// as `secondary`, then the others in GPUI's order (`secondary-alt-shift-k`).
pub fn spelled(keystroke: &Keystroke) -> String {
    let mut modifiers = keystroke.modifiers;
    let secondary = if cfg!(target_os = "macos") {
        std::mem::take(&mut modifiers.platform)
    } else {
        std::mem::take(&mut modifiers.control)
    };
    let rest = Keystroke {
        modifiers,
        // Owned: the key's name, for a keystroke made only to be written.
        key: keystroke.key.clone(),
        key_char: None,
    }
    .unparse();
    match secondary {
        // Built once per keystroke written.
        true => format!("secondary-{rest}"),
        false => rest,
    }
}
