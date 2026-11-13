use gpui::{KeyContext, Keymap, Keystroke};

use super::*;
use crate::actions::ToggleSidebar;

/// Builds an action by its name, as the app does, from the bindings that carry one.
fn builder(defaults: &[KeyBinding]) -> impl Fn(&str) -> Option<Box<dyn Action>> + '_ {
    |name| {
        defaults
            .iter()
            .find(|b| b.action().name() == name)
            .map(|b| b.action().boxed_clone())
    }
}

fn rule(action: &str, keys: &[&str], line: usize) -> Rule {
    Rule {
        action: action.into(),
        keys: keys.iter().map(|k| k.to_string()).collect(),
        line,
    }
}

/// The action the window runs for `keys` in the window's own context, as GPUI resolves it.
fn runs(keymap: &Keymap, keys: &str) -> Option<&'static str> {
    runs_in(keymap, keys, &["Workspace"])
}

/// The same with the focus in `path`, from the window down.
fn runs_in(keymap: &Keymap, keys: &str, path: &[&str]) -> Option<&'static str> {
    let context: Vec<KeyContext> = path.iter().map(|c| KeyContext::parse(c).unwrap()).collect();
    let input: Vec<Keystroke> = keys
        .split(' ')
        .map(|k| Keystroke::parse(k).unwrap())
        .collect();
    let (bound, _) = keymap.bindings_for_input(&input, &context);
    bound.first().map(|b| b.action().name())
}

fn spelled_keys(keys: &str) -> String {
    spelled(&Keystroke::parse(keys).unwrap())
}

/// A binding as compared: its keys, its action and its context.
fn seen(b: &KeyBinding) -> (String, &'static str, Option<String>) {
    (
        keys_of(b),
        b.action().name(),
        b.predicate().map(|p| p.to_string()),
    )
}

#[test]
fn the_users_keys_replace_a1pas_and_a_key_a1pa_adds_later_still_runs() {
    // a1pa's keys, as a newer version would have them: one more key, for an action the file
    // does not name.
    let mut defaults = crate::actions::keymap();
    defaults.push(KeyBinding::new("f7", ToggleSidebar, Some("Workspace")));
    let rules = [
        rule("NewConversation", &["ctrl-shift-y"], 2),
        rule("NoSuchAction", &["f9"], 3),
        rule("TrashConversation", &[], 4),
        // The key of another action, where it ran: taken from it.
        rule("CommandPalette", &["secondary-b"], 5),
    ];
    let probe = defaults.clone();
    let layered = layered(&rules, defaults, builder(&probe));
    assert_eq!(
        layered.misapplied,
        [(3, Why::Action("NoSuchAction".into()))]
    );
    let keymap = Keymap::new(layered.bindings);
    assert_eq!(runs(&keymap, "ctrl-shift-y"), Some("a1pa::NewConversation"));
    assert_eq!(runs(&keymap, "secondary-n"), None);
    assert_eq!(runs(&keymap, "secondary-b"), Some("a1pa::CommandPalette"));
    assert_eq!(runs(&keymap, "secondary-k"), None);
    // A key a1pa adds to an action the file leaves alone runs as it says.
    assert_eq!(runs(&keymap, "f7"), Some("a1pa::ToggleSidebar"));
    // The hints show the user's keys in place of a1pa's, none for a key that runs its action no
    // more, and the actions named say their keys (none for one left without).
    let renamed = &layered.renamed;
    for (from, to) in [
        ("secondary-n", Some("secondary-shift-y")),
        ("secondary-k", Some("secondary-b")),
        ("secondary-b", None),
    ] {
        let pair = (spelled_keys(from), to.map(spelled_keys));
        assert!(renamed.keys.contains(&pair), "{pair:?}");
    }
    assert!(
        renamed
            .actions
            .contains(&("a1pa::TrashConversation".into(), None))
    );
}

#[test]
fn every_line_of_the_template_uncommented_as_it_is_changes_nothing() {
    // The file as written the first time, every line uncommented: each key stays where a1pa
    // binds it, and nowhere else (a bare key never reaches a field a1pa kept it out of).
    let defaults = crate::actions::keymap();
    // Grouped as the palette's "Edit the keys" writes them: an action and all its keys.
    let mut listed: Vec<(&str, Vec<String>)> = Vec::new();
    for b in &defaults {
        let short = b.action().name().trim_start_matches("a1pa::");
        let keys = b
            .keystrokes()
            .iter()
            .map(|k| k.inner().unparse())
            .collect::<Vec<_>>()
            .join(" ");
        match listed.iter_mut().find(|(n, _)| *n == short) {
            Some((_, all)) if !all.contains(&keys) => all.push(keys),
            Some(_) => {}
            None => listed.push((short, vec![keys])),
        }
    }
    let rows: Vec<keys::Line> = listed
        .iter()
        .map(|(n, k)| keys::Line::Action(n, &k[..], None))
        .collect();
    let text = keys::template("# head", &rows).replace("\n# ", "\n");
    let (rules, misread) = keys::read(&text);
    assert!(misread.is_empty(), "{misread:?}");
    let probe = defaults.clone();
    let layered = layered(&rules, defaults, builder(&probe));
    assert!(layered.misapplied.is_empty());
    let mut before: Vec<_> = probe.iter().map(seen).collect();
    let mut after: Vec<_> = layered.bindings.iter().map(seen).collect();
    before.sort();
    after.sort();
    assert_eq!(before, after);
    assert!(layered.renamed.keys.is_empty());
}

#[test]
fn a_bare_key_written_by_hand_never_takes_the_typing_of_a_field() {
    // a1pa gives "New conversation" a key with a modifier: the user's bare one runs in the
    // window, and in no text field, where it would take the typing.
    let defaults = crate::actions::keymap();
    let rules = [rule("NewConversation", &["n"], 1)];
    let probe = defaults.clone();
    let layered = layered(&rules, defaults, builder(&probe));
    let keymap = Keymap::new(layered.bindings);
    assert_eq!(runs(&keymap, "n"), Some("a1pa::NewConversation"));
    let field = ["Workspace", "Composer", "TextArea"];
    assert_eq!(runs_in(&keymap, "n", &field), None);
}

#[test]
fn the_lines_left_out_are_said_again_only_when_they_change() {
    let mut keys = UserKeys {
        file: "keys.toml".into(),
        applied: None,
        asked: 0,
        left_out: Vec::new(),
        unread: false,
        told: 0,
        said: 0,
        named: Vec::new(),
    };
    let oops = || vec![(3, Why::Shape)];
    keys.applied(1, oops(), false, None);
    assert_eq!((keys.told, keys.said), (1, 1));
    // A change the section makes, the same line still left out: not said again.
    keys.applied(2, oops(), false, Some(vec!["Undo".into()]));
    assert_eq!((keys.told, keys.said), (2, 1));
    // Put right, then no longer text: each said.
    keys.applied(3, Vec::new(), false, None);
    keys.applied(4, Vec::new(), true, None);
    assert_eq!((keys.told, keys.said), (4, 3));
}
