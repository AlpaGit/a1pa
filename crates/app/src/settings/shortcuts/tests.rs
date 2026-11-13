use gpui::{KeyBinding, Keymap, Keystroke};

use super::keymap::{Heard, Taken, heard, taken_by};
use crate::actions::{CommandPalette, NewConversation, OpenUsage, ToggleSidebar};

fn k(s: &str) -> Keystroke {
    Keystroke::parse(s).unwrap()
}

#[test]
fn a_key_with_a_modifier_starts_a_sequence_and_a_key_that_types_is_never_taken() {
    // A first key, then its second within the moment: two in a row.
    assert_eq!(heard(false, &k("ctrl-k")), Heard::First);
    assert_eq!(heard(true, &k("ctrl-s")), Heard::Second);
    assert_eq!(heard(false, &k("f5")), Heard::First);
    assert_eq!(heard(true, &k("alt-p")), Heard::Second);
    // Keys that type wait, before a first key and after it.
    for typing in ["a", "enter", "space", "shift-a"] {
        assert_eq!(heard(false, &k(typing)), Heard::Wait, "{typing}");
        assert_eq!(heard(true, &k(typing)), Heard::Wait, "{typing}");
    }
    assert_eq!(heard(true, &k("escape")), Heard::GiveUp);
    assert_eq!(heard(true, &k("tab")), Heard::Pass);
    assert_eq!(heard(false, &k("backspace")), Heard::Clear);
    assert_eq!(heard(true, &k("delete")), Heard::Clear);
}

/// Keys given to an action meet another's: the same keys, the start of its two keys in a row,
/// or two keys its own key begins; the action's own keys meet nothing.
#[test]
fn keys_taken_say_how_they_meet_another_actions() {
    let keymap = Keymap::new(vec![
        KeyBinding::new("ctrl-n", NewConversation, None),
        KeyBinding::new("ctrl-k", CommandPalette, None),
        KeyBinding::new("alt-g alt-p", OpenUsage, None),
        KeyBinding::new("ctrl-b", ToggleSidebar, None),
    ]);
    let met = |keys: &[&str]| {
        let keys: Vec<Keystroke> = keys.iter().map(|s| k(s)).collect();
        taken_by(&keymap, &ToggleSidebar, &keys).map(|(how, other)| (how, other.name()))
    };
    assert_eq!(
        met(&["ctrl-n"]),
        Some((Taken::Also, "a1pa::NewConversation"))
    );
    assert_eq!(met(&["alt-g"]), Some((Taken::Waits, "a1pa::OpenUsage")));
    assert_eq!(
        met(&["ctrl-k", "ctrl-s"]),
        Some((Taken::Delays, "a1pa::CommandPalette"))
    );
    assert_eq!(met(&["ctrl-b"]), None);
    assert_eq!(met(&["ctrl-shift-f9"]), None);
}
