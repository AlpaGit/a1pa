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

/// `text` as the file `path`, written beside it then moved in place: a crash or a full disk
/// never leaves half of the user's lines, and a reading never meets half a file.
pub fn save(path: &std::path::Path, text: &str) -> std::io::Result<()> {
    crate::saver::write_atomic(path, text.as_bytes())
}

/// One entry of the file.
#[derive(Debug, PartialEq, Eq)]
pub struct Rule {
    /// The action, by its name (`NewConversation`, or `markdown::CopySelection` for one of a
    /// component's; a1pa's own written `a1pa::NewConversation` reads without its namespace).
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
    // A1pa's own actions are named without their namespace: written with it, the same action.
    let action = action.trim();
    let action = action.strip_prefix("a1pa::").unwrap_or(action);
    Ok(Rule {
        // Owned: the action's name, outliving the parsed line.
        action: action.to_string(),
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

/// Whether `key` (as GPUI names it) is a function key, `f1` to `f35`: it types nothing, alone it
/// is a shortcut.
pub fn function_key(key: &str) -> bool {
    key.strip_prefix('f')
        // Its number as GPUI writes it: digits alone, no leading zero (`f01` is no key).
        .filter(|n| !n.starts_with('0') && n.bytes().all(|b| b.is_ascii_digit()))
        .and_then(|n| n.parse::<u8>().ok())
        .is_some_and(|n| (1..=35).contains(&n))
}

/// A line of the file as first written.
pub enum Line<'a> {
    /// The title of the actions below it, in the interface's language.
    Title(&'a str),
    /// An action: its name, its keys as the app binds them (none for one without), and what it
    /// does where the interface names it.
    Action(&'a str, &'a [String], Option<&'a str>),
}

/// The file as first written: `header` (a few words on its use, in the interface's language,
/// each line a comment), then every action, each line commented out, under the titles of their
/// topics.
pub fn template(header: &str, lines: &[Line]) -> String {
    use std::fmt::Write;
    // Owned: the file's text, written once.
    let mut out = String::from(header);
    if !out.ends_with('\n') {
        out.push('\n');
    }
    for line in lines {
        let _ = match line {
            Line::Title(title) => writeln!(out, "\n# {title}"),
            Line::Action(name, keys, label) => {
                let entry = entry(name, keys);
                match label {
                    Some(label) => writeln!(out, "# {entry}  # {label}"),
                    None => writeln!(out, "# {entry}"),
                }
            }
        };
    }
    out
}

/// An action and its keys as a line of the file: `NewConversation = ["secondary-n"]`.
fn entry(name: &str, keys: &[String]) -> String {
    // Quoted as TOML quotes strings: a key like `"` or `\` stays one line that reads.
    // Owned: the keys as a TOML array, once per line written.
    let keys = toml::Value::Array(keys.iter().cloned().map(toml::Value::String).collect());
    // A component's action (`markdown::CopySelection`) is quoted, as TOML wants.
    let bare = name
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-');
    match bare {
        true => format!("{name} = {keys}"),
        // Owned: the quoted name, for the few actions that need it.
        false => format!("{} = {keys}", toml::Value::String(name.to_string())),
    }
}

/// `text` (the file as it stands, empty when there is none) with action `action`'s keys set to
/// `keys` (empty: no key at all), or given back to a1pa (None: its lines taken out, `ours`
/// being a1pa's keys for it). Everything else stays as written, line endings too: comments,
/// blank lines, the other actions, a line that does not read. The action's line takes the place
/// of its first line, else of its line commented out as the file is first written (`# ` and the
/// entry, every action listed so), else goes at the end; later lines of the action, which would
/// apply over it, are taken out. Given back, a line that holds the template's words after it
/// becomes the template's line again, a1pa's keys commented out in its place: the action stays
/// under its topic, and a later change finds it there (never an example of the file's head).
pub fn set(text: &str, action: &str, keys: Option<&[String]>, ours: &[String]) -> String {
    let names = |line: &str| names_action(line, action);
    // The action's line commented out as the file is first written (`# NewConversation = ...`,
    // the template's words after it or not); the head's examples are indented further.
    let commented = |line: &str| {
        line.trim()
            .strip_prefix("# ")
            .is_some_and(|rest| !rest.starts_with(char::is_whitespace) && names(rest))
    };
    // A line added at the end ends as the file's lines do.
    let ending = if text.contains("\r\n") { "\r\n" } else { "\n" };
    // Owned: the lines as they are written, ending included, a few hundred at most; and which
    // are the action's, each line read once.
    let lines: Vec<&str> = text.split_inclusive('\n').collect();
    let named: Vec<bool> = lines.iter().map(|l| names(l)).collect();
    let at = named.iter().position(|n| *n).or_else(|| {
        // Only while no line names the action: a commented one is the user's own note then. The
        // last one: the file's head shows an action or two as examples, above their own lines.
        lines.iter().rposition(|l| commented(l))
    });
    // Owned: the file's new text, once per change.
    let mut out = String::with_capacity(text.len() + 64);
    let new = |line: &str| {
        let keys = keys?;
        let ending = &line[line.trim_end_matches(['\r', '\n']).len()..];
        // The words after it (the template's, or the user's own), kept.
        let body = line.trim();
        let body = body.strip_prefix('#').map_or(body, str::trim_start);
        // Allocated: the line, once per change.
        Some(match comment_of(body) {
            Some(note) => format!("{}  # {note}{ending}", entry(action, keys)),
            None => format!("{}{ending}", entry(action, keys)),
        })
    };
    // Given back: a line with the template's words after it is the template's line again.
    let first_written = |line: &str| {
        let ending = &line[line.trim_end_matches(['\r', '\n']).len()..];
        // Allocated: the line, once per change.
        comment_of(line.trim()).map(|note| format!("# {}  # {note}{ending}", entry(action, ours)))
    };
    for (k, (line, named)) in lines.iter().zip(&named).enumerate() {
        if Some(k) == at {
            match new(line) {
                Some(new) => out.push_str(&new),
                // Given back: its line goes, or turns back into the template's; a commented one
                // stays as it was.
                None if *named => {
                    if let Some(again) = first_written(line) {
                        out.push_str(&again);
                    }
                }
                None => out.push_str(line),
            }
        } else if !named {
            out.push_str(line);
        }
    }
    if at.is_none()
        && let Some(keys) = keys
    {
        if !out.is_empty() && !out.ends_with('\n') {
            out.push_str(ending);
        }
        out.push_str(&entry(action, keys));
        out.push_str(ending);
    }
    out
}

/// Whether `line` is action `action`'s entry, by its name alone, what comes before its `=` (a1pa's
/// own written with their namespace too), whether its keys read or not: keys that do not read,
/// or a value that is no TOML (`NewConversation = ctrl-shift-y`), still make that action's line,
/// the one a change takes the place of.
fn names_action(line: &str, action: &str) -> bool {
    let line = line.trim_start_matches('\u{feff}').trim();
    // A comment, a blank line or a section's title names none.
    if line.is_empty() || line.starts_with('#') || line.starts_with('[') {
        return false;
    }
    let Some(eq) = outside_quotes(line, '=') else {
        return false;
    };
    let name = line[..eq].trim();
    let bare = !name.is_empty()
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-');
    // A quoted name, as TOML reads it. Allocated: a probe line and the name, once per quoted
    // name read.
    let quoted = (!bare)
        .then(|| format!("{name} = 0").parse::<toml::Table>().ok())
        .flatten()
        .filter(|t| t.len() == 1)
        .and_then(|t| t.into_iter().next())
        .map(|(name, _)| name);
    let name = match &quoted {
        Some(name) => name.trim(),
        None if bare => name,
        None => return false,
    };
    name.strip_prefix("a1pa::").unwrap_or(name) == action
}

/// Where `mark` first stands in an entry's line out of its quoted strings.
fn outside_quotes(entry: &str, mark: char) -> Option<usize> {
    let mut quote: Option<char> = None;
    let mut escaped = false;
    for (at, c) in entry.char_indices() {
        match quote {
            Some('"') if escaped => escaped = false,
            Some('"') if c == '\\' => escaped = true,
            Some(q) if c == q => quote = None,
            Some(_) => {}
            None if c == '"' || c == '\'' => quote = Some(c),
            None if c == mark => return Some(at),
            None => {}
        }
    }
    None
}

/// The words after an entry's comment mark (`# ...`, out of its quoted keys), trimmed; None
/// without any.
fn comment_of(entry: &str) -> Option<&str> {
    let at = outside_quotes(entry, '#')?;
    Some(entry[at + 1..].trim()).filter(|n| !n.is_empty())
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
        for wrong in ["", "f36", "f01", "ctrl-", "hyper-k", "ctrl-shift"] {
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
        let mut lines = vec![Line::Title("Conversations")];
        lines.extend(actions.iter().map(|(n, k, l)| Line::Action(n, k, *l)));
        // The file's head shows an example of an action, above its own line.
        let head = "# header\n#   NewConversation = [\"ctrl-shift-y\"]";
        let t = template(head, &lines);
        let set_in = |text: &str, keys: Option<&[String]>| set(text, "NewConversation", keys, &new);
        // Set where the template lists it, its words kept; then again in place; then given
        // back, the line gone and the others as they were.
        let one = set_in(&t, Some(&["ctrl-shift-y".to_string()]));
        assert!(
            one.contains("\nNewConversation = [\"ctrl-shift-y\"]  # Nouvelle conversation\n"),
            "{one}"
        );
        assert_eq!(one.lines().count(), t.lines().count());
        assert!(
            one.contains("#   NewConversation = [\"ctrl-shift-y\"]"),
            "the head's example stays"
        );
        let none = set_in(&one, Some(&[]));
        assert!(none.contains("\nNewConversation = []  # Nouvelle conversation\n"));
        assert_eq!(
            read(&none).0[0].keys,
            Vec::<String>::new(),
            "no key at all reads back"
        );
        // Given back: the template's line again, a1pa's keys commented out; changed again, in
        // the same place, the head's example as it was.
        let back = set_in(&none, None);
        assert_eq!(back, t);
        let again = set_in(&back, Some(&["f4".to_string()]));
        assert_eq!(again, one.replace("ctrl-shift-y\"]  #", "f4\"]  #"));
        // A function key by its number as GPUI writes it.
        assert!(function_key("f1") && function_key("f35"));
        assert!(!function_key("f01") && !function_key("f+1") && !function_key("f36"));
        // A line whose keys, or value, do not read is still the action's: the change takes its
        // place.
        assert_eq!(
            set_in(
                "NewConversation = ctrl-shift-y\n",
                Some(&["f2".to_string()])
            ),
            "NewConversation = [\"f2\"]\n"
        );
        let fixed = set_in(
            "NewConversation = [\"ctrl-shift-yy\"]\n",
            Some(&["f2".to_string()]),
        );
        assert_eq!(fixed, "NewConversation = [\"f2\"]\n");
        assert!(read(&fixed).1.is_empty());
        // The user's own comment, after one space, stays; a line added to a CRLF file ends so.
        assert_eq!(
            set_in(
                "NewConversation = [\"f1\"] # mine\n",
                Some(&["f2".to_string()])
            ),
            "NewConversation = [\"f2\"]  # mine\n"
        );
        assert_eq!(
            set_in("Undo = []\r\n", Some(&[])),
            "Undo = []\r\nNewConversation = []\r\n"
        );
        // Written with a1pa's namespace, the same action.
        assert_eq!(
            set_in(
                "\"a1pa::NewConversation\" = [\"f1\"]\n",
                Some(&["f2".to_string()])
            ),
            "NewConversation = [\"f2\"]\n"
        );
        // A file of the user's own: a later line of the action goes, the rest stays byte for
        // byte (a line that does not read, a CRLF ending); none at all: the line is added.
        let own =
            "Undo = [\"f9\"]\r\nNewConversation = [\"f1\"]\r\nOops\nNewConversation = [\"f2\"]";
        assert_eq!(
            set_in(own, Some(&["f3".to_string()])),
            "Undo = [\"f9\"]\r\nNewConversation = [\"f3\"]\r\nOops\n"
        );
        assert_eq!(
            set_in("Undo = []", Some(&[])),
            "Undo = []\nNewConversation = []\n"
        );
        assert_eq!(set_in("", None), "");
        // A file saved with a byte order mark: its first line is still the action's.
        assert_eq!(set_in("\u{feff}NewConversation = [\"f1\"]\n", None), "");
        assert!(t.contains("# NewConversation = [\"secondary-n\"]  # Nouvelle conversation"));
        assert_eq!(read(&t), (Vec::new(), Vec::new()));
        for (name, keys, _) in &actions {
            let line = t.lines().rfind(|l| l.contains(name)).unwrap();
            let (rules, misread) = read(line.trim_start_matches("# "));
            assert!(misread.is_empty(), "{line}");
            assert_eq!(
                (rules[0].action.as_str(), &rules[0].keys[..]),
                (*name, *keys)
            );
        }
    }
}
