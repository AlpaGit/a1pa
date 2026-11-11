//! The user's prompt templates: a Markdown file each, `<name>.md`, in the `commands` folder next
//! to a1pa's config file, and for a conversation linked to folders, in each folder's
//! `.a1pa/commands` (a folder's wins over the config's of the same name). Read where they are at
//! each use: one written or changed is there at once, with nothing to reload.
//!
//! A file may start with a header between two `---` lines, `description:` (what the list says)
//! and `model:` (the model the message asks for). In its words, `$ARGUMENTS` stands for all the
//! words typed after the command, `$1`, `$2` and so on for each of them.

use std::path::{Path, PathBuf};

/// A template, read (cloned with the list a front end keeps; sent whole to a client).
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Template {
    /// Its file's name without `.md`, lowercase: what is typed after `/`.
    pub name: String,
    /// What the list says of it: its description, else its first line.
    pub about: String,
    /// The model it asks for, if any.
    pub model: Option<String>,
    pub body: String,
}

impl Template {
    /// Its words with `words` (what is typed after it) put in.
    pub fn expand(&self, words: &str) -> String {
        // Allocated: the words typed, a handful, once per template sent.
        let parts: Vec<&str> = words.split_whitespace().collect();
        // Allocated: the message, once per template sent.
        let mut out = String::with_capacity(self.body.len() + words.len());
        let mut rest = self.body.as_str();
        while let Some(at) = rest.find('$') {
            out.push_str(&rest[..at]);
            let after = &rest[at + 1..];
            if let Some(tail) = after.strip_prefix("ARGUMENTS") {
                out.push_str(words);
                rest = tail;
                continue;
            }
            let digits = after.bytes().take_while(u8::is_ascii_digit).count();
            match after[..digits].parse::<usize>() {
                Ok(n) if n > 0 => {
                    out.push_str(parts.get(n - 1).copied().unwrap_or(""));
                    rest = &after[digits..];
                }
                // A `$` of another kind (`$HOME`, a price) stays as written.
                _ => {
                    out.push('$');
                    rest = after;
                }
            }
        }
        out.push_str(rest);
        out
    }
}

/// The templates in `config_dir/commands`, then in each folder's `.a1pa/commands` (a later one
/// of the same name takes the earlier one's place), by name. A file that does not read, or whose
/// name is not a word of letters, digits, `-` and `_`, is passed over.
pub fn templates(config_dir: &Path, folders: &[PathBuf]) -> Vec<Template> {
    // Allocated: the list, a few dozen at most, once per key typed after `/` or per message sent.
    let mut out: Vec<Template> = Vec::new();
    let dirs = std::iter::once(config_dir.join("commands"))
        .chain(folders.iter().map(|f| f.join(".a1pa").join("commands")));
    for dir in dirs {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for path in entries.flatten().map(|e| e.path()) {
            let Some(t) = read(&path) else { continue };
            match out.iter_mut().find(|o| o.name == t.name) {
                Some(o) => *o = t,
                None => out.push(t),
            }
        }
    }
    out.sort_by(|a, b| a.name.cmp(&b.name));
    out
}

/// The templates for a1pa's config file `config` (they are in `commands` beside it) and a
/// conversation's `folders`.
pub fn of(config: &Path, folders: &[PathBuf]) -> Vec<Template> {
    templates(config.parent().unwrap_or(Path::new(".")), folders)
}

/// The pick for a template's model (`opus`, `claude-opus-5-5`), in a conversation on `current`:
/// on its connector when it offers that model (by its id or an alias, case aside), else on the
/// first other connector that offers it; the conversation's choice as it is when it runs on that
/// model already, else the model as it runs by default (an effort or a speed of another model
/// may not be one of it). None: no connector offers it, and the conversation's model stays.
pub fn pick_for(
    model: &str,
    current: Option<&alpaa_core::Pick>,
    connectors: &[crate::ConnectorView],
) -> Option<alpaa_core::Pick> {
    let mine = |v: &&crate::ConnectorView| current.is_some_and(|p| p.connector == v.config.id);
    let ordered = connectors
        .iter()
        .filter(mine)
        .chain(connectors.iter().filter(|v| !mine(v)));
    for view in ordered {
        let offering = crate::connect::Offering::of(view);
        let Some(found) = offering
            .models()
            .into_iter()
            .find(|m| m.eq_ignore_ascii_case(model) || offering.same(m, model))
        else {
            continue;
        };
        let pick = match current.filter(|p| p.connector == view.config.id) {
            // Copied: the conversation's choice as it is, its model already that one.
            Some(p) if offering.same(&p.model, found) => p.clone(),
            _ => alpaa_core::Pick {
                // Copied: the pick owns its names.
                connector: view.config.id.clone(),
                model: found.to_string(),
                effort: None,
                speed: None,
            },
        };
        return Some(pick);
    }
    None
}

/// The template in file `path`, if it is one.
fn read(path: &Path) -> Option<Template> {
    if path
        .extension()
        .is_none_or(|e| !e.eq_ignore_ascii_case("md"))
    {
        return None;
    }
    let stem = path.file_stem()?.to_str()?;
    let word = |c: char| c.is_ascii_alphanumeric() || c == '-' || c == '_';
    if stem.is_empty() || !stem.chars().all(word) || super::Cmd::named(stem).is_some() {
        return None;
    }
    // Allocated: the file's words, a template being a few lines.
    let text = std::fs::read_to_string(path).ok()?;
    let (head, body) = split_head(&text);
    let field = |key: &str| {
        head.lines()
            .find_map(|l| l.strip_prefix(key)?.strip_prefix(':'))
            .map(|v| v.trim().trim_matches('"').to_string())
            .filter(|v| !v.is_empty())
    };
    let body = body.trim();
    let about = field("description")
        .or_else(|| body.lines().next().map(|l| l.trim().to_string()))
        .unwrap_or_default();
    Some(Template {
        name: stem.to_ascii_lowercase(),
        about,
        model: field("model"),
        // Allocated: the template keeps its words.
        body: body.to_string(),
    })
}

/// A file's header between two `---` lines at its start, and the rest; no header: "" and all.
fn split_head(text: &str) -> (&str, &str) {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let Some(rest) = text
        .strip_prefix("---\n")
        .or_else(|| text.strip_prefix("---\r\n"))
    else {
        return ("", text);
    };
    match rest.find("\n---") {
        Some(end) => {
            let after = &rest[end + 4..];
            let body = after.split_once('\n').map_or("", |(_, b)| b);
            (&rest[..end], body)
        }
        None => ("", text),
    }
}
