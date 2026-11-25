//! A project's memory joining the store's (docs/CONNECTORS.md §1.2). Claude Code loads its
//! index, `MEMORY.md`, whose lines point to the topic files beside it
//! (`- [Title](file.md)`, then a few words). The account's topic files join like any file; one whose name
//! the store has with other bytes stays beside under the account's name, and its line in the
//! account's index points there first. Then the lines of the account's index that the store's
//! lacks join it, at its end: nothing of the user's is taken out or rewritten, and every memory
//! the account noted stays in what Claude Code loads.

use std::ffi::OsStr;
use std::io::{self, Write};
use std::path::Path;

/// The index Claude Code loads.
const INDEX: &str = "MEMORY.md";

/// Joins memory folder `from` (the account's) into `to` (the store's): its topic files and
/// folders first, then its index, once its lines point where its files went.
pub(super) fn join(from: &Path, to: &Path, tag: &OsStr) -> io::Result<()> {
    let index = from.join(INDEX);
    let mut first: Option<io::Error> = None;
    for entry in std::fs::read_dir(from)?.flatten() {
        let name = entry.file_name();
        if name == INDEX {
            continue;
        }
        let (src, dst) = (entry.path(), to.join(&name));
        let moved = match entry.file_type() {
            Ok(k) if k.is_dir() => super::join_dir(&src, &dst, &name, to, tag),
            Ok(_) => topic(&src, &dst, &name, to, tag, &index),
            Err(e) => Err(e),
        };
        if let Err(e) = moved {
            first.get_or_insert(e);
        }
    }
    if std::fs::symlink_metadata(&index).is_ok()
        && let Err(e) = join_index(&index, &to.join(INDEX), to, tag)
    {
        first.get_or_insert(e);
    }
    first.map_or(Ok(()), Err)
}

/// A topic file: as any file, and when it stays beside the store's under another name, its line
/// in the account's index points there before it goes (a start cut short finds it there).
fn topic(
    src: &Path,
    dst: &Path,
    name: &OsStr,
    to: &Path,
    tag: &OsStr,
    index: &Path,
) -> io::Result<()> {
    match std::fs::hard_link(src, dst) {
        Ok(()) => std::fs::remove_file(src),
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
            if super::same_file(src, dst) {
                return std::fs::remove_file(src);
            }
            let (spot, there) = super::beside(src, to, name, tag)?;
            if let Some(new) = spot.file_name() {
                repoint(index, name, new)?;
            }
            if !there {
                std::fs::hard_link(src, &spot)?;
            }
            std::fs::remove_file(src)
        }
        Err(e) => Err(e),
    }
}

/// The account's index rewritten so that its links to `old` go to `new`; nothing without an
/// index, or without such a link.
fn repoint(index: &Path, old: &OsStr, new: &OsStr) -> io::Result<()> {
    let (Some(old), Some(new)) = (old.to_str(), new.to_str()) else {
        return Ok(());
    };
    let Ok(text) = std::fs::read_to_string(index) else {
        return Ok(());
    };
    // Built once per file renamed: the link as the index writes it, before and after.
    let (from, to) = (format!("]({old})"), format!("]({new})"));
    if !text.contains(&from) {
        return Ok(());
    }
    // The account's own file, written beside and renamed over: never half written.
    let fresh = index.with_extension("md.a1pa-new");
    std::fs::write(&fresh, text.replace(&from, &to))?;
    std::fs::rename(&fresh, index)
}

/// The lines of the account's index `src` that the store's `dst` lacks, added at its end, then
/// `src` goes. A line is there already when the store's has it as it is, or has a line linking
/// the same file. An index the store lacks goes whole; one that is not text stays beside it.
fn join_index(src: &Path, dst: &Path, to: &Path, tag: &OsStr) -> io::Result<()> {
    match std::fs::hard_link(src, dst) {
        Ok(()) => return std::fs::remove_file(src),
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
        Err(e) => return Err(e),
    }
    let (Ok(theirs), Ok(ours)) = (std::fs::read_to_string(dst), std::fs::read_to_string(src))
    else {
        return super::join_file(src, dst, OsStr::new(INDEX), to, tag);
    };
    let has = |line: &str| {
        theirs.lines().any(|l| {
            l.trim_end() == line || link(line).is_some_and(|target| link(l) == Some(target))
        })
    };
    // Built once per index: the lines the store's lacks, in the account's order.
    let mut missing = String::new();
    for line in ours.lines().map(str::trim_end) {
        if line.trim().is_empty() || has(line) || missing.lines().any(|m| m == line) {
            continue;
        }
        missing.push_str(line);
        missing.push('\n');
    }
    if !missing.is_empty() {
        let mut file = std::fs::OpenOptions::new().append(true).open(dst)?;
        if !theirs.is_empty() && !theirs.ends_with('\n') {
            file.write_all(b"\n")?;
        }
        file.write_all(missing.as_bytes())?;
    }
    std::fs::remove_file(src)
}

/// The file a line of an index links to, `[title](file)`; None: no link.
fn link(line: &str) -> Option<&str> {
    let start = line.find("](")? + 2;
    let len = line[start..].find(')')?;
    Some(&line[start..start + len])
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    /// Two indexes that overlap in part, and a topic file of each by one name with other words:
    /// every memory of the account stays in the index Claude Code loads, the user's lines and
    /// files as they were, its own file beside theirs, its line pointing there.
    #[test]
    fn the_accounts_memories_join_the_index_claude_code_loads() {
        let dir = tempfile::tempdir().unwrap();
        let (to, from) = (dir.path().join("store"), dir.path().join("own"));
        fs::create_dir_all(&to).unwrap();
        fs::create_dir_all(&from).unwrap();
        let both = "- [Tabs](tabs.md): tabs, not spaces\n";
        fs::write(
            to.join(INDEX),
            format!("{both}- [Tests](tests.md): the user's"),
        )
        .unwrap();
        fs::write(to.join("tabs.md"), "Tabs.").unwrap();
        fs::write(to.join("tests.md"), "Fast tests.").unwrap();
        let ours = format!(
            "{both}- [Tests](tests.md): the account's\n- [Build](build.md): through the script\n"
        );
        fs::write(from.join(INDEX), ours).unwrap();
        fs::write(from.join("tabs.md"), "Tabs.").unwrap();
        fs::write(from.join("tests.md"), "No sleeps in tests.").unwrap();
        fs::write(from.join("build.md"), "tools/cargo.ps1").unwrap();

        join(&from, &to, OsStr::new("claude-6")).unwrap();
        assert_eq!(
            fs::read_to_string(to.join(INDEX)).unwrap(),
            format!(
                "{both}- [Tests](tests.md): the user's\n\
                 - [Tests](tests.claude-6.md): the account's\n\
                 - [Build](build.md): through the script\n"
            )
        );
        let read = |name: &str| fs::read_to_string(to.join(name)).unwrap();
        assert_eq!(read("tests.md"), "Fast tests.");
        assert_eq!(read("tests.claude-6.md"), "No sleeps in tests.");
        assert_eq!(read("build.md"), "tools/cargo.ps1");
        assert_eq!(read("tabs.md"), "Tabs.");
        assert!(!to.join("tabs.claude-6.md").exists(), "the same file, once");
        assert_eq!(fs::read_dir(&from).unwrap().count(), 0);
    }
}
