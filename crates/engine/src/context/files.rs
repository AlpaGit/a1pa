//! The instruction files a coding agent's CLI loads by itself at the start of a call, found as
//! its documentation says it looks for them (read 2026-11-10, docs/CONNECTORS.md §6.14). a1pa
//! never reads them for the model: they are weighed, to say where the context goes.
//!
//! Claude Code (code.claude.com, "How Claude remembers your project"): the organization's
//! managed `CLAUDE.md`; the user's `CLAUDE.md` and `rules/` in its config folder; `CLAUDE.md`,
//! `.claude/CLAUDE.md` and `CLAUDE.local.md` in the working directory and every directory above
//! it, from the root down; `AGENTS.md` and `.claude/AGENTS.md` there instead when none of those
//! is there (its default, `claude-md-or-agents-md`); the project's `.claude/rules/`. Rules that
//! name the paths they apply to load on demand, as files in subdirectories do: not counted.
//! Imports (`@path`) and its auto memory are not followed: what they add shows with the rest of
//! what the CLI adds.
//!
//! Codex (learn.chatgpt.com, "AGENTS.md"): `AGENTS.override.md`, else `AGENTS.md`, in its home;
//! then from the project's root (the git root, else the working directory alone) down to the
//! working directory, one file a directory, `AGENTS.override.md` before `AGENTS.md`, until the
//! project's files reach 32 KiB (`project_doc_max_bytes`'s default). Empty files are skipped.

use std::path::{Path, PathBuf};

/// Codex's default `project_doc_max_bytes`.
const CODEX_PROJECT_BYTES: u64 = 32 * 1024;

/// An instruction file a CLI loads, and the bytes of it that go.
#[derive(Debug, PartialEq, Eq)]
pub struct Loaded {
    pub path: PathBuf,
    pub bytes: u64,
}

/// The bytes of `path` when it is a non-empty file.
fn size(path: &Path) -> Option<u64> {
    std::fs::metadata(path)
        .ok()
        .filter(|m| m.is_file() && m.len() > 0)
        .map(|m| m.len())
}

/// `cwd` and the directories above it, the root first.
fn down_to(cwd: &Path) -> Vec<&Path> {
    // Borrowed: the directories of the path, a few.
    let mut dirs: Vec<&Path> = cwd.ancestors().collect();
    dirs.reverse();
    dirs
}

/// Adds `path` when it is a non-empty file not found already (a project under the config
/// folder's parent meets the user's own file again).
fn push(out: &mut Vec<Loaded>, path: PathBuf) {
    if out.iter().any(|f| f.path == path) {
        return;
    }
    if let Some(bytes) = size(&path) {
        out.push(Loaded { path, bytes });
    }
}

/// The rules of a `rules` folder that load at the start: every Markdown file in it, its
/// subfolders too (a folder linked twice, or into itself, read once), but those that name the
/// paths they apply to (they load on demand).
fn rules(dir: &Path, out: &mut Vec<Loaded>) {
    // Owned: the folders read, as the system resolves them, a handful.
    let mut seen: Vec<PathBuf> = Vec::new();
    rules_in(dir, out, &mut seen);
}

fn rules_in(dir: &Path, out: &mut Vec<Loaded>, seen: &mut Vec<PathBuf>) {
    let Ok(real) = std::fs::canonicalize(dir) else {
        return;
    };
    if seen.contains(&real) {
        return;
    }
    seen.push(real);
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    // Owned: the folder's entries, sorted so the files come in a stable order.
    let mut paths: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
    paths.sort();
    for path in paths {
        if path.is_dir() {
            rules_in(&path, out, seen);
        } else if path.extension().is_some_and(|e| e == "md") && !scoped(&path) {
            push(out, path);
        }
    }
}

/// Whether a rule's front matter names the paths it applies to.
fn scoped(path: &Path) -> bool {
    let Ok(text) = std::fs::read_to_string(path) else {
        return false;
    };
    let Some(rest) = text.strip_prefix("---") else {
        return false;
    };
    rest.lines()
        .skip(1)
        .take_while(|l| l.trim() != "---")
        .any(|l| l.trim_start().starts_with("paths:"))
}

/// What Claude Code loads working in `cwd`, with its config folder `home` and the organization's
/// managed file `managed` (None where the system has none).
pub fn claude_code(cwd: &Path, home: &Path, managed: Option<&Path>) -> Vec<Loaded> {
    // Owned: the files found, a handful.
    let mut out = Vec::new();
    if let Some(m) = managed {
        push(&mut out, m.to_path_buf());
    }
    push(&mut out, home.join("CLAUDE.md"));
    rules(&home.join("rules"), &mut out);
    let dirs = down_to(cwd);
    let own = ["CLAUDE.md", ".claude/CLAUDE.md", "CLAUDE.local.md"];
    // The user's own file, met again above a project under the config folder's parent, is not
    // the project's.
    let has_own = dirs.iter().any(|d| {
        own.iter().any(|f| {
            let p = d.join(f);
            !out.iter().any(|u| u.path == p) && size(&p).is_some()
        })
    });
    let names: &[&str] = if has_own {
        &own
    } else {
        &["AGENTS.md", ".claude/AGENTS.md"]
    };
    for dir in &dirs {
        for name in names {
            push(&mut out, dir.join(name));
        }
    }
    rules(&cwd.join(".claude").join("rules"), &mut out);
    out
}

/// What Codex loads working in `cwd`, with its home `home`.
pub fn codex(cwd: &Path, home: &Path) -> Vec<Loaded> {
    let first = |dir: &Path| {
        ["AGENTS.override.md", "AGENTS.md"]
            .iter()
            .map(|n| dir.join(n))
            .find_map(|p| size(&p).map(|bytes| Loaded { path: p, bytes }))
    };
    // Owned: the files found, a handful.
    let mut out: Vec<Loaded> = first(home).into_iter().collect();
    let dirs = down_to(cwd);
    // The nearest git root above the working directory.
    let root = dirs
        .iter()
        .rposition(|d| d.join(".git").exists())
        .unwrap_or(dirs.len().saturating_sub(1));
    let mut left = CODEX_PROJECT_BYTES;
    for dir in &dirs[root..] {
        if left == 0 {
            break;
        }
        if let Some(mut f) = first(dir) {
            f.bytes = f.bytes.min(left);
            left -= f.bytes;
            out.push(f);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(path: &Path, text: &str) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    fn names(found: &[Loaded], base: &Path) -> Vec<String> {
        found
            .iter()
            .map(|f| {
                f.path
                    .strip_prefix(base)
                    .unwrap()
                    .to_string_lossy()
                    .replace('\\', "/")
            })
            .collect()
    }

    /// Claude Code: the user's file and rules, then the project's from the root down; its
    /// `AGENTS.md` files only when no `CLAUDE.md` is in the working directory or above it (the
    /// user's own, met again above a project under its parent, is not one); a rule for some paths
    /// waits.
    #[test]
    fn claude_code_loads_its_files_from_the_root_down() {
        let t = tempfile::tempdir().unwrap();
        let (home, repo) = (t.path().join(".claude"), t.path().join("repo"));
        let cwd = repo.join("app");
        write(&home.join("CLAUDE.md"), "mine");
        write(&home.join("rules/style.md"), "always");
        write(&home.join("rules/web.md"), "---\npaths: web/**\n---\nweb");
        write(&repo.join("AGENTS.md"), "agents");
        write(&cwd.join("AGENTS.md"), "app agents");
        let found = claude_code(&cwd, &home, None);
        assert_eq!(
            names(&found, t.path()),
            [
                ".claude/CLAUDE.md",
                ".claude/rules/style.md",
                "repo/AGENTS.md",
                "repo/app/AGENTS.md"
            ]
        );
        write(&repo.join("CLAUDE.md"), "claude");
        let found = claude_code(&cwd, &home, None);
        assert_eq!(names(&found, t.path())[2..], ["repo/CLAUDE.md".to_string()]);
    }

    /// A rules folder linked into itself is read once, never followed forever.
    #[cfg(unix)]
    #[test]
    fn a_rules_folder_linked_into_itself_is_read_once() {
        let t = tempfile::tempdir().unwrap();
        let home = t.path().join(".claude");
        write(&home.join("rules/style.md"), "always");
        std::os::unix::fs::symlink(home.join("rules"), home.join("rules/again")).unwrap();
        let found = claude_code(&t.path().join("repo"), &home, None);
        assert_eq!(names(&found, t.path()), [".claude/rules/style.md"]);
    }

    /// Codex: the override first in its home, one file a directory from the git root down, and
    /// no more than 32 KiB of the project's.
    #[test]
    fn codex_loads_one_file_a_directory_from_the_git_root() {
        let t = tempfile::tempdir().unwrap();
        let (home, repo) = (t.path().join("home"), t.path().join("repo"));
        let cwd = repo.join("app");
        write(&home.join("AGENTS.md"), "mine");
        write(&home.join("AGENTS.override.md"), "override");
        write(&t.path().join("AGENTS.md"), "above the repo");
        std::fs::create_dir_all(repo.join(".git")).unwrap();
        write(&repo.join("AGENTS.md"), &"x".repeat(30 * 1024));
        write(&cwd.join("AGENTS.override.md"), &"y".repeat(4 * 1024));
        write(&cwd.join("AGENTS.md"), "not read");
        let found = codex(&cwd, &home);
        assert_eq!(
            names(&found, t.path()),
            [
                "home/AGENTS.override.md",
                "repo/AGENTS.md",
                "repo/app/AGENTS.override.md"
            ]
        );
        assert_eq!(found[2].bytes, 2 * 1024, "cut at 32 KiB in all");
    }
}
