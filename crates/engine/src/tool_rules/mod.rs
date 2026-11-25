//! Rules a project keeps in one tool only (docs/CONNECTORS.md §6.22): what Claude Code's
//! automatic memory learned of a folder (`<config>/projects/<its name, claude_project>/memory/*.md`,
//! its index `MEMORY.md` aside), and the instruction
//! files only one tool reads (`CLAUDE.md`, `.claude/CLAUDE.md`, `GEMINI.md`,
//! `.github/copilot-instructions.md`) beside the shared one, `AGENTS.md`; a personal file
//! (`CLAUDE.local.md`) and what a memory says of the user himself stay out of a shared file. Every agent but that
//! tool's own works without them: a1pa finds them (read from the disk as they are), a light model
//! judges which the shared file does not say yet (`judge`), and the interfaces offer to add them
//! (`add`, `gesture`).

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

pub mod add;
mod claude_project;
mod gesture;
pub(crate) mod judge;
pub mod said;
mod verdicts;

/// The file every agent reads, where the rules go.
pub const SHARED: &str = "AGENTS.md";

/// The instruction files only one tool reads, from the folder.
const ONE_TOOL: [&str; 4] = [
    "CLAUDE.md",
    ".claude/CLAUDE.md",
    "GEMINI.md",
    ".github/copilot-instructions.md",
];

/// The most bytes of a rule read: a memory or a file past it is a document, not a rule.
const MOST: u64 = 64 * 1024;

/// The most bytes of the shared file read to compare: past it, it is no instruction file.
const SHARED_MOST: u64 = 4 * 1024 * 1024;

/// Whose a rule is.
// Copy: two words, compared and shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Source {
    /// Claude Code's automatic memory of the folder.
    ClaudeMemory,
    /// An instruction file only one tool reads.
    ToolFile,
}

/// A rule kept in one tool only. Cloned: the interfaces keep the list they show.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToolRule {
    pub source: Source,
    /// Its name: a memory's own (`name`), else its file's; a tool's file, its path from the
    /// folder.
    pub title: String,
    /// What a memory says it is about (`description`); empty for a file.
    pub about: String,
    /// What it says, its head of fields aside.
    pub text: String,
    /// Where it is.
    pub path: PathBuf,
    /// The folder whose shared file it goes to.
    pub folder: PathBuf,
}

impl ToolRule {
    /// What it is called where it is offered: what a memory says it is about, else its name (the
    /// heading it takes in the shared file, `add::with_rules`).
    pub fn heading(&self) -> &str {
        match self.about.trim() {
            "" => self.title.as_str(),
            about => about,
        }
    }
}

pub use claude_project::claude_project;

/// The rules `folder` keeps in one tool only: each memory of it under each of `claude` (Claude
/// Code's config folders: each account's, and the user's own), the same text once, those about
/// the user himself (`type: user`) aside; then each file only one tool reads, when the folder has
/// the shared file beside it (`shared`, its text: alone, such a file is the project's
/// instructions, not a rule kept apart), what it says beyond its pointers to the shared file.
/// Their text has line feeds only, whatever the files have.
pub fn found(folder: &Path, claude: &[PathBuf], shared: Option<&str>) -> Vec<ToolRule> {
    // Allocated: the rules found, a few.
    let mut out: Vec<ToolRule> = Vec::new();
    // Allocated: the folder's name under Claude Code's projects, once per call.
    let project = claude_project(folder);
    for dir in claude {
        // Allocated: the memory's folder, once per config folder.
        let memory = dir.join("projects").join(&project).join("memory");
        let Ok(entries) = std::fs::read_dir(&memory) else {
            continue;
        };
        // Allocated: the folder's files, sorted for a steady list.
        let mut files: Vec<PathBuf> = entries
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| {
                p.extension().is_some_and(|e| e == "md")
                    && p.file_name().is_some_and(|n| n != "MEMORY.md")
            })
            .collect();
        files.sort();
        for path in files {
            let Some(text) = read_small(&path).map(lf) else {
                continue;
            };
            let (fields, body) = split_head(&text);
            // What it learned of the user, not of the project: never published in its file.
            if field(fields, "type").as_deref() == Some("user") {
                continue;
            }
            let title = field(fields, "name").unwrap_or_else(|| {
                // Owned: a memory without a name of its own is named by its file.
                path.file_stem()
                    .map(|s| s.to_string_lossy().into_owned())
                    .unwrap_or_default()
            });
            let rule = ToolRule {
                source: Source::ClaudeMemory,
                title,
                about: field(fields, "description").unwrap_or_default(),
                // Owned: the rule outlives the file's text.
                text: body.trim().to_string(),
                path,
                // Owned: the rule names the folder it goes to.
                folder: folder.to_path_buf(),
            };
            // The same memory under two accounts' folders: once.
            if !rule.text.is_empty() && !out.iter().any(|r| r.text == rule.text) {
                out.push(rule);
            }
        }
    }
    let Some(shared) = shared else {
        return out;
    };
    for rel in ONE_TOOL {
        // Allocated: the file's path, once per name looked for.
        let path = folder.join(rel);
        let Some(text) = read_small(&path).map(lf) else {
            continue;
        };
        let own = lacking(&beyond_pointers(&text), shared);
        // Nothing of its own, or what a memory or another file says already.
        if own.is_empty() || out.iter().any(|r| r.text == own) {
            continue;
        }
        out.push(ToolRule {
            source: Source::ToolFile,
            // Owned: the rule's own copy of its name.
            title: rel.to_string(),
            about: String::new(),
            text: own,
            path,
            // Owned: the rule names the folder it goes to.
            folder: folder.to_path_buf(),
        });
    }
    out
}

/// `text` with line feeds only. Allocated: a file's text, once per read (a few kilobytes).
pub(crate) fn lf(text: String) -> String {
    match text.contains('\r') {
        true => text.replace("\r\n", "\n"),
        false => text,
    }
}

/// The shared file's text, whatever its size within reason (an instruction file grows past a
/// rule's size); None: the folder has none.
pub fn read_shared(folder: &Path) -> Option<String> {
    let path = folder.join(SHARED);
    let meta = std::fs::metadata(&path).ok()?;
    if !meta.is_file() || meta.len() > SHARED_MOST {
        return None;
    }
    std::fs::read_to_string(path).ok()
}

/// A file's text when it is a rule's size; None: no file, or one too large to be a rule.
pub fn read_small(path: &Path) -> Option<String> {
    let meta = std::fs::metadata(path).ok()?;
    if !meta.is_file() || meta.len() > MOST {
        return None;
    }
    std::fs::read_to_string(path).ok()
}

/// A text's head of fields (`---` lines around `key: value`), and the rest; no head, all of it.
fn split_head(text: &str) -> (&str, &str) {
    let Some(rest) = text
        .strip_prefix("---\n")
        .or_else(|| text.strip_prefix("---\r\n"))
    else {
        return ("", text);
    };
    match rest.find("\n---") {
        Some(end) => {
            let after = &rest[end + 4..];
            (&rest[..end], after.strip_prefix('\r').unwrap_or(after))
        }
        None => ("", text),
    }
}

/// A field of a head of fields (`name: value`), its quotes taken off.
fn field(fields: &str, name: &str) -> Option<String> {
    fields.lines().find_map(|line| {
        let (key, value) = line.split_once(':')?;
        let value = value.trim();
        // A block (`>`, `|`) goes on the lines below: no value on this one.
        if key.trim() != name || value.is_empty() || value.starts_with(['>', '|']) {
            return None;
        }
        let quoted = value.len() > 1 && value.starts_with('"') && value.ends_with('"');
        let value = value.trim_matches('"').trim_matches('\'');
        // Owned: the rule keeps its name and what it is about, a double-quoted value's escapes
        // read as YAML reads them.
        Some(match quoted {
            true => value.replace("\\\"", "\"").replace("\\\\", "\\"),
            false => value.to_string(),
        })
    })
}

/// The paragraphs of `text` (apart by a blank line) that `shared` does not hold word for word,
/// joined again: a tool's file that copies the shared file, or holds more than it, gives only what
/// the shared file lacks. Allocated: the words kept, once per file.
fn lacking(text: &str, shared: &str) -> String {
    let kept: Vec<&str> = text
        .split("\n\n")
        .map(str::trim)
        .filter(|p| !p.is_empty() && !shared.contains(p))
        .collect();
    // A heading left alone says nothing.
    match kept
        .iter()
        .all(|p| p.lines().all(|l| l.trim_start().starts_with('#')))
    {
        true => String::new(),
        false => kept.join("\n\n"),
    }
}

/// What a tool's file says beyond its pointers to the shared file (`@AGENTS.md`, a line that
/// names it and says nothing else of its own), trimmed; empty: it only points there. Allocated:
/// the words kept, once per file (a few kilobytes).
fn beyond_pointers(text: &str) -> String {
    // Words that send the reader to a file: a short line that names the shared file with one of
    // them only points there ("See AGENTS.md."); one that says something of it is a rule ("Never
    // edit AGENTS.md by hand.").
    const SENDS: [&str; 7] = ["see", "read", "follow", "voir", "lire", "suivre", "@"];
    let pointer = |line: &str| {
        let l = line.trim();
        // Allocated: the line compared without case, once per line.
        let lower = l.to_lowercase();
        l.trim_start_matches('@') == SHARED
            || (l.contains(SHARED)
                && l.split_whitespace().count() <= 6
                && SENDS.iter().any(|w| lower.contains(w)))
    };
    let kept: Vec<&str> = text.lines().filter(|l| !pointer(l)).collect();
    let kept = kept.join("\n");
    // A heading left alone says nothing.
    match kept
        .lines()
        .all(|l| l.trim().is_empty() || l.trim_start().starts_with('#'))
    {
        true => String::new(),
        false => kept.trim().to_string(),
    }
}

impl crate::Inner {
    /// Claude Code's config folders: each account's, then the user's own (`CLAUDE_CONFIG_DIR`,
    /// else `~/.claude`), each once. Allocated: a few paths, once per look.
    pub(crate) fn claude_dirs(&self) -> Vec<PathBuf> {
        let cfg = self.config.read();
        let mut dirs: Vec<PathBuf> = cfg
            .connectors
            .iter()
            .filter(|c| c.kind == crate::config::ConnectorKind::AnthropicAccount)
            .map(|c| crate::connect::account_dir(c, &self.paths))
            .collect();
        // The user's own Claude Code folder, in the home these paths reach (never the user's in
        // a test).
        let own = self.paths.cli_var("CLAUDE_CONFIG_DIR").or_else(|| {
            crate::connect::default_account_dir(
                crate::config::ConnectorKind::AnthropicAccount,
                &self.paths,
            )
        });
        if let Some(own) = own
            && !dirs.contains(&own)
        {
            dirs.push(own);
        }
        dirs
    }
}

/// The rules each of `folders` keeps in one tool only (`tool_rules::found`), those its shared
/// file holds word for word aside, as the judge sorted them (`judge`): those its shared file does
/// not say yet, and each folder's rules still to judge. A folder without a shared file says none
/// of them: nothing to judge. Reads the disk: on the blocking pool. Allocated: the rules found, a
/// few.
pub(crate) fn rules_in(
    folders: &[PathBuf],
    claude: &[PathBuf],
    judge: &judge::Judge,
) -> (Vec<ToolRule>, Vec<judge::Pending>) {
    let (mut shown, mut pending) = (Vec::new(), Vec::new());
    // Allocated: the memories already offered, a few. Folders of one repository share Claude
    // Code's memory: each memory goes to the first of them, once.
    let mut memories: Vec<PathBuf> = Vec::new();
    for folder in folders {
        let shared = read_shared(folder).map(lf);
        let mut rules = found(folder, claude, shared.as_deref());
        rules.retain(|r| {
            r.source != Source::ClaudeMemory || {
                let new = !memories.contains(&r.path);
                if new {
                    // Owned: the list outlives this folder's rules.
                    memories.push(r.path.clone());
                }
                new
            }
        });
        let shared = shared.unwrap_or_default();
        let held: Vec<ToolRule> = rules
            .into_iter()
            .filter(|r| !shared.contains(r.text.as_str()))
            .collect();
        if shared.trim().is_empty() {
            shown.extend(held);
            continue;
        }
        // A tool's file is compared paragraph by paragraph (`lacking`): only what a memory says,
        // in its own words, is judged (nothing is sent without a memory).
        let (files, held): (Vec<ToolRule>, Vec<ToolRule>) =
            held.into_iter().partition(|r| r.source == Source::ToolFile);
        shown.extend(files);
        if held.is_empty() {
            continue;
        }
        // Cloned: the judgment keeps every rule held (the verdicts of the others go), and sorts
        // a copy.
        let sorted = judge.verdicts.sort(folder, &shared, held.clone());
        shown.extend(sorted.shown);
        if !sorted.to_judge.is_empty() {
            pending.push(judge::Pending {
                // Owned: the judgment outlives the look.
                folder: folder.clone(),
                shared,
                held,
                to_judge: sorted.to_judge,
            });
        }
    }
    (shown, pending)
}

#[cfg(test)]
mod tests;
