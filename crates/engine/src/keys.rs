//! The user's own keys for the window (`keys.toml` beside the settings): each line an action and
//! all its keys (`NewConversation = ["ctrl-shift-y"]`, `[]` for none). The file holds only what
//! the user changed: a1pa's own keys stay in the app, so a key a new version adds to an action
//! the file does not name comes in by itself, and never overwrites one of the user's. Each line
//! is read on its own, in the file's order: one that cannot be read (not an action and its keys,
//! a key unknown) is left out alone, and said with its line's number and why; the others apply.
//!
//! Keys are written as GPUI writes them (`ctrl-shift-y`, `alt-g alt-p` for two in a row), with
//! the spellings people use read too: `+` between the keys (`ctrl+shift+y`), `esc`, `return`,
//! `del`, `pgup`, `pgdn`, `option`, `command`, any case.

/// The file, in the settings' folder.
pub const FILE: &str = "keys.toml";

/// One entry of the file.
#[derive(Debug, PartialEq, Eq)]
pub struct Rule {
    /// The action, by its name (`NewConversation`, or `markdown::CopySelection` for one of a
    /// component's).
    pub action: String,
    /// Its keys from now on, as GPUI writes them (`secondary-shift-n`, `alt-g alt-p`); none: the
    /// action has no key any more.
    pub keys: Vec<String>,
    /// Its line in the file, from 1 (said when it cannot apply).
    pub line: usize,
}

/// Why a line was left out.
#[derive(Debug, PartialEq, Eq, Clone)]
pub enum Misread {
    /// Not `Action = ["keys", ...]`: TOML's own words.
    Shape(String),
    /// A key that is not one (`ctrl-shift-yy`, `""`), as written.
    Key(String),
}

/// The modifiers a keystroke may have, and the spellings read as them.
const MODIFIERS: &[(&str, &str)] = &[
    ("ctrl", "ctrl"),
    ("control", "ctrl"),
    ("alt", "alt"),
    ("option", "alt"),
    ("opt", "alt"),
    ("shift", "shift"),
    ("fn", "fn"),
    ("secondary", "secondary"),
    ("cmd", "cmd"),
    ("command", "cmd"),
    ("super", "super"),
    ("win", "win"),
];

/// The keys known by name (one character is a key too), and the spellings read as them.
const NAMES: &[(&str, &str)] = &[
    ("enter", "enter"),
    ("return", "enter"),
    ("tab", "tab"),
    ("space", "space"),
    ("escape", "escape"),
    ("esc", "escape"),
    ("backspace", "backspace"),
    ("delete", "delete"),
    ("del", "delete"),
    ("insert", "insert"),
    ("ins", "insert"),
    ("home", "home"),
    ("end", "end"),
    ("pageup", "pageup"),
    ("pgup", "pageup"),
    ("pagedown", "pagedown"),
    ("pgdn", "pagedown"),
    ("pgdown", "pagedown"),
    ("up", "up"),
    ("down", "down"),
    ("left", "left"),
    ("right", "right"),
    ("menu", "menu"),
    ("back", "back"),
    ("forward", "forward"),
];

/// The entries of `text`, in the file's order, and the lines it could not read (their number,
/// from 1, and why).
pub fn read(text: &str) -> (Vec<Rule>, Vec<(usize, Misread)>) {
    // Owned: the entries and the misread lines, a few dozen at most.
    let (mut rules, mut misread) = (Vec::new(), Vec::new());
    for (at, line) in text.lines().enumerate() {
        let line = line.trim_start_matches('\u{feff}').trim();
        // A comment, a blank line, or a section's title (the file has no sections: any is
        // read through).
        if line.is_empty() || line.starts_with('#') || line.starts_with('[') {
            continue;
        }
        match rule(line, at + 1) {
            Ok(rule) => rules.push(rule),
            Err(why) => misread.push((at + 1, why)),
        }
    }
    (rules, misread)
}

fn rule(line: &str, number: usize) -> Result<Rule, Misread> {
    // Owned: TOML's words, said with the line's number.
    let table = line
        .parse::<toml::Table>()
        .map_err(|e| Misread::Shape(e.message().to_string()))?;
    let mut entries = table.into_iter();
    let (Some((action, value)), None) = (entries.next(), entries.next()) else {
        return Err(Misread::Shape("not one action and its keys".to_string()));
    };
    // One key alone may be written without its brackets.
    let written: Vec<toml::Value> = match value {
        toml::Value::Array(keys) => keys,
        one @ toml::Value::String(_) => vec![one],
        _ => return Err(Misread::Shape("the keys go in [\"...\"]".to_string())),
    };
    // Owned: the keys as GPUI writes them, a few per line.
    let mut keys = Vec::with_capacity(written.len());
    for key in written {
        let toml::Value::String(key) = key else {
            return Err(Misread::Shape("each key is written in quotes".to_string()));
        };
        keys.push(keystrokes(&key).ok_or(Misread::Key(key))?);
    }
    Ok(Rule {
        // Owned: the action's name, outliving the parsed line.
        action: action.trim().to_string(),
        keys,
        line: number,
    })
}

/// Keys as written by people (`Ctrl+Shift+Y`, `esc`), as GPUI writes them (`ctrl-shift-y`,
/// `escape`); None for keys that are not keys.
pub fn keystrokes(written: &str) -> Option<String> {
    let parts: Vec<&str> = written.split_whitespace().collect();
    if parts.is_empty() {
        return None;
    }
    // Owned: each keystroke, then the whole, once per key read.
    let strokes: Option<Vec<String>> = parts.into_iter().map(keystroke).collect();
    strokes.map(|s| s.join(" "))
}

fn keystroke(written: &str) -> Option<String> {
    // Owned: the keystroke in small letters, once per keystroke read.
    let lower = written.to_lowercase();
    // `+` between the keys, as menus write them; `ctrl++`, `ctrl-+` and `ctrl--` end with the
    // plus or the minus key.
    let b = lower.as_bytes();
    let n = b.len();
    let (body, last) = match n >= 2 && b"+-".contains(&b[n - 1]) && b"+-".contains(&b[n - 2]) {
        true => (&lower[..n - 2], Some(&lower[n - 1..])),
        false => (lower.as_str(), None),
    };
    // Collected: the parts, a few, once per keystroke read.
    let mut parts: Vec<&str> = match body.is_empty() {
        true => Vec::new(),
        false => body.split(['-', '+']).collect(),
    };
    match last {
        Some(key) => parts.push(key),
        // A keystroke that is only `+` or `-`: that key.
        None if body.len() == 1 => parts = vec![body],
        None => {}
    }
    let (key, modifiers) = parts.split_last()?;
    // Owned: the keystroke as GPUI writes it.
    let mut out = String::new();
    for modifier in modifiers {
        let (_, as_written) = MODIFIERS.iter().find(|(m, _)| m == modifier)?;
        out.push_str(as_written);
        out.push('-');
    }
    let key = match NAMES.iter().find(|(n, _)| n == key) {
        Some((_, name)) => *name,
        None if key.chars().count() == 1 => key,
        None if function_key(key) => key,
        None => return None,
    };
    out.push_str(key);
    Some(out)
}

/// `f1` to `f35`.
fn function_key(key: &str) -> bool {
    key.strip_prefix('f')
        .and_then(|n| n.parse::<u8>().ok())
        .is_some_and(|n| (1..=35).contains(&n))
}

/// The file as first written: `header` (a few words on its use, in the interface's language,
/// each line a comment), then every action, each line commented out: its name, its keys as the
/// app binds them (none for one without), and what it does where the interface names it.
pub fn template(header: &str, actions: &[(&str, &[String], Option<&str>)]) -> String {
    use std::fmt::Write;
    // Owned: the file's text, written once.
    let mut out = String::from(header);
    out.push('\n');
    for (name, keys, label) in actions {
        // Quoted as TOML quotes strings: a key like `"` or `\` stays one line that reads.
        // Owned: the keys as a TOML array, once per action.
        let keys = toml::Value::Array(keys.iter().cloned().map(toml::Value::String).collect());
        // A component's action (`markdown::CopySelection`) is quoted, as TOML wants.
        let bare = name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-');
        // Owned: the quoted name, for the few actions that need it.
        let name = match bare {
            true => std::borrow::Cow::Borrowed(*name),
            false => std::borrow::Cow::Owned(toml::Value::String((*name).to_string()).to_string()),
        };
        let _ = match label {
            Some(label) => writeln!(out, "# {name} = {keys}  # {label}"),
            None => writeln!(out, "# {name} = {keys}"),
        };
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_line_reads_alone_in_the_files_order_and_one_misread_leaves_the_others() {
        let text = "[keys]\nNewConversation = [\"Ctrl+Shift+Y\", \"esc\"]\n\"f5\" = 3\nOops\nTrashConversation = []\nQuote = \"secondary-q\"\nUndo = [\"ctrl-shift-yy\"]\nRedo = [\"\"]\n";
        let (rules, misread) = read(text);
        assert_eq!(
            rules,
            [
                Rule {
                    action: "NewConversation".into(),
                    keys: vec!["ctrl-shift-y".into(), "escape".into()],
                    line: 2,
                },
                Rule {
                    action: "TrashConversation".into(),
                    keys: Vec::new(),
                    line: 5,
                },
                Rule {
                    action: "Quote".into(),
                    keys: vec!["secondary-q".into()],
                    line: 6,
                },
            ]
        );
        assert_eq!(
            misread.iter().map(|(n, _)| *n).collect::<Vec<_>>(),
            [3, 4, 7, 8]
        );
        assert_eq!(misread[2].1, Misread::Key("ctrl-shift-yy".into()));
        // The spellings people use, read as GPUI writes them.
        for (written, read) in [
            ("ctrl++", "ctrl-+"),
            ("ctrl--", "ctrl--"),
            ("ctrl-+", "ctrl-+"),
            ("Alt+G Alt+P", "alt-g alt-p"),
            ("cmd+return", "cmd-enter"),
            ("F12", "f12"),
            ("-", "-"),
        ] {
            assert_eq!(keystrokes(written).as_deref(), Some(read), "{written}");
        }
        for wrong in ["", "f36", "ctrl-", "hyper-k", "ctrl-shift"] {
            assert_eq!(keystrokes(wrong), None, "{wrong}");
        }
        // The template reads as no entry at all: every line is commented out; uncommented, each
        // line reads back as it was written, a key that needs quoting too.
        let (new, quote) = (["secondary-n".to_string()], ["ctrl-\"".to_string()]);
        let actions: [(&str, &[String], Option<&str>); 4] = [
            ("NewConversation", &new, Some("Nouvelle conversation")),
            ("Quote", &quote, None),
            ("OpenUsage", &[], Some("Usage")),
            ("markdown::CopySelection", &quote, None),
        ];
        let t = template("# header", &actions);
        assert!(t.contains("# NewConversation = [\"secondary-n\"]  # Nouvelle conversation"));
        assert_eq!(read(&t), (Vec::new(), Vec::new()));
        for (name, keys, _) in &actions {
            let line = t.lines().find(|l| l.contains(name)).unwrap();
            let (rules, misread) = read(line.trim_start_matches("# "));
            assert!(misread.is_empty(), "{line}");
            assert_eq!(
                (rules[0].action.as_str(), &rules[0].keys[..]),
                (*name, *keys)
            );
        }
    }
}
