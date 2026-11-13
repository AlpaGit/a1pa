//! Rules added to the shared file (`AGENTS.md`, made when the folder has none), each under its
//! own heading at its end, and taken back by Undo while the file still holds what a1pa wrote
//! (AGENTS.md §3: nothing irreversible, and nothing of the user's lost).

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::{SHARED, ToolRule};

/// What adding rules did, for its Undo: the file, what it held before (None: it did not exist)
/// and what a1pa wrote. Cloned: the notice that offers Undo keeps it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Added {
    pub path: PathBuf,
    pub before: Option<String>,
    pub after: String,
    /// How many rules went in.
    pub rules: usize,
}

/// `text` with `rules` at its end, each under its heading: what a memory says it is about, else
/// its name; a blank line between.
pub fn with_rules(text: &str, rules: &[ToolRule]) -> String {
    // Allocated: the file's new text, once per gesture.
    let mut out = text.trim_end().to_string();
    for rule in rules {
        let heading = rule.heading();
        if !out.is_empty() {
            out.push_str("\n\n");
        }
        // Pushed in place: the text grows once per rule, no copy made.
        out.push_str("## ");
        out.push_str(heading);
        out.push_str("\n\n");
        // Line feeds only: the file's own ends are put back after (`add`).
        out.push_str(&super::lf(rule.text.trim().to_string()));
    }
    out.push('\n');
    out
}

/// Adds `rules` to `folder`'s shared file, its line ends kept as the file has them.
pub fn add(folder: &Path, rules: &[ToolRule]) -> std::io::Result<Added> {
    if rules.is_empty() {
        return Err(std::io::Error::other("no rule to add"));
    }
    // Allocated: the file's path and what it held, kept for the Undo (an instruction file, a
    // few kilobytes).
    let path = folder.join(SHARED);
    let before = match std::fs::read_to_string(&path) {
        Ok(text) => Some(text),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(e) => return Err(e),
    };
    let text = before.as_deref().unwrap_or_default();
    // What is there stays byte for byte; what is added takes the file's own line end (the one
    // most of its lines end with).
    let crlf = text.matches("\r\n").count() * 2 > text.matches('\n').count();
    let mut added = with_rules("", rules);
    if crlf {
        added = added.replace('\n', "\r\n");
    }
    let eol = if crlf { "\r\n" } else { "\n" };
    let kept = text.trim_end_matches(['\n', '\r']);
    // Allocated: the file's new text, once per gesture.
    let after = match kept.is_empty() {
        true => added,
        false => format!("{kept}{eol}{eol}{added}"),
    };
    crate::saver::write_atomic(&path, after.as_bytes())?;
    Ok(Added {
        path,
        before,
        after,
        rules: rules.len(),
    })
}

/// Takes `added` back: the file as it was, while it holds what a1pa wrote; false: it changed
/// since (left as it is, the user's words kept).
pub fn undo(added: &Added) -> std::io::Result<bool> {
    match std::fs::read_to_string(&added.path) {
        Ok(now) if now == added.after => {}
        Ok(_) => return Ok(false),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        Err(e) => return Err(e),
    }
    match &added.before {
        Some(text) => crate::saver::write_atomic(&added.path, text.as_bytes())?,
        None => std::fs::remove_file(&added.path)?,
    }
    Ok(true)
}
