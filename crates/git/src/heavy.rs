//! What turns left heavy in a repository's folder: the files and folders git does not follow,
//! ignored or not, that weigh much (`LARGE`) or are of a kind a turn leaves behind (an archive, a
//! dump, a crash's journal, a backup copy, a copy of a repository) from `KIND_MIN` on. The build
//! and dependency folders a project expects (`EXPECTED`) stay out: they are its own. Read off the
//! caller's thread; a folder is weighed by a walk that never follows a link and stops at
//! `WALK_MOST` entries for the whole look (what it could not see is said: `more`).

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::run::git;
use crate::{GitError, LOCAL, find};

/// Shown whatever its kind, from this size on (a few megabytes under test: a test's files are
/// made long without being written, yet the system's scanner may still read them).
pub const LARGE: u64 = if cfg!(test) { 8_000_000 } else { 100_000_000 };
/// Shown from this size on when its kind is one a turn leaves behind. Sizes in decimal units, as
/// they show ("100 Mo").
pub const KIND_MIN: u64 = 1_000_000;
/// The entries a look walks at most, all its folders together, and one folder at most: a folder
/// of a million files is weighed in part, and says so, rather than hold the look for minutes or
/// leave the others unweighed. Past the look's budget, each folder still reads `LEAST`: it is
/// weighed in part, never dropped as weighing nothing.
const WALK_MOST: usize = 200_000;
const PER_FOLDER: usize = 50_000;
const LEAST: usize = 2_000;
/// The rows a look keeps at most, the heaviest; the others are counted.
pub const MOST: usize = 50;

/// The folders a project's tools make and expect, by name: never shown, however heavy (`target`
/// of a Rust build, `node_modules`, a Python environment, an IDE's own folder).
const EXPECTED: [&str; 34] = [
    "node_modules",
    "target",
    "dist",
    "build",
    "vendor",
    "out",
    "obj",
    "bin",
    ".venv",
    "venv",
    "__pycache__",
    ".pytest_cache",
    ".mypy_cache",
    ".ruff_cache",
    ".tox",
    ".gradle",
    ".idea",
    ".vs",
    ".next",
    ".nuxt",
    ".svelte-kit",
    ".turbo",
    ".parcel-cache",
    ".angular",
    "Pods",
    "DerivedData",
    ".dart_tool",
    ".terraform",
    ".expo",
    ".cxx",
    "cmake-build-debug",
    "cmake-build-release",
    "coverage",
    ".nyc_output",
];

/// Whether a folder named `name` is one a project's tools make and expect (`EXPECTED`): its
/// files are the build's or the tools', not the project's own.
pub fn expected(name: &str) -> bool {
    EXPECTED.contains(&name)
}

/// The files of `folder` as git lists them, from the folder: those it follows (its index, read
/// at once), then those it would add, never what the repository's rules leave out
/// (`.gitignore`), each once. None outside a repository, or when git does not answer. `most` at
/// most: git stops there, nothing past them is read.
pub async fn files_in(folder: &Path, most: usize) -> Option<Vec<String>> {
    let mut files = crate::run::listed(folder, &["ls-files", "-z", "--cached"], LOCAL, most)
        .await
        .ok()?;
    // A file in conflict comes once per side, next to each other (git sorts them): once here,
    // as `--deduplicate` would, which git before 2.31 does not know.
    files.dedup();
    if files.len() < most {
        // What git would add is a walk of the tree it does not follow, which can be huge (a
        // folder inside a home that is a repository): what came within `OTHERS` is kept.
        if let Ok(others) = crate::run::listed(
            folder,
            &["ls-files", "-z", "--others", "--exclude-standard"],
            OTHERS,
            most - files.len(),
        )
        .await
        {
            files.extend(others);
        }
    }
    Some(files)
}

/// How long the files git would add are read for an `@` list.
const OTHERS: std::time::Duration = std::time::Duration::from_secs(3);

/// What a heavy entry is, as far as its name and content tell.
// Copy: a tag.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum HeavyKind {
    /// `.zip`, `.tar.gz`, `.7z`…
    Archive,
    /// A heap or memory dump, a database dump (`.hprof`, `.dmp`, `core`, `.sql`).
    Dump,
    /// What a crash leaves (`hs_err_pid*.log`, `*.stackdump`, `*.mdmp`).
    Crash,
    /// A journal (`.log`): a build's, a garbage collector's.
    Log,
    /// A copy kept aside (`.bak`, `.orig`, `~`, "file (1).txt", "Copy of").
    Backup,
    /// A folder that holds a repository of its own: a clone, or a worktree left behind.
    RepoCopy,
    /// None of these: only its size.
    Large,
}

/// One entry git does not follow, as a row shows it.
// Clone: the window keeps the rows it shows, and the engine what it told it last.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Heavy {
    /// From the repository's root, with `/`; a folder's ends with `/`.
    pub path: String,
    pub kind: HeavyKind,
    pub bytes: u64,
    /// The walk stopped before its end: it weighs at least `bytes`.
    pub more: bool,
    /// When it last changed (a folder: its newest file), in seconds since the Unix epoch.
    pub changed: i64,
    /// Left out by the repository's rules (`.gitignore`), else only not added yet.
    pub ignored: bool,
}

/// A look's rows, the heaviest first, and how many past `MOST` were left out; `root`: the
/// repository's top, which their paths start from.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Heavies {
    pub root: PathBuf,
    pub rows: Vec<Heavy>,
    pub past: usize,
}

/// What git does not follow in a repository, as git listed it (`untracked`); what of it weighs
/// comes from the disk alone (`Untracked::weigh`).
pub struct Untracked {
    root: PathBuf,
    entries: Vec<(String, bool)>,
    live: Option<Vec<PathBuf>>,
}

/// What `folder`'s repository holds that git does not follow, listed by git: what an action at
/// work in the repository must not overlap.
pub async fn untracked(folder: &Path) -> Result<Untracked, GitError> {
    let repo = find(folder).await?;
    let out = git(
        &repo.root,
        &[
            "status",
            "--porcelain=v1",
            "-z",
            "--ignored=matching",
            "--untracked-files=normal",
        ],
        LOCAL,
    )
    .await?;
    let entries = entries(&out);
    // A worktree git still knows, where an agent may be at work: never offered (moved, git would
    // prune it, and brought back it would point nowhere). Not read: every folder that is a
    // worktree of its own (its `.git` a file) is left out.
    let live = git(&repo.root, &["worktree", "list", "--porcelain"], LOCAL)
        .await
        .ok()
        .map(|out| worktrees(&out));
    Ok(Untracked {
        root: repo.root,
        entries,
        live,
    })
}

impl Untracked {
    /// What of it weighs, the heaviest first: the walk reads the disk only, no git, off the
    /// runtime's workers.
    pub async fn weigh(self) -> Result<Heavies, GitError> {
        let Untracked {
            root,
            entries,
            live,
        } = self;
        tokio::task::spawn_blocking(move || {
            let (rows, past) = weigh(&root, entries, live.as_deref());
            Heavies { root, rows, past }
        })
        .await
        .map_err(|e| GitError::Failed(e.to_string()))
    }
}

/// The worktrees `git worktree list --porcelain` names (the main one with them).
pub(crate) fn worktrees(out: &str) -> Vec<PathBuf> {
    // Owned: a few paths, read once per look, out of git's output.
    out.lines()
        .filter_map(|l| l.strip_prefix("worktree "))
        .map(PathBuf::from)
        .collect()
}

/// Whether `inner` is `outer` or lies in it, a part at a time (git writes `/`, Windows' own
/// paths `\`; Windows' names in any case).
pub(crate) fn holds(outer: &Path, inner: &Path) -> bool {
    let mut inner = inner.components();
    outer.components().all(|o| {
        inner.next().is_some_and(|i| match cfg!(windows) {
            true => o.as_os_str().eq_ignore_ascii_case(i.as_os_str()),
            false => o == i,
        })
    })
}

/// The entries of `git status --porcelain=v1 -z` that git does not follow: each path, and
/// whether the repository's rules leave it out. A rename's second path is skipped.
fn entries(out: &str) -> Vec<(String, bool)> {
    // Owned: the paths go to the walk, off this thread, and into the rows it keeps.
    let mut found = Vec::new();
    let mut parts = out.split('\0');
    while let Some(part) = parts.next() {
        let (Some(code), Some(path)) = (part.get(..2), part.get(3..)) else {
            continue;
        };
        match code {
            "??" => found.push((path.to_string(), false)),
            "!!" => found.push((path.to_string(), true)),
            _ if code.contains('R') || code.contains('C') => {
                parts.next();
            }
            _ => {}
        }
    }
    found
}

/// The entries weighed and kept: the heavy ones, the heaviest first, `MOST` at most, and how many
/// past them.
fn weigh(
    root: &Path,
    entries: Vec<(String, bool)>,
    live: Option<&[PathBuf]>,
) -> (Vec<Heavy>, usize) {
    // A folder's share of the walk, and the whole look's: one huge folder never hides the others,
    // and a folder past its share says so (`more`).
    let mut left = WALK_MOST;
    // Whether each entry lies in a folder git lists too (an ignored file in a folder it does not
    // follow comes twice): one flag per entry, read before the entries move into their rows. The
    // folders listed, borrowed into a set: each entry looks its own folders up, never every entry
    // (git lists each ignored file of a tree, tens of thousands).
    let folders: std::collections::HashSet<&str> = entries
        .iter()
        .map(|(p, _)| p.as_str())
        .filter(|p| p.ends_with('/'))
        .collect();
    let nested: Vec<bool> = entries
        .iter()
        .map(|(p, _)| {
            let rel = p.trim_end_matches('/');
            rel.match_indices('/')
                .any(|(k, _)| folders.contains(&p[..=k]))
        })
        .collect();
    // The rows kept: the look's answer.
    let mut rows = Vec::new();
    for ((path, ignored), nested) in entries.into_iter().zip(nested) {
        if nested {
            continue;
        }
        let dir = path.ends_with('/');
        let rel = path.trim_end_matches('/');
        let name = rel.rsplit('/').next().unwrap_or(rel);
        // A build's or a tool's own folder, wherever it sits (`target/debug/` when `.gitignore`
        // names `target/*`).
        if rel.split('/').any(|part| EXPECTED.contains(&part)) {
            continue;
        }
        let full = root.join(rel);
        // A link, or a junction git lists as a folder: never walked through, nor moved.
        if std::fs::symlink_metadata(&full).is_ok_and(|m| m.file_type().is_symlink()) {
            continue;
        }
        let worktree = match live {
            Some(live) => live.iter().any(|w| holds(&full, w)),
            // Allocated: the marker's path, only when git's list could not be read.
            None => full.join(".git").is_file(),
        };
        if dir && worktree {
            continue;
        }
        let row = if dir {
            let mut share = PER_FOLDER.min(left).max(LEAST);
            let before = share;
            let w = walk(&full, &mut share);
            left = left.saturating_sub(before - share);
            let kind = match w.repo {
                true => HeavyKind::RepoCopy,
                false => w.kind,
            };
            (kind, w.bytes, w.more, w.changed)
        } else {
            let Ok(meta) = std::fs::symlink_metadata(&full) else {
                continue;
            };
            if !meta.is_file() {
                continue;
            }
            (kind_of(name), meta.len(), false, secs(meta.modified().ok()))
        };
        let (kind, bytes, more, changed) = row;
        let shown = bytes >= LARGE || (kind != HeavyKind::Large && bytes >= KIND_MIN);
        if shown {
            rows.push(Heavy {
                path,
                kind,
                bytes,
                more,
                changed,
                ignored,
            });
        }
    }
    rows.sort_by(|a, b| b.bytes.cmp(&a.bytes).then_with(|| a.path.cmp(&b.path)));
    let past = rows.len().saturating_sub(MOST);
    rows.truncate(MOST);
    (rows, past)
}

/// A folder as its walk found it.
struct Walked {
    bytes: u64,
    more: bool,
    changed: i64,
    /// It holds a repository of its own (a `.git`, folder or file).
    repo: bool,
    /// The kind its files weigh most in, when that is one a turn leaves behind and weighs
    /// `KIND_MIN`; else `Large`.
    kind: HeavyKind,
}

/// Weighs a folder: its files' sizes, its newest change, whether it holds a repository; never
/// through a link, `left` entries at most (taken from what the look has left).
fn walk(dir: &Path, left: &mut usize) -> Walked {
    let mut w = Walked {
        bytes: 0,
        more: false,
        changed: 0,
        repo: false,
        kind: HeavyKind::Large,
    };
    // By kind, what its files weigh (a handful of kinds).
    let mut by_kind: Vec<(HeavyKind, u64)> = Vec::new();
    // The folders still to read; a stack, reused through the walk.
    let mut todo = vec![dir.to_path_buf()];
    // A build's or a tool's own folder was left unwalked inside.
    let mut skipped = false;
    while let Some(at) = todo.pop() {
        let Ok(read) = std::fs::read_dir(&at) else {
            continue;
        };
        for entry in read.flatten() {
            if *left == 0 {
                w.more = true;
                break;
            }
            *left -= 1;
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            let name = entry.file_name();
            // A repository of its own at its top: a clone, or a worktree left behind (one deeper
            // is what the folder holds, not what it is).
            if name == ".git" && at == dir {
                w.repo = true;
            }
            if kind.is_symlink() {
                continue;
            }
            if kind.is_dir() {
                // A build's or a tool's own folder inside is not walked (the project's, and often
                // most of the files), yet the trash would move it too: the folder weighs at least
                // what was walked.
                match name.to_str().is_some_and(|n| EXPECTED.contains(&n)) {
                    true => skipped = true,
                    false => todo.push(entry.path()),
                }
                continue;
            }
            let Ok(meta) = entry.metadata() else {
                continue;
            };
            w.bytes += meta.len();
            w.changed = w.changed.max(secs(meta.modified().ok()));
            let k = kind_of(&name.to_string_lossy());
            if k != HeavyKind::Large {
                match by_kind.iter_mut().find(|(kk, _)| *kk == k) {
                    Some((_, n)) => *n += meta.len(),
                    None => by_kind.push((k, meta.len())),
                }
            }
        }
        if w.more {
            break;
        }
    }
    w.more |= skipped;
    if w.changed == 0 {
        w.changed = std::fs::symlink_metadata(dir)
            .ok()
            .map_or(0, |m| secs(m.modified().ok()));
    }
    // A kind only when it is most of what the folder weighs: a folder of documents with one
    // backup in it is no backup.
    if let Some((k, n)) = by_kind.into_iter().max_by_key(|(_, n)| *n)
        && n >= KIND_MIN
        && n * 2 > w.bytes
    {
        w.kind = k;
    }
    w
}

/// Seconds since the Unix epoch (0 when the system does not say).
fn secs(t: Option<SystemTime>) -> i64 {
    t.and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |d: Duration| {
            i64::try_from(d.as_secs()).unwrap_or(i64::MAX)
        })
}

/// The kind a file's name tells, `Large` when it tells none.
pub(crate) fn kind_of(name: &str) -> HeavyKind {
    // Lowered once per name: the kinds are told by their ends, whatever their case.
    let low = name.to_ascii_lowercase();
    let ends = |tails: &[&str]| tails.iter().any(|t| low.ends_with(t));
    if low.starts_with("hs_err_pid")
        || low.starts_with("replay_pid")
        || low.starts_with("javacore.")
        || ends(&[".stackdump", ".mdmp", ".crash"])
    {
        HeavyKind::Crash
    } else if ends(&[".hprof", ".dmp", ".heapsnapshot", ".core", ".sql", ".dump"])
        || low == "core"
        || low
            .strip_prefix("core.")
            .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
    {
        HeavyKind::Dump
    } else if ends(&[
        ".zip", ".tar", ".tgz", ".gz", ".bz2", ".xz", ".zst", ".7z", ".rar",
    ]) {
        HeavyKind::Archive
    } else if ends(&[".bak", ".orig", ".old", ".backup", "~", ".swp"])
        || low.starts_with("copy of ")
        || low.contains(" - copy")
        || low.contains(" (1)")
        || low.contains(" (2)")
    {
        HeavyKind::Backup
    } else if ends(&[".log"]) || low.contains(".log.") {
        HeavyKind::Log
    } else {
        HeavyKind::Large
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A file's kind is told by its name, whatever its case; an ordinary name tells none.
    #[test]
    fn names_tell_what_a_turn_left() {
        let cases = [
            ("hs_err_pid4512.log", HeavyKind::Crash),
            ("bash.exe.stackdump", HeavyKind::Crash),
            ("java_pid88.hprof", HeavyKind::Dump),
            ("aqua_mapas.sql", HeavyKind::Dump),
            ("core.1234", HeavyKind::Dump),
            ("evidence.TAR.GZ", HeavyKind::Archive),
            ("site.7z", HeavyKind::Archive),
            ("main.rs.orig", HeavyKind::Backup),
            ("notes (1).txt", HeavyKind::Backup),
            ("Copy of plan.docx", HeavyKind::Backup),
            ("gc.log", HeavyKind::Log),
            ("gc.log.1", HeavyKind::Log),
            ("weights.gguf", HeavyKind::Large),
            ("core.rs", HeavyKind::Large),
        ];
        for (name, kind) in cases {
            assert_eq!(kind_of(name), kind, "{name}");
        }
    }
}
