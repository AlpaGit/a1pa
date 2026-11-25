//! An account's own Claude Code sessions joining the store all Claude accounts share
//! (docs/CONNECTORS.md §1.2): the user's `projects`, where Claude Code keeps each session
//! (`<project>/<id>.jsonl`, and `<project>/<id>/`). An account whose folder held sessions of its
//! own before they were shared moves them there once, then its `projects` becomes a link to the
//! store, like an account's that never had any (`CLAUDE_SESSIONS`). A session then never moves
//! again: every account finds it in the one place it has.
//!
//! The move runs while no Claude Code works in the account's folder (a1pa alone writes there,
//! and joins at its start, before any call; one Claude Code still alive, as its own
//! `sessions/<pid>.json` says, leaves the account for the next start). Nothing is replaced: a
//! file goes by a link made where none is, then the old name goes; one whose name the store has
//! already stays beside it under the account's name, and a project's memory index gains the
//! account's lines it lacks (`memory`). A start cut short leaves a move the next one finishes:
//! what moved is in the store, what did not is still the account's.

use std::ffi::{OsStr, OsString};
use std::io;
use std::path::Path;

use super::{is_junction, link_dir, same};

mod memory;

/// What became of an account's own Claude Code sessions.
#[derive(Debug, PartialEq, Eq)]
pub enum Joined {
    /// Its `projects` is the shared store: a link to it, or the user's own folder.
    Shared,
    /// It has none of its own yet: its first call links it (`CLAUDE_SESSIONS`).
    Nothing,
    /// A Claude Code still runs in its folder: left as it is, for the next start.
    Busy,
}

/// Moves the Claude Code sessions of account folder `home` into the store of user folder
/// `user` (its `projects`), then links `home`'s to it. An entry that cannot move (another disk,
/// a file held open) stays the account's, with the first error; the next start goes on.
pub fn join_claude_sessions(user: &Path, home: &Path) -> io::Result<Joined> {
    if same(user, home) {
        return Ok(Joined::Shared);
    }
    let (store, own) = (user.join("projects"), home.join("projects"));
    match std::fs::symlink_metadata(&own) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Joined::Nothing),
        Err(e) => return Err(e),
        Ok(m) if m.file_type().is_symlink() || is_junction(&own) => return Ok(Joined::Shared),
        Ok(m) if !m.is_dir() => return Ok(Joined::Nothing),
        Ok(_) => {}
    }
    if alive_in(home) {
        return Ok(Joined::Busy);
    }
    std::fs::create_dir_all(&store)?;
    // The account's name, for what the store already has under the same name.
    let tag = home.file_name().unwrap_or(OsStr::new("account"));
    join(&own, &store, tag)?;
    std::fs::remove_dir(&own)?;
    link_dir(&store, &own)?;
    Ok(Joined::Shared)
}

/// Whether a Claude Code runs in account folder `home`, as it says itself: one file per running
/// session, `sessions/<pid>.json`, whose process is alive.
fn alive_in(home: &Path) -> bool {
    let Ok(entries) = std::fs::read_dir(home.join("sessions")) else {
        return false;
    };
    // Read once, and only when the folder has such files: a few hundred ids.
    let mut running: Option<Vec<u32>> = None;
    entries.flatten().any(|e| {
        let name = e.file_name();
        let Some(pid) = Path::new(&name)
            .file_stem()
            .and_then(OsStr::to_str)
            .and_then(|s| s.parse::<u32>().ok())
            .filter(|_| name.to_string_lossy().ends_with(".json"))
        else {
            return false;
        };
        running
            .get_or_insert_with(crate::platform::running)
            .contains(&pid)
    })
}

/// Moves every entry of folder `from` into folder `to`, never over one there: a folder `to`
/// lacks goes whole, one it has too is joined entry by entry, a file it has under the same name
/// stays beside it under `tag`'s name. `from` is left empty, or with what could not move.
fn join(from: &Path, to: &Path, tag: &OsStr) -> io::Result<()> {
    let mut first: Option<io::Error> = None;
    for entry in std::fs::read_dir(from)?.flatten() {
        let (name, src) = (entry.file_name(), entry.path());
        let dst = to.join(&name);
        let kind = match entry.file_type() {
            Ok(k) => k,
            Err(e) => {
                first.get_or_insert(e);
                continue;
            }
        };
        let moved = if kind.is_dir() {
            join_dir(&src, &dst, &name, to, tag)
        } else {
            join_file(&src, &dst, &name, to, tag)
        };
        if let Err(e) = moved {
            first.get_or_insert(e);
        }
    }
    first.map_or(Ok(()), Err)
}

fn join_dir(src: &Path, dst: &Path, name: &OsStr, to: &Path, tag: &OsStr) -> io::Result<()> {
    match std::fs::symlink_metadata(dst) {
        // A folder the store lacks goes whole (a folder is never renamed over another).
        Err(e) if e.kind() == io::ErrorKind::NotFound => std::fs::rename(src, dst),
        Err(e) => Err(e),
        Ok(m) if m.is_dir() => {
            match name == "memory" {
                true => memory::join(src, dst, tag)?,
                false => join(src, dst, tag)?,
            }
            std::fs::remove_dir(src)
        }
        // A file by that name: the folder beside it, under the account's name.
        Ok(_) => std::fs::rename(src, beside(src, to, name, tag)?.0),
    }
}

fn join_file(src: &Path, dst: &Path, name: &OsStr, to: &Path, tag: &OsStr) -> io::Result<()> {
    match std::fs::hard_link(src, dst) {
        Ok(()) => std::fs::remove_file(src),
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
            // The same file already (a start cut short between the link and the removal).
            if same_file(src, dst) {
                return std::fs::remove_file(src);
            }
            let (spot, there) = beside(src, to, name, tag)?;
            if !there {
                std::fs::hard_link(src, &spot)?;
            }
            std::fs::remove_file(src)
        }
        Err(e) => Err(e),
    }
}

/// Whether two names hold the same bytes (a link made, its old name not yet gone): only then
/// does the account's name go without a copy beside.
fn same_file(a: &Path, b: &Path) -> bool {
    let len = |p: &Path| std::fs::metadata(p).map(|m| m.len()).ok();
    if len(a).is_none() || len(a) != len(b) {
        return false;
    }
    // Read whole, both: only for a name the store already has, once per such file.
    match (std::fs::read(a), std::fs::read(b)) {
        (Ok(x), Ok(y)) => x == y,
        _ => false,
    }
}

/// Where `src` goes in `to` when `to` has another `name`: the first `<stem>.<tag><ext>` (then a
/// number after the tag) that is free, or that holds `src`'s bytes already (a start cut short
/// after the link). Answers it, and whether it is there already.
fn beside(
    src: &Path,
    to: &Path,
    name: &OsStr,
    tag: &OsStr,
) -> io::Result<(std::path::PathBuf, bool)> {
    let path = Path::new(name);
    let stem = path.file_stem().unwrap_or(name);
    for n in 1..1000u32 {
        // Built per try: a name, rarely more than one.
        let mut free = OsString::from(stem);
        free.push(".");
        free.push(tag);
        if n > 1 {
            free.push(format!("-{n}"));
        }
        if let Some(ext) = path.extension() {
            free.push(".");
            free.push(ext);
        }
        let candidate = to.join(free);
        if std::fs::symlink_metadata(&candidate).is_err() {
            return Ok((candidate, false));
        }
        if same_file(src, &candidate) {
            return Ok((candidate, true));
        }
    }
    Err(io::Error::other("no free name"))
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::PathBuf;

    use super::*;

    fn write(path: PathBuf, text: &str) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    fn read(path: PathBuf) -> Option<String> {
        fs::read_to_string(path).ok()
    }

    /// An account's own sessions join the store whole: a session and its folder, and a project
    /// the store lacks. Its `projects` is then the store.
    #[test]
    fn an_accounts_own_sessions_join_the_store() {
        let dir = tempfile::tempdir().unwrap();
        let (user, home) = (dir.path().join("user"), dir.path().join("claude-2"));
        let (store, own) = (user.join("projects"), home.join("projects"));
        write(store.join("D--work").join("a.jsonl"), "theirs\n");
        write(own.join("D--work").join("b.jsonl"), "its own\n");
        write(own.join("D--work/b/subagents/s.jsonl"), "sub\n");
        write(own.join("D--other").join("c.jsonl"), "other\n");

        assert_eq!(join_claude_sessions(&user, &home).unwrap(), Joined::Shared);
        assert_eq!(
            read(store.join("D--work/b.jsonl")).as_deref(),
            Some("its own\n")
        );
        assert_eq!(
            read(store.join("D--work/b/subagents/s.jsonl")).as_deref(),
            Some("sub\n")
        );
        assert_eq!(
            read(store.join("D--other/c.jsonl")).as_deref(),
            Some("other\n")
        );
        // Through the account's folder, every session of the store.
        assert_eq!(
            read(own.join("D--work/a.jsonl")).as_deref(),
            Some("theirs\n")
        );
        assert_eq!(join_claude_sessions(&user, &home).unwrap(), Joined::Shared);
    }

    /// A start cut short mid-move: the next one finishes it, a file linked but not yet removed
    /// kept once, never twice.
    #[test]
    fn a_move_cut_short_is_finished_by_the_next_start() {
        let dir = tempfile::tempdir().unwrap();
        let (user, home) = (dir.path().join("user"), dir.path().join("claude-3"));
        let (store, own) = (user.join("projects"), home.join("projects"));
        write(own.join("D--work").join("b.jsonl"), "half\n");
        fs::create_dir_all(store.join("D--work")).unwrap();
        fs::hard_link(own.join("D--work/b.jsonl"), store.join("D--work/b.jsonl")).unwrap();
        write(own.join("D--late").join("c.jsonl"), "not yet\n");

        assert_eq!(join_claude_sessions(&user, &home).unwrap(), Joined::Shared);
        let names: Vec<_> = fs::read_dir(store.join("D--work"))
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        assert_eq!(names, ["b.jsonl"]);
        assert_eq!(
            read(store.join("D--late/c.jsonl")).as_deref(),
            Some("not yet\n")
        );
    }

    /// A Claude Code still running in the account's folder: nothing moves until the next start.
    #[test]
    fn an_account_with_a_live_claude_code_waits() {
        let dir = tempfile::tempdir().unwrap();
        let (user, home) = (dir.path().join("user"), dir.path().join("claude-4"));
        let own = home.join("projects");
        write(own.join("D--work").join("b.jsonl"), "running\n");
        write(
            home.join("sessions")
                .join(format!("{}.json", std::process::id())),
            "{}",
        );

        assert_eq!(join_claude_sessions(&user, &home).unwrap(), Joined::Busy);
        assert!(
            !is_junction(&own) && !fs::symlink_metadata(&own).unwrap().file_type().is_symlink()
        );
        assert_eq!(
            read(own.join("D--work/b.jsonl")).as_deref(),
            Some("running\n")
        );
        assert!(!user.join("projects").exists());
    }
}
