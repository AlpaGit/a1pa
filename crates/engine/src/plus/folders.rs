//! The folders a conversation can be set to work in, as the folder chip's menu lists them: those
//! of the other conversations, the most recently active first, read from the list each interface
//! has already (no file of its own: AGENTS.md §1, every byte justified).

use std::path::{Path, PathBuf};

use crate::conversations::Meta;

/// Folders shown at most among the recent ones.
pub const RECENT: usize = 6;

/// The folders of `list`'s conversations (not in the trash), the most recently active first,
/// then those a CLI last worked in (`worked`, `import::worked`), each once, `linked` (the
/// conversation's own) left out; `RECENT` at most. A folder within a conversation's working copy
/// is listed as its repository's (`copies::outside`): the copy is that conversation's alone.
pub fn recent(list: &[Meta], linked: &[PathBuf], worked: &[PathBuf]) -> Vec<PathBuf> {
    // Borrowed: the list's metas, ordered by their last activity, a few hundred at most.
    let mut metas: Vec<&Meta> = list.iter().filter(|m| m.trashed.is_none()).collect();
    metas.sort_by_key(|m| std::cmp::Reverse(m.updated));
    // Allocated: the folders handed out, six at most.
    let mut out: Vec<PathBuf> = Vec::with_capacity(RECENT);
    // A copy's folders as its repository's, the conversation's own too: its repository is how
    // the conversation leaves its copy.
    for m in metas {
        for f in &m.folders {
            push(&mut out, linked, m.in_copy(), f);
        }
    }
    for f in worked {
        push(&mut out, linked, None, f);
    }
    out
}

/// `folder` (as its repository's when it is in `copy`) put after `out`'s, unless `linked` has it,
/// `out` has it already or is full.
fn push(
    out: &mut Vec<PathBuf>,
    linked: &[PathBuf],
    copy: Option<&crate::copies::WorkCopy>,
    f: &Path,
) {
    if out.len() == RECENT {
        return;
    }
    // Copied: the menu keeps the path it acts on (six at most).
    let folder = copy
        .and_then(|c| crate::copies::in_repo(f, c))
        .unwrap_or_else(|| f.to_path_buf());
    if !linked.contains(&folder) && !out.contains(&folder) {
        out.push(folder);
    }
}

/// A folder's name as the chip and the menu show it: its last part, else the whole path (a
/// drive's root).
pub fn name(folder: &Path) -> String {
    // Owned: a short name, drawn where it is made.
    folder
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| folder.to_string_lossy().into_owned())
}

/// The chip's words for `folders`: the first one's name, "+1" and the like for the others;
/// "No folder" for none.
pub fn chip(folders: &[PathBuf]) -> (String, Option<String>) {
    match folders.split_first() {
        None => (super::folder_none().to_string(), None),
        Some((first, rest)) => (
            name(first),
            (!rest.is_empty())
                .then(|| super::folder_more().replace("{n}", &rest.len().to_string())),
        ),
    }
}

/// The list an Undo puts back: `now` (what the conversation works in at that moment, which
/// another interface may have changed meanwhile) with `gone` back at its place in `before`, and
/// `by`, the folder that took its place, taken out only while it is still the first. Nothing
/// added meanwhile is dropped.
pub fn restored(
    now: &[PathBuf],
    before: &[PathBuf],
    gone: &Path,
    by: Option<&Path>,
) -> Vec<PathBuf> {
    // Allocated: the list handed to the engine, a few paths.
    let mut out: Vec<PathBuf> = now.to_vec();
    if let Some(by) = by
        && out.first().is_some_and(|f| f == by)
        && !before.iter().any(|f| f == by)
    {
        out.remove(0);
    }
    if !out.iter().any(|f| f == gone) {
        // Its place before; first when the event did not list it (the folder shown, untied).
        let at = before
            .iter()
            .position(|f| f == gone)
            .unwrap_or(0)
            .min(out.len());
        out.insert(at, gone.to_path_buf());
    }
    out
}

/// A folder's path as typed where no picker is (the terminal): `~` for the home folder, a
/// relative path from `cwd`. Whether it is a folder is the caller's to check (the disk).
pub fn typed(text: &str, home: Option<&Path>, cwd: &Path) -> Option<PathBuf> {
    let text = text.trim();
    if text.is_empty() {
        return None;
    }
    let path = match (text.strip_prefix('~'), home) {
        (Some(rest), Some(home)) if rest.is_empty() || rest.starts_with(['/', '\\']) => {
            home.join(rest.trim_start_matches(['/', '\\']))
        }
        _ => PathBuf::from(text),
    };
    Some(if path.is_absolute() {
        path
    } else {
        cwd.join(path)
    })
}

/// `typed` from where this process runs, with this user's home folder: a folder of this PC,
/// when it is one.
pub fn typed_here(text: &str) -> Option<PathBuf> {
    let home = directories::BaseDirs::new();
    // An unknown working folder leaves a relative path as typed: it is then no folder here.
    let cwd = std::env::current_dir().unwrap_or_default();
    typed(text, home.as_ref().map(|h| h.home_dir()), &cwd).filter(|p| p.is_dir())
}

/// `folders` once the conversation works in `folder` (the chip's "choose"): one of them comes
/// first, the others kept in their order; another takes the first one's place, the others
/// kept beside it.
pub fn chosen(folders: &[PathBuf], folder: PathBuf) -> Vec<PathBuf> {
    let skip = usize::from(!folders.contains(&folder));
    // Allocated: the new list, a few paths.
    let mut out = vec![folder];
    for f in folders.iter().skip(skip) {
        if !out.contains(f) {
            // Copied: the list handed to the engine owns its paths.
            out.push(f.clone());
        }
    }
    out
}
