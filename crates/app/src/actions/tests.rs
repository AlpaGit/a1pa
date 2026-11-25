//! The window's keys: each action's binding, and the keys that must stay free.

use super::*;

/// The binding of an action in the window, by its name.
fn key_of(name: &str) -> Vec<String> {
    keymap()
        .iter()
        .filter(|b| b.action().name() == name)
        .map(|b| {
            b.keystrokes()
                .iter()
                .map(|k| k.unparse())
                .collect::<Vec<_>>()
                .join(" ")
        })
        .collect()
}

/// Ctrl+1 to 9 open the conversations of the list, Alt+Left and Alt+Right go back and forth.
#[test]
fn conversations_by_number_and_back_and_forth() {
    let secondary = if cfg!(target_os = "macos") {
        "cmd"
    } else {
        "ctrl"
    };
    for n in 1..=9 {
        let name = format!("a1pa::OpenConversation{n}");
        assert!(
            key_of(&name).contains(&format!("{secondary}-{n}")),
            "{name}"
        );
        assert_eq!(
            key_of(&name).len(),
            2,
            "the digit and its AZERTY key: {name}"
        );
    }
    assert_eq!(key_of("a1pa::NavigateBack"), ["alt-left", "back"]);
    // In the open picker, the same digits pick the N-th model; Shift+Up and Down jump.
    assert_eq!(
        key_of("a1pa::NextConnector"),
        [format!("{secondary}-shift-down")]
    );
    assert_eq!(
        key_of("a1pa::PreviousConnector"),
        [format!("{secondary}-shift-up")]
    );
    assert_eq!(key_of("a1pa::NavigateForward"), ["alt-right", "forward"]);
    assert_eq!(
        key_of("a1pa::CycleEffort"),
        [format!("{secondary}-shift-e")]
    );
    assert_eq!(
        key_of("a1pa::NextRecentModel"),
        [crate::composer::NEXT_MODEL_KEYS]
    );
    assert_eq!(
        key_of("a1pa::PreviousRecentModel"),
        [crate::composer::PREVIOUS_MODEL_KEYS]
    );
}

/// The next and previous model of the account, the speed, and the panes (the N-th, the
/// active one closed) have keys of their own, bound nowhere else in the window; the next model
/// and the panes have their French keyboard's key beside them.
#[test]
fn the_models_the_speed_and_the_panes_have_free_keys() {
    let next = key_of("a1pa::NextModel");
    assert_eq!(next.len(), 2, "{next:?}");
    let previous = key_of("a1pa::PreviousModel");
    let speed = key_of("a1pa::CycleSpeed");
    let mut panes = key_of("a1pa::ClosePane");
    for n in 1..=4 {
        let keys = key_of(&format!("a1pa::FocusPane{n}"));
        assert_eq!(keys.len(), 2, "the digit and its AZERTY key: {keys:?}");
        panes.extend(keys);
    }
    let ours: Vec<&String> = next
        .iter()
        .chain(&previous)
        .chain(&speed)
        .chain(&panes)
        .collect();
    let all: Vec<String> = keymap()
        .iter()
        .map(|b| {
            b.keystrokes()
                .iter()
                .map(|k| k.unparse())
                .collect::<Vec<_>>()
                .join(" ")
        })
        .collect();
    for key in ours {
        assert_eq!(
            all.iter().filter(|k| *k == key).count(),
            1,
            "{key} is bound once"
        );
    }
}
