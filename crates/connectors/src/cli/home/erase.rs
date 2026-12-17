//! Claude Code sessions of a1pa's conversations deleted for good (the engine's `purge`): each one
//! is `<project>/<id>.jsonl` in a `projects` folder, with `<project>/<id>/` beside it (its
//! sub-agents, its tool results), in whatever project folder Claude Code put it.

use std::collections::HashSet;
use std::io;
use std::path::Path;

/// Erases the sessions `ids` from Claude Code's `projects` folder: their log and their folder,
/// in every project folder of it, each project folder read once (a project folder per working
/// folder ever used, a few hundred). An id that is not a session's (36 hex digits and dashes)
/// names nothing. How many sessions went; the first error, if one could not, with what went
/// before it gone.
pub fn erase_claude_sessions(projects: &Path, ids: &[String]) -> io::Result<usize> {
    // Borrowed: the ids that can name a session, looked up by each name of the folders.
    let ids: HashSet<&str> = ids
        .iter()
        .map(String::as_str)
        .filter(|id| is_session(id))
        .collect();
    if ids.is_empty() {
        return Ok(0);
    }
    let entries = match std::fs::read_dir(projects) {
        Ok(entries) => entries,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(0),
        Err(e) => return Err(e),
    };
    // Allocated: the sessions found, each counted once (a log and its folder are one).
    let mut gone: HashSet<String> = HashSet::new();
    let mut first: Option<io::Error> = None;
    for project in entries.flatten() {
        if !project.file_type().is_ok_and(|t| t.is_dir()) {
            continue;
        }
        let Ok(inside) = std::fs::read_dir(project.path()) else {
            continue;
        };
        for e in inside.flatten() {
            let name = e.file_name();
            let name = name.to_string_lossy();
            let id = name.strip_suffix(".jsonl").unwrap_or(&name);
            if !ids.contains(id) {
                continue;
            }
            let path = e.path();
            let done = if e.file_type().is_ok_and(|t| t.is_dir()) {
                std::fs::remove_dir_all(&path)
            } else {
                std::fs::remove_file(&path)
            };
            match done {
                Ok(()) => {
                    // Owned: the id outlives this entry's name.
                    gone.insert(id.to_string());
                }
                Err(e) if e.kind() == io::ErrorKind::NotFound => {}
                Err(e) => {
                    first.get_or_insert(e);
                }
            }
        }
    }
    first.map_or(Ok(gone.len()), Err)
}

/// Whether `id` can be a session's: a UUID, never a path.
fn is_session(id: &str) -> bool {
    id.len() == 36 && id.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-')
}

#[cfg(test)]
mod tests {
    use super::*;

    const ONE: &str = "0d22fe9e-bf89-4afe-87dc-d18d8cbb4d78";
    const TWO: &str = "3ee07d5d-810c-4347-9cce-be0a721d06aa";

    /// A session goes with its folder from whichever project holds it; another session, and a
    /// name that is not a session's, stay.
    #[test]
    fn a_session_goes_with_its_folder_and_nothing_else_does() {
        let dir = tempfile::tempdir().unwrap();
        let projects = dir.path().join("projects");
        let a = projects.join("D--work");
        let b = projects.join("C--other");
        std::fs::create_dir_all(a.join(ONE).join("subagents")).unwrap();
        std::fs::write(a.join(ONE).join("subagents").join("x.jsonl"), b"{}").unwrap();
        std::fs::write(a.join(format!("{ONE}.jsonl")), b"{}").unwrap();
        std::fs::create_dir_all(&b).unwrap();
        std::fs::write(b.join(format!("{TWO}.jsonl")), b"{}").unwrap();
        std::fs::write(b.join("memory.md"), b"keep").unwrap();
        let asked = [ONE.to_string(), "..".to_string(), "memory".to_string()];
        assert_eq!(erase_claude_sessions(&projects, &asked).unwrap(), 1);
        assert!(!a.join(ONE).exists());
        assert!(!a.join(format!("{ONE}.jsonl")).exists());
        assert!(b.join(format!("{TWO}.jsonl")).exists());
        assert!(b.join("memory.md").exists());
        assert!(projects.exists());
    }
}
