//! "Optimize the instructions": a coding agent makes a folder's instruction files (`AGENTS.md`,
//! `CLAUDE.md` and their kin) smaller without losing a rule, in a conversation of its own linked
//! to the same folders (`run`). a1pa finds the files and their size (`found`), offers the coding
//! agents that may do it, best first (`agents`), keeps a copy of what the work may change so it
//! can be put back with one gesture (`keep`), and first splits a file too large for an agent to
//! load comfortably (`split`): its journals (a decision log, a changelog) go to `docs/`, a one-line
//! pointer in their place, never a rule every task needs. Once a file was optimized, the action
//! offers itself again for it only when it has grown by a fifth since (`since`).

mod agents;
mod keep;
mod run;
pub mod said;
mod since;

use std::path::{Path, PathBuf};

use alpaa_core::Pick;
use serde::{Deserialize, Serialize};

pub(crate) use keep::Kept;
pub(crate) use since::Since;

/// A file this large has its journals split out by a1pa before the agent starts (it loads
/// then), and the action offers itself for it until it was optimized once.
pub const SPLIT_AT: u64 = 40 * 1024;

/// A file that grew by a fifth of its size, and by this much at least, within `GROWING_MS` of
/// when a1pa first measured it grows fast: the action offers itself before it is too large. A
/// file under `GROWING_FROM` is still being written (a new one): never said to grow.
const GROWN_BY: u64 = 4 * 1024;
const GROWING_FROM: u64 = SPLIT_AT / 2;
/// How long a measure stands as the one a growth counts from; an older one is taken again.
const GROWING_MS: i64 = 86_400_000;

/// Where a decision log goes.
const DECISIONS: &str = "docs/DECISIONS.md";

/// How deep sub-folders are looked into for their own `AGENTS.md` or `CLAUDE.md`.
const DEPTH: usize = 3;

/// Folders never looked into: build output and dependencies.
const SKIPPED: [&str; 7] = [
    "node_modules",
    "target",
    "dist",
    "build",
    "vendor",
    "out",
    "obj",
];

/// The instruction files a folder's root may hold.
const AT_ROOT: [&str; 4] = [
    "AGENTS.md",
    "CLAUDE.md",
    "GEMINI.md",
    ".github/copilot-instructions.md",
];

/// An instruction file found. Cloned: the interfaces keep the list they show.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Found {
    /// The folder it is in (one of the conversation's).
    pub folder: PathBuf,
    /// Its path from that folder, with `/` between parts.
    pub rel: String,
    pub bytes: u64,
}

impl Found {
    pub fn path(&self) -> PathBuf {
        self.folder.join(&self.rel)
    }

    /// Whether `path` is this file (its folder, then its path from it, part by part), without
    /// making its path: asked at each frame of the line that offers the action.
    pub fn is_at(&self, path: &std::path::Path) -> bool {
        path.strip_prefix(&self.folder)
            .is_ok_and(|rest| rest == std::path::Path::new(&self.rel))
    }

    /// Whether this file is one of `paths`.
    pub fn is_among(&self, paths: &[PathBuf]) -> bool {
        paths.iter().any(|p| self.is_at(p))
    }

    /// A rough count of the tokens it costs every session (about four bytes a token).
    pub fn tokens(&self) -> u64 {
        self.bytes / 4
    }
}

/// A coding agent that may do the work: on its best model, and whether it can take a long turn
/// now (signed in, under its limits, its fullest window under nine tenths). Cloned: the
/// interfaces keep the list they show.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Agent {
    pub pick: Pick,
    /// Its model's name and its connector's, as a menu says them.
    pub label: String,
    pub ready: bool,
}

/// What the action offers in conversation `id`: its folders' instruction files, the coding
/// agents that may optimize them (the one the action takes first), and whether `id` is itself
/// such a work whose files from before are kept (they can be put back).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Instructions {
    pub files: Vec<Found>,
    pub agents: Vec<Agent>,
    pub kept: bool,
    /// The largest file that grows: one optimized before that grew by a fifth since (`since`),
    /// else one never optimized that grows fast (`GROWN_BY`, `GROWING_MS`, as this run measured).
    #[serde(default)]
    pub growing: Option<Found>,
    /// The files optimized before (`since`), by their paths: past `SPLIT_AT` or not, only their
    /// growth since offers the action again.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub settled: Vec<PathBuf>,
    /// The rules the folders keep in one tool only (`tool_rules`), those the shared file holds
    /// word for word aside.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rules: Vec<crate::tool_rules::ToolRule>,
}

impl Instructions {
    /// The largest file never optimized, past `SPLIT_AT`: the action offers itself for it.
    pub fn too_big(&self) -> Option<&Found> {
        self.files
            .iter()
            .filter(|f| f.bytes > SPLIT_AT && !f.is_among(&self.settled))
            .max_by_key(|f| f.bytes)
    }

    /// The file the action offers itself for, in a quiet line or the palette's first entries:
    /// one too large, else one that grows fast; None: the action waits to be asked.
    pub fn offered(&self) -> Option<&Found> {
        self.too_big().or(self.growing.as_ref())
    }
}

/// What each instruction file weighed when a1pa first measured it within `GROWING_MS`, in memory
/// only (a restart measures again). Allocated: one entry per instruction file looked at, a few.
#[derive(Default)]
pub(crate) struct Sizes(parking_lot::Mutex<std::collections::HashMap<PathBuf, (i64, u64)>>);

impl Sizes {
    /// The largest of `files` that grew fast since its measure, at `now` (ms), those optimized
    /// before (`settled`, whose growth since counts instead) aside; each file not measured
    /// within `GROWING_MS` is measured now.
    pub(crate) fn growing(&self, files: &[Found], settled: &[PathBuf], now: i64) -> Option<Found> {
        let mut seen = self.0.lock();
        let mut out: Option<&Found> = None;
        for f in files {
            if f.is_among(settled) {
                continue;
            }
            // Allocated: the file's path, the measure's key (one per file looked at).
            let path = f.path();
            let base = match seen.get(&path) {
                Some(&(at, bytes)) if now - at < GROWING_MS && now >= at => bytes,
                _ => {
                    seen.insert(path, (now, f.bytes));
                    continue;
                }
            };
            let grew =
                f.bytes >= GROWING_FROM && f.bytes >= base.saturating_add(GROWN_BY.max(base / 5));
            if grew && out.is_none_or(|o| f.bytes > o.bytes) {
                out = Some(f);
            }
        }
        // Copied: the answer outlives the measures' lock (a path and two numbers).
        out.cloned()
    }

    /// The measures of the files in `folders` go: a1pa split or put back their files, which no
    /// longer say how fast they grow.
    pub(crate) fn forget_in(&self, folders: &[PathBuf]) {
        self.0
            .lock()
            .retain(|p, _| !folders.iter().any(|f| p.starts_with(f)));
    }
}

/// What putting the files back did: those put back, and those left (changed after the work).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Undone {
    pub put: usize,
    pub left: usize,
}

/// Why the action did nothing (said in a line where the gesture was made).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Refused {
    /// The conversation works in no folder.
    NoFolder,
    /// Its folders hold no instruction file.
    NoFile,
    /// No coding agent among the connectors (an account, an agent).
    NoAgent,
    /// The files could not be kept, in the system's words.
    Disk(String),
    /// A file could not be written (a split, a putting back), in the system's words: the
    /// files are as they were.
    Write(String),
    /// A work starts on these folders already (another gesture, another interface).
    Busy,
    /// A split failed and the files could not be put back at once, in the system's words: the
    /// work's conversation stays, and puts them back from its palette.
    Kept(String),
    /// Nothing is kept for this conversation (put back already, or its copy gone).
    NothingKept,
    /// Asked again of a host that took over: the one before may have done it; a gesture asks
    /// anew.
    Again,
}

/// The instruction files in `folders`: those at each root, then an `AGENTS.md` or `CLAUDE.md`
/// in a sub-folder (a few levels, build output and hidden folders left out), largest first
/// within a folder. Reads the disk: off the interface's thread.
pub fn found(folders: &[PathBuf]) -> Vec<Found> {
    // Allocated: the files found, a few, once per look.
    let mut out = Vec::new();
    for folder in folders {
        let mut here: Vec<Found> = AT_ROOT
            .iter()
            .filter_map(|rel| {
                let meta = std::fs::metadata(folder.join(rel)).ok()?;
                meta.is_file().then(|| Found {
                    // Owned: the list outlives the borrow of the folders.
                    folder: folder.clone(),
                    rel: (*rel).to_string(),
                    bytes: meta.len(),
                })
            })
            .collect();
        below(folder, folder, 1, &mut here);
        here.sort_by_key(|f| std::cmp::Reverse(f.bytes));
        out.extend(here);
    }
    // A link to another file found (`CLAUDE.md` to `AGENTS.md`) is that file: listed once.
    // Allocated: each file's real path, once per look.
    let mut real: Vec<PathBuf> = Vec::with_capacity(out.len());
    out.retain(|f| {
        let r = std::fs::canonicalize(f.path()).unwrap_or_else(|_| f.path());
        let new = !real.contains(&r);
        real.push(r);
        new
    });
    out
}

/// Where the docs of instruction file `f` go: the `docs/` beside it, that of its folder for one
/// under `.github/`.
pub(crate) fn docs_of(f: &Found) -> PathBuf {
    match f.rel.starts_with(".github/") {
        true => f.folder.join("docs"),
        false => f
            .path()
            .parent()
            .map_or_else(|| f.folder.join("docs"), |p| p.join("docs")),
    }
}

fn below(root: &Path, dir: &Path, depth: usize, out: &mut Vec<Found>) {
    if depth > DEPTH {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for e in entries.flatten() {
        let name = e.file_name();
        let name = name.to_string_lossy();
        if name.starts_with('.') || SKIPPED.contains(&name.as_ref()) {
            continue;
        }
        if !e.file_type().is_ok_and(|t| t.is_dir()) {
            continue;
        }
        let sub = e.path();
        for file in ["AGENTS.md", "CLAUDE.md"] {
            let path = sub.join(file);
            if let Ok(meta) = std::fs::metadata(&path)
                && meta.is_file()
                && let Ok(rel) = path.strip_prefix(root)
            {
                out.push(Found {
                    // Owned: the list outlives the walk.
                    folder: root.to_path_buf(),
                    rel: rel.to_string_lossy().replace('\\', "/"),
                    bytes: meta.len(),
                });
            }
        }
        below(root, &sub, depth + 1, out);
    }
}

/// A file split: what it keeps, and the files that take the rest, each by its path from the
/// instruction file's own folder (`docs/<name>.md`).
#[derive(Debug, PartialEq, Eq)]
pub struct Split {
    pub kept: String,
    pub docs: Vec<(String, String)>,
}

/// `text` split when it is past `SPLIT_AT`: its journals (each `## ` section named Decisions,
/// Décisions, Journal or Changelog) go to `docs/<name>.md`, the first as `docs/DECISIONS.md`,
/// each leaving its heading and a one-line pointer in its place; never another section, whatever
/// the size left (what every task needs stays in the file). None: it is small enough, or it has
/// no journal. `taken`: the paths of `docs/` already there, never written over.
pub fn split(text: &str, taken: &[String]) -> Option<Split> {
    if text.len() as u64 <= SPLIT_AT {
        return None;
    }
    let starts = headings(text);
    // Allocated: the sections' ends, then the sections, by their places.
    let ends: Vec<usize> = starts.iter().skip(1).copied().chain([text.len()]).collect();
    let title = |(a, b): (usize, usize)| text[a + 3..b].lines().next().unwrap_or_default().trim();
    let is_log = |t: &str| {
        // Allocated: the title in lower case, once per section weighed.
        let t = t.to_lowercase();
        ["decision", "décision", "journal", "changelog"]
            .iter()
            .any(|w| t.contains(w))
    };
    // Allocated: the docs' paths (to never write one twice), and the journals moved, a few.
    let mut names: Vec<String> = taken.to_vec();
    let mut moved: Vec<(usize, usize, String)> = Vec::new();
    for (a, b) in starts.into_iter().zip(ends) {
        let t = title((a, b));
        if !is_log(t) {
            continue;
        }
        // Compared without case: a file system that ignores it would take one for the other.
        let name = match names.iter().any(|n| n.eq_ignore_ascii_case(DECISIONS)) {
            true => free(&slug(t), &names),
            // Owned: the doc's path, kept by the list below.
            false => DECISIONS.to_string(),
        };
        // Copied: the list checks the next names against it, the move keeps its own.
        names.push(name.clone());
        moved.push((a, b, name));
    }
    if moved.is_empty() {
        return None;
    }
    // Allocated: the kept text and the docs, once per file split.
    let mut kept = String::with_capacity(text.len());
    let mut docs = Vec::with_capacity(moved.len());
    let mut at = 0;
    for (a, b, name) in moved {
        kept.push_str(&text[at..a]);
        kept.push_str(&pointer(title((a, b)), &name));
        // The section whole, its heading one level up: it heads its own file.
        let body = text[a + 2..b].trim_end_matches(['\n', '\r']);
        docs.push((name, format!("#{body}\n")));
        at = b;
    }
    kept.push_str(&text[at..]);
    Some(Split { kept, docs })
}

/// The heading and the one-line pointer a moved section leaves: a link to its doc, in no
/// language (the file keeps its own).
fn pointer(title: &str, doc: &str) -> String {
    // Allocated: a few words, once per section moved.
    format!("## {title}\n\n[{doc}]({doc})\n\n")
}

/// Where the `## ` headings of `text` start, outside its fenced code blocks (a `## ` line in a
/// shell example is no heading). Allocated: their places, a few dozen, once per file split.
fn headings(text: &str) -> Vec<usize> {
    let mut out = Vec::new();
    let mut fence: Option<&str> = None;
    let mut at = 0;
    for line in text.split_inclusive('\n') {
        let bare = line.trim_start();
        let mark = ["```", "~~~"].into_iter().find(|m| bare.starts_with(m));
        match (fence, mark) {
            (None, Some(m)) => fence = Some(m),
            (Some(open), Some(m)) if open == m => fence = None,
            (None, None) if line.starts_with("## ") => out.push(at),
            _ => {}
        }
        at += line.len();
    }
    out
}

/// A section's title as a file name: its letters without accents and its digits, `-` between
/// words, upper case (`Décisions`: `DECISIONS`).
fn slug(title: &str) -> String {
    // Allocated: the title folded, then its words, once per section moved.
    let folded = crate::search::fold(title);
    let words: Vec<String> = folded
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(|w| w.to_ascii_uppercase())
        .collect();
    match words.is_empty() {
        true => "SECTION".to_string(),
        false => words.join("-"),
    }
}

/// `docs/<slug>.md`, or with a number after it when that one is taken.
fn free(slug: &str, taken: &[String]) -> String {
    let mut n = 1;
    loop {
        // Allocated: a candidate path per try, a few at most.
        let p = match n {
            1 => format!("docs/{slug}.md"),
            n => format!("docs/{slug}-{n}.md"),
        };
        if !taken.iter().any(|t| t.eq_ignore_ascii_case(&p)) {
            return p;
        }
        n += 1;
    }
}

/// What the work's message says of the project, beside its files.
pub struct Asked<'a> {
    /// The instruction files, by their paths from their folder (each by its full path when the
    /// conversation has several folders).
    pub files: &'a [String],
    /// The docs a1pa split out first.
    pub split: &'a [String],
    /// Each folder is a git repository of its own (a repository git finds above it is not the
    /// project's).
    pub own_repo: bool,
    /// The files as they were, joined at the end of the message (`attach::kept_note`, drawn as
    /// files): the agent and its reviewer compare against them.
    pub before: &'a [String],
}

/// The instruction the agent gets, in English as every prompt (`Asked`).
pub fn prompt(a: &Asked<'_>) -> String {
    use std::fmt::Write;
    // Allocated: the message, once per gesture.
    let mut out = format!(
        "Optimize this project's instruction files: {}.\n\n{BODY}",
        a.files.join(", ")
    );
    if !a.split.is_empty() {
        let _ = write!(
            out,
            "\n\nBefore you started, a1pa moved the journals into {} so the files would load: \
             check that move as part of the same work.",
            a.split.join(", ")
        );
    }
    out.push_str(match a.own_repo {
        true => "\n\nThe project's folders are git repositories: git diff shows your changes.",
        false => {
            "\n\nThe project's folders are not git repositories of their own: a repository git \
             finds above them is not this project's."
        }
    });
    if !a.before.is_empty() {
        out.push_str(
            "\n\na1pa keeps the files as they were before this work, joined below, and the user \
             puts them back in one gesture: compare against them, keep no copy of your own, \
             change nothing outside this project's folders, and remove every helper file you \
             make before you finish.",
        );
        for note in a.before {
            out.push_str("\n\n");
            out.push_str(note);
        }
    }
    out
}

/// What the agent is asked to do, written once.
const BODY: &str = "- Lose no rule and change no rule's meaning. Write each rule in one place and \
point to it from the others. Remove repetition, filler and redundant examples. Keep each file's \
language and tone.\n\
- Aim at no size. Keep in the file every rule that applies to every task, however long the file \
stays. Move out only journals (a decision log, a changelog) and detail that only some tasks read, \
into files under the `docs/` folder beside it (the project's own for \
`.github/copilot-instructions.md`), with a one-line pointer where it was (a decision log can go to \
`docs/DECISIONS.md` if the file allows it). Say in the file which tasks must read each of those \
docs. The docs already there only gain text: remove nothing from them.\n\
- Keep every heading and section number other files cite, so their references still lead there. \
Update references only in the instruction files and those `docs/` folders; list in your report \
any other reference that no longer points where it says.\n\
- Then have the result checked by a fresh reviewer that does not know your reasoning (the \
adversarial-review skill, when you have it): it compares the files as they were with the new ones \
and lists every rule lost, weakened or changed in meaning, and every reference that no longer \
points where it says. Fix what it finds.\n\
- End with a table that maps every rule from its old place to its new one, and each file's size \
before and after. Also total the instruction files the selected CLI actually loads, including \
the files their pointers require it to read. Compare those totals before and after: moving \
text does not reduce loaded context when the same tasks still read it. Distinguish exact file \
bytes from estimated tokens and from the provider's observed request counts; never promise \
a subscription quota saving from file sizes alone.\n\
- Do not commit anything.";

#[cfg(test)]
mod tests;
