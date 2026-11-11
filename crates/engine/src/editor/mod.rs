//! The editor open beside a1pa: what the user selected there, joined to the message on their
//! gesture alone (the key, the palette), never on its own. Two kinds of editors are read:
//!
//! - those that carry the IDE extension of Claude Code (VS Code and its forks, JetBrains): each
//!   one writes where it listens in a lock file (`~/.claude/ide/<port>.lock`, under
//!   `$CLAUDE_CONFIG_DIR` when it is set), and serves MCP over a WebSocket on `127.0.0.1` to
//!   whoever shows its token (`ide`);
//! - Zed, whose own database keeps the editor shown in each window and its selections (`zed`).
//!
//! An extension of the first kind keeps one client at a time and closes the one before when
//! another connects: a1pa connects only for the read, once per gesture, and leaves at once,
//! never in the background, and never to an editor a client is linked to already (a `claude` the
//! user runs in that editor's terminal), seen in the system's table of connections (`held`): the
//! user's session is never cut, and the line under the composer says why nothing was read.
//!
//! The editor read first is the one whose folders hold the conversation's (the deepest match),
//! else any: the user asked. Each selection joins as a text file named by where it was taken
//! from, relative to the folder that holds it (`src/main.rs:12-18`); a file open with nothing
//! selected joins whole, as a dropped file would.

mod held;
pub mod ide;
pub mod said;
pub mod zed;

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use crate::clip::Clip;

/// How long a gesture waits for editors at most, all tries together: a live one answers within
/// milliseconds; a lock file left by an editor that crashed fails within `ide::CONNECT`.
const PATIENCE: Duration = Duration::from_millis(2000);
/// The share one editor gets: one that takes the connection and says nothing (busy, or a port
/// another program took since) does not hold up the next.
const EACH: Duration = Duration::from_millis(700);

/// What an editor has open: the file shown, and what is selected in it.
#[derive(Debug, PartialEq, Eq)]
pub struct Selection {
    pub file: PathBuf,
    /// The selected pieces, in their order; empty: the file is open, nothing selected.
    pub ranges: Vec<Range>,
}

/// One selected piece of the file.
#[derive(Debug, PartialEq, Eq)]
pub struct Range {
    /// Its first and last lines, counted from 1.
    pub first: u32,
    pub last: u32,
    pub text: String,
}

/// Why a gesture joined nothing.
// Clone: the window keeps it for the line under the composer, the terminal for its own.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Miss {
    /// No editor that can be read is open (none found, or none answered).
    NoEditor,
    /// The editor answered with no file open, or shares none (its settings). Its name as it
    /// gives it; empty when it gives none.
    NothingOpen { editor: String },
    /// The editor has a client linked to its extension already (a `claude` in its terminal):
    /// it was not read, so that client keeps its link.
    Linked,
}

impl Miss {
    /// The line that says it, in the interface's language. Allocated: the editor's name in it.
    pub fn said(&self) -> String {
        match self {
            Miss::NoEditor => said::editor_none().to_string(),
            Miss::NothingOpen { editor } if editor.is_empty() => {
                said::editor_nothing_unnamed().to_string()
            }
            Miss::NothingOpen { editor } => said::editor_nothing().replace("{editor}", editor),
            Miss::Linked => said::editor_linked().to_string(),
        }
    }
}

/// Reads the editor open beside a1pa, for a conversation working in `folders` (none: a chat),
/// and answers what to join. `pinned`: the port of the editor whose terminal runs this process
/// (`CLAUDE_CODE_SSE_PORT`), read first. Blocking, at most `PATIENCE`: called off the UI thread.
pub fn pick(folders: &[PathBuf], pinned: Option<u16>) -> Result<Vec<Clip>, Miss> {
    // Read once, when an editor of the extension's kind is found: Zed needs none of it.
    let table = std::cell::OnceCell::new();
    let linked = |port| {
        table
            .get_or_init(held::table)
            .as_deref()
            .is_some_and(|t| held::linked(t, port))
    };
    pick_in(
        folders,
        pinned,
        &ide::lock_dirs(),
        zed::database().as_deref(),
        &linked,
    )
}

/// `pick`, with where the lock files and Zed's database are, and whether a client is linked to
/// the extension on a port (`held`).
pub(crate) fn pick_in(
    folders: &[PathBuf],
    pinned: Option<u16>,
    lock_dirs: &[PathBuf],
    zed_db: Option<&Path>,
    linked: &dyn Fn(u16) -> bool,
) -> Result<Vec<Clip>, Miss> {
    let deadline = std::time::Instant::now() + PATIENCE;
    let mut nothing: Option<Miss> = None;
    // How deep an editor linked to a client met the conversation's folders: one that meets them
    // less (another project) is not read in its place, the user meant the linked one.
    let mut floor = 0;
    for candidate in candidates(folders, pinned, lock_dirs, zed_db) {
        if candidate.score < floor {
            continue;
        }
        let (editor, read) = match candidate.source {
            Source::Ide(lock) => {
                // Its client keeps its link: never connected to, said if nothing else comes.
                if linked(lock.port) {
                    nothing.get_or_insert(Miss::Linked);
                    floor = floor.max(candidate.score);
                    continue;
                }
                let left = deadline
                    .saturating_duration_since(std::time::Instant::now())
                    .min(EACH);
                // Out of time for a socket; Zed's database still answers.
                if left.is_zero() {
                    continue;
                }
                match ide::read(&lock, left) {
                    Ok(read) => (lock.editor, read),
                    Err(e) => {
                        tracing::debug!("editor on port {}: {e}", lock.port);
                        continue;
                    }
                }
            }
            Source::Zed(db, window) => match zed::selection(db, &window) {
                // Allocated: the name the line says, should Zed have nothing.
                Some(read) => (zed::NAME.to_string(), read),
                None => continue,
            },
        };
        if let Some(selection) = read {
            let clips = clips(selection, folders, &candidate.roots);
            if !clips.is_empty() {
                return Ok(clips);
            }
        }
        // It answered, with nothing that can be joined (no file, or one not on the disk): said,
        // if no other editor has something.
        nothing.get_or_insert(Miss::NothingOpen { editor });
    }
    Err(nothing.unwrap_or(Miss::NoEditor))
}

/// Where a selection may be read.
enum Source<'a> {
    Ide(ide::Lock),
    /// A running Zed's database, and the window to read in it.
    Zed(&'a Path, zed::Window),
}

/// An editor that may be read, and how it ranks.
struct Candidate<'a> {
    source: Source<'a>,
    /// The editor's folders: a file is named from the one that holds it.
    roots: Vec<PathBuf>,
    /// The editor runs this process's terminal.
    pinned: bool,
    /// How deep its folders meet the conversation's (0: not at all).
    score: usize,
    /// When it last said where it is (a lock file written, Zed's database touched).
    at: SystemTime,
}

/// The editors to read, the likeliest first: the one whose terminal runs this process, then
/// the deepest match with the conversation's folders, then the latest.
fn candidates<'a>(
    folders: &[PathBuf],
    pinned: Option<u16>,
    lock_dirs: &[PathBuf],
    zed_db: Option<&'a Path>,
) -> Vec<Candidate<'a>> {
    // Allocated: the editors found, a handful at most.
    let mut all: Vec<Candidate> = lock_dirs
        .iter()
        .flat_map(|dir| ide::locks(dir))
        .map(|lock| Candidate {
            pinned: pinned == Some(lock.port),
            score: score(&lock.roots, folders),
            at: lock.at,
            // Copied: the lock is moved into the source, the candidate keeps its folders.
            roots: lock.roots.clone(),
            source: Source::Ide(lock),
        })
        .collect();
    if let Some(db) = zed_db
        && let Some(window) = zed::window(db, folders)
    {
        all.push(Candidate {
            pinned: false,
            score: score(&window.roots, folders),
            at: window.at,
            // Copied: the window is moved into the source, the candidate keeps its folders.
            roots: window.roots.clone(),
            source: Source::Zed(db, window),
        });
    }
    all.sort_by(|a, b| {
        b.pinned
            .cmp(&a.pinned)
            .then(b.score.cmp(&a.score))
            .then(b.at.cmp(&a.at))
    });
    all
}

/// How deep an editor's folders meet the conversation's: the length of the shorter of two that
/// hold one another, at best (0: none does).
pub(crate) fn score(roots: &[PathBuf], folders: &[PathBuf]) -> usize {
    let mut best = 0;
    for root in roots {
        for folder in folders {
            if holds(root, folder) || holds(folder, root) {
                best = best.max(depth(root).min(depth(folder)));
            }
        }
    }
    best
}

/// How many parts a path has.
fn depth(p: &Path) -> usize {
    p.components().count()
}

/// `outer` is `inner` or one of its parents. On Windows, without regard to case (the file
/// system's own rule; an editor may say `d:\proj` where a1pa has `D:\Proj`).
pub(crate) fn holds(outer: &Path, inner: &Path) -> bool {
    relative(outer, inner).is_some()
}

/// `inner` from `outer`, in `/`-separated parts, if `outer` holds it ("" for the same).
/// Allocated: the parts joined.
pub(crate) fn relative(outer: &Path, inner: &Path) -> Option<String> {
    let mut a = outer
        .components()
        .filter(|c| !matches!(c, std::path::Component::CurDir));
    let mut b = inner
        .components()
        .filter(|c| !matches!(c, std::path::Component::CurDir));
    loop {
        match (a.next(), b.next()) {
            (None, None) => return Some(String::new()),
            (None, Some(first)) => {
                // Allocated: the rest, joined with `/` whatever the system's separator.
                let mut out = first.as_os_str().to_string_lossy().into_owned();
                for c in b {
                    out.push('/');
                    out.push_str(&c.as_os_str().to_string_lossy());
                }
                return Some(out);
            }
            (Some(_), None) => return None,
            (Some(x), Some(y)) => {
                if !same_part(x.as_os_str(), y.as_os_str()) {
                    return None;
                }
            }
        }
    }
}

#[cfg(windows)]
fn same_part(a: &std::ffi::OsStr, b: &std::ffi::OsStr) -> bool {
    let (a, b) = (a.to_string_lossy(), b.to_string_lossy());
    // Allocated: both parts lowered, a handful of short names per gesture.
    a.eq_ignore_ascii_case(&b) || a.to_lowercase() == b.to_lowercase()
}

#[cfg(not(windows))]
fn same_part(a: &std::ffi::OsStr, b: &std::ffi::OsStr) -> bool {
    a == b
}

/// What `selection` joins: each selected piece as a text file named by where it was taken
/// from, or the file itself when nothing is selected. Empty: a file gone from the disk.
fn clips(selection: Selection, folders: &[PathBuf], roots: &[PathBuf]) -> Vec<Clip> {
    let pieces: Vec<Range> = selection
        .ranges
        .into_iter()
        .filter(|r| !r.text.is_empty())
        .collect();
    if pieces.is_empty() {
        return if selection.file.is_file() {
            vec![Clip::Files(vec![selection.file])]
        } else {
            Vec::new()
        };
    }
    let place = place(&selection.file, folders, roots);
    pieces
        .into_iter()
        .map(|r| Clip::Excerpt {
            // Allocated: the attachment owns its name.
            name: if r.first == r.last {
                format!("{place}:{}", r.first)
            } else {
                format!("{place}:{}-{}", r.first, r.last)
            },
            text: r.text,
        })
        .collect()
}

/// Where `file` is, as its excerpts are named: from the deepest of the conversation's folders
/// that holds it, else of the editor's, else by its name alone (a file opened on its own).
/// Allocated: the name.
pub(crate) fn place(file: &Path, folders: &[PathBuf], roots: &[PathBuf]) -> String {
    let deepest = |among: &[PathBuf]| {
        among
            .iter()
            .filter_map(|f| relative(f, file).map(|rel| (depth(f), rel)))
            .filter(|(_, rel)| !rel.is_empty())
            .max_by_key(|(d, _)| *d)
            .map(|(_, rel)| rel)
    };
    deepest(folders)
        .or_else(|| deepest(roots))
        .unwrap_or_else(|| {
            file.file_name()
                .map_or_else(String::new, |n| n.to_string_lossy().into_owned())
        })
}

/// The port of the editor whose terminal runs this process, if any (its extension sets it in
/// the terminals it opens).
pub fn pinned_port() -> Option<u16> {
    std::env::var("CLAUDE_CODE_SSE_PORT")
        .ok()?
        .trim()
        .parse()
        .ok()
        .filter(|p| *p > 0)
}

#[cfg(test)]
mod held_tests;
#[cfg(test)]
mod tests;
