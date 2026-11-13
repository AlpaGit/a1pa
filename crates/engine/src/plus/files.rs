//! `@` names a file of the conversation's folders too, the same rule in every interface: what
//! follows the `@` finds the files, by kind of match first (the name typed whole, then the path,
//! then letter by letter, where how well the letters fall comes next), then those the user named
//! in this launch, then the newest.
//! `@src/main.rs#20-45` names lines 20 to 45. For a coding agent at work in the folders, the
//! mention goes as it is written, by a path it resolves (`written`): the agent reads the file
//! itself. For any other model, the file picked joins the draft as a text file named by its path
//! (`src/main.rs`, `src/main.rs:20-45`), by the path the editor's selection takes
//! (`Clip::Excerpt`): an ordinary file of the user's message, logged with it (docs/MEMORY.md §5.4).
//!
//! A folder's files are listed by git when it is a repository (what it follows and what it
//! would add, never what its rules leave out), else by a walk that skips the build's and the
//! tools' folders, `LISTED` at most either way; a list is read again `FRESH` after its last
//! reading, in memory only (no byte on the disk). The window asks the engine itself; the terminal
//! and the phone ask the host (`Command::files_in`, `Command::file_picked`), which reads and keeps
//! the file picked for them.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant, SystemTime};

use parking_lot::Mutex;

use crate::clip::Clip;

/// A folder's list is read again past this.
const FRESH: Duration = Duration::from_secs(5);
/// The files a folder's list holds at most.
const LISTED: usize = 20_000;
/// The best candidates whose last change is read to order them (and whose file is still there).
const DATED: usize = 400;
/// The bytes a file or its lines join with at most: past them, the text is cut where a line
/// ends and says so.
const MOST_BYTES: usize = 256 * 1024;

/// A folder's files as last read, and when: each path, and the same in lowercase to match it.
/// Shared: a look takes the list while the cache keeps it.
type Listed = (Instant, Arc<Vec<(String, String)>>);

/// Each folder's list, as last read. Shared: every engine of the process reads the same disk.
static LISTS: LazyLock<Mutex<HashMap<PathBuf, Listed>>> = LazyLock::new(Default::default);
/// A folder's gate: one reading of it at a time (`list_of`).
type Gate = Arc<tokio::sync::Mutex<()>>;
/// Each folder being read, by its gate; gone once no look holds it.
static READING: LazyLock<Mutex<HashMap<PathBuf, Gate>>> = LazyLock::new(Default::default);
/// The files named in this launch, as the list shows them, the latest last; in memory only.
static NAMED: LazyLock<Mutex<Vec<String>>> = LazyLock::new(Default::default);

/// A file mentioned after an `@`: its path as written (from its folder) and its lines, when a
/// range follows it (`#20-45`, `#20`).
#[derive(Debug, PartialEq, Eq)]
pub struct Named<'a> {
    pub path: &'a str,
    pub lines: Option<(u32, u32)>,
}

/// What follows an `@`, read as a file and its lines.
pub fn named(after: &str) -> Named<'_> {
    let Some((path, range)) = after.rsplit_once('#') else {
        return Named {
            path: after,
            lines: None,
        };
    };
    let lines = match range.split_once('-') {
        Some((a, b)) => a.parse().ok().zip(b.parse().ok()),
        None => range.parse().ok().map(|a| (a, a)),
    }
    // Written the other way round (`#45-20`), the same lines.
    .map(|(a, b): (u32, u32)| (a.min(b), a.max(b)))
    .filter(|&(a, _)| a >= 1);
    match lines {
        Some(_) => Named { path, lines },
        None => Named {
            path: after,
            lines: None,
        },
    }
}

/// The path in what follows an `@`, a range left out, one being typed too (`#`, `#7`, `#7-`): what
/// the files are asked for, so that typing a range neither asks again nor hides the list.
pub fn path_of(after: &str) -> &str {
    match after.rsplit_once('#') {
        Some((path, range))
            if range.chars().all(|c| c.is_ascii_digit() || c == '-')
                && range.matches('-').count() <= 1 =>
        {
            path
        }
        _ => after,
    }
}

/// How a file picked is written after the `@`: its path, then the range typed before the pick
/// (`src/main.rs#7`, `src/main.rs#20-45`).
pub fn spelled(path: &str, lines: Option<(u32, u32)>) -> String {
    // Allocated: the name written in the field, once per pick.
    match lines {
        Some((a, b)) if a == b => format!("{path}#{a}"),
        Some((a, b)) => format!("{path}#{a}-{b}"),
        None => path.to_string(),
    }
}

/// Whether files found for path `asked` may show while `typed` follows the `@`: they answer
/// the start of what is typed (the last answer shows while the next is read), and no space
/// follows the word (a mention made stays made).
pub fn answers(asked: &str, typed: &str) -> bool {
    !typed.contains(char::is_whitespace) && path_of(typed).starts_with(asked)
}

/// What the `@` list offers of conversation `id`'s files: the rows found (each as the list shows
/// it, and as a pick writes it for a coding agent), and whether a coding agent works in its
/// folders (then a pick only names the file: the agent reads it itself).
#[derive(Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Offered {
    pub rows: Vec<String>,
    /// For each row, what a pick writes after the `@` for a coding agent: the row itself, but a
    /// whole path past the first of several folders (the agent works in the first).
    pub written: Vec<String>,
    pub agent: bool,
}

/// The name each folder's files are shown under when there are several: its own name; for one
/// with none (a drive's root) or one whose name another folder has too, its whole path.
fn labels(folders: &[PathBuf]) -> Vec<String> {
    fn name(f: &Path) -> Option<std::borrow::Cow<'_, str>> {
        f.file_name().map(|n| n.to_string_lossy())
    }
    folders
        .iter()
        .map(|f| match name(f) {
            Some(n)
                if folders
                    .iter()
                    .filter(|g| name(g).as_ref() == Some(&n))
                    .count()
                    == 1 =>
            {
                // Owned: the label, once a look.
                n.into_owned()
            }
            // Owned: as above; a path's own separators turned to the list's, none at its end (a
            // drive's root).
            _ => f
                .to_string_lossy()
                .replace('\\', "/")
                .trim_end_matches('/')
                .to_string(),
        })
        .collect()
}

/// How a candidate ranks: its kind of match (higher better), how well its letters fall when it
/// matches letter by letter (0 for the other kinds: `@mainrs` puts `src/main.rs` before a newer
/// file that only holds the letters), whether it was named in this launch (the latest highest),
/// and its points within its kind (a shorter path among equals).
type Rank = (u8, i64, Option<usize>, i64);

/// The candidates of `lists` (one per folder, in its order) that `typed` (lowercase) finds,
/// `keep` at most, the best first: their rank, their folder and their path in its list. Named
/// in this launch by `named` (as the list shows them).
fn ranked<'a>(
    lists: &'a [Arc<Vec<(String, String)>>],
    labels: &[String],
    typed: &str,
    named: &[String],
    keep: usize,
) -> Vec<(Rank, usize, &'a str)> {
    // Borrowed: the names of this launch by their place, for each folder by their path from it
    // (two hundred at most).
    let mut order: Vec<HashMap<&str, usize>> = vec![HashMap::new(); lists.len()];
    for (n, name) in named.iter().enumerate() {
        for (k, label) in labels.iter().enumerate() {
            let rel = match lists.len() {
                1 => Some(name.as_str()),
                _ => name
                    .strip_prefix(label.as_str())
                    .and_then(|r| r.strip_prefix('/')),
            };
            if let Some(rel) = rel {
                order[k].insert(rel, n);
            }
        }
    }
    let rank_of = |k: usize, path: &str| order[k].get(path).copied();
    // The candidates: a rank, a folder and a borrow each, nothing copied per file.
    let mut scored: Vec<(Rank, usize, &str)> = Vec::new();
    for (k, list) in lists.iter().enumerate() {
        for (path, lower) in list.iter() {
            if let Some((kind, fall, points)) = score(lower, typed) {
                scored.push(((kind, fall, rank_of(k, path), points), k, path.as_str()));
            }
        }
    }
    let best =
        |a: &(Rank, usize, &str), b: &(Rank, usize, &str)| b.0.cmp(&a.0).then_with(|| a.2.cmp(b.2));
    if scored.len() > keep && keep > 0 {
        scored.select_nth_unstable_by(keep - 1, best);
        scored.truncate(keep);
    }
    scored.sort_by(best);
    scored
}

/// The files of `folders` that the words typed after an `@` find (`query`, a range after it left
/// out), `most` at most, the best first; each as the list shows it (prefixed by its folder's
/// label when the conversation has more than one) and as a pick writes it for a coding agent.
/// Reads the disk: off the UI's thread.
pub async fn found(folders: &[PathBuf], query: &str, most: usize) -> Vec<(String, String)> {
    // Allocated: the words, lowered once a look, a separator typed the Windows way read as the
    // list writes it.
    let typed: String = path_of(query)
        .chars()
        .map(|c| if c == '\\' { '/' } else { c })
        .flat_map(char::to_lowercase)
        .collect();
    // Each folder's list, shared with the cache (a reference each).
    let mut lists = Vec::with_capacity(folders.len());
    for folder in folders {
        lists.push(list_of(folder).await);
    }
    let labels = labels(folders);
    // Copied: the names of this launch (two hundred short paths at most), so that a pick never
    // waits on a ranking; and the folders, for the work off this thread.
    let named = NAMED.lock().clone();
    let folders = folders.to_vec();
    let dated = tokio::task::spawn_blocking(move || {
        // One path reused for each candidate's place on the disk.
        let mut at = PathBuf::new();
        // Each of the best few with when it last changed, borrowed from the lists; one no longer
        // a file on the disk (removed but still in git's index, or a folder: a submodule, a
        // link) is left out.
        let mut dated: Vec<(Rank, SystemTime, usize, &str)> =
            ranked(&lists, &labels, &typed, &named, DATED.max(most))
                .into_iter()
                .filter_map(|(rank, k, path)| {
                    at.clear();
                    at.push(&folders[k]);
                    at.push(path);
                    let meta = std::fs::metadata(&at).ok().filter(|m| m.is_file())?;
                    Some((rank, meta.modified().ok()?, k, path))
                })
                .collect();
        // By kind of match (letter by letter, how well the letters fall), named in this launch
        // first among equals, then the newest.
        dated.sort_by(|a, b| {
            (b.0.0, b.0.1, b.0.2)
                .cmp(&(a.0.0, a.0.1, a.0.2))
                .then_with(|| b.1.cmp(&a.1))
                .then_with(|| b.0.3.cmp(&a.0.3))
        });
        // Owned: the few shown, as the list shows them and as an agent's pick writes them.
        dated
            .into_iter()
            .take(most)
            .map(|(_, _, k, path)| match (folders.len(), k) {
                (1, _) => (path.to_string(), path.to_string()),
                (_, 0) => (format!("{}/{path}", labels[k]), path.to_string()),
                _ => (
                    format!("{}/{path}", labels[k]),
                    folders[k].join(path).to_string_lossy().replace('\\', "/"),
                ),
            })
            .collect::<Vec<(String, String)>>()
    })
    .await;
    match dated {
        Ok(found) => found,
        Err(e) => {
            tracing::warn!("the files of an `@` were not ordered: {e}");
            Vec::new()
        }
    }
}

/// A file named in this launch, as the list shows it: it comes first among equals afterwards.
pub fn note_named(path: &str) {
    let mut named = NAMED.lock();
    named.retain(|n| n != path);
    // Owned: kept for the launch, a few short paths.
    named.push(path.to_string());
    if named.len() > 200 {
        named.remove(0);
    }
}

mod read;

pub use read::clip;

/// A folder's files, as last read within `FRESH`, else read now; those older than `FRESH` leave
/// the cache then.
async fn list_of(folder: &Path) -> Arc<Vec<(String, String)>> {
    let fresh = || {
        LISTS
            .lock()
            .get(folder)
            .filter(|(at, _)| at.elapsed() < FRESH)
            .map(|(_, list)| Arc::clone(list))
    };
    if let Some(list) = fresh() {
        return list;
    }
    // One reading of a folder at a time: the looks that come meanwhile (a key typed each) wait
    // for it and take its list, never a git of their own nor an older list over a newer one.
    // Shared: the folder's gate, held by the looks of it.
    let gate = Arc::clone(READING.lock().entry(folder.to_path_buf()).or_default());
    let list = {
        let _held = gate.lock().await;
        match fresh() {
            Some(list) => list,
            None => read_list(folder).await,
        }
    };
    drop(gate);
    // A gate no look holds any longer goes.
    READING.lock().retain(|_, g| Arc::strong_count(g) > 1);
    list
}

/// A folder's files read now, kept in the cache.
async fn read_list(folder: &Path) -> Arc<Vec<(String, String)>> {
    // A folder git lists nothing of (outside a repository, or all of it left out by a
    // repository around it) is walked.
    let mut paths = match alpaa_git::files_in(folder, LISTED)
        .await
        .filter(|l| !l.is_empty())
    {
        Some(list) => list,
        None => {
            // Owned: the walk's folder, off this thread.
            let at = folder.to_path_buf();
            match tokio::task::spawn_blocking(move || walk(&at)).await {
                Ok(list) => list,
                Err(e) => {
                    tracing::warn!("a folder's files were not listed: {e}");
                    Vec::new()
                }
            }
        }
    };
    paths.truncate(LISTED);
    // Shared: the list goes to the caller and stays in the cache; each path lowered once a
    // reading, so a look allocates nothing per file.
    let list = Arc::new(
        paths
            .into_iter()
            .map(|p| {
                let lower = p.to_lowercase();
                (p, lower)
            })
            .collect::<Vec<_>>(),
    );
    let mut lists = LISTS.lock();
    lists.retain(|_, (at, _)| at.elapsed() < FRESH);
    // Owned: the map keeps the folder.
    lists.insert(folder.to_path_buf(), (Instant::now(), Arc::clone(&list)));
    list
}

/// A folder's files by a walk that never follows a link and skips the build's and the tools'
/// folders (and hidden ones), `LISTED` at most, each by its path from the folder with `/`.
fn walk(root: &Path) -> Vec<String> {
    // The files found, and the folders still to read; a stack.
    let mut found = Vec::new();
    let mut todo = vec![(root.to_path_buf(), String::new())];
    while let Some((dir, rel)) = todo.pop() {
        for e in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            if found.len() >= LISTED {
                return found;
            }
            // Owned: the name, kept in the path.
            let name = e.file_name().to_string_lossy().into_owned();
            let Ok(kind) = e.file_type() else {
                continue;
            };
            let walked = kind.is_dir() && !name.starts_with('.') && !alpaa_git::expected(&name);
            if !walked && !kind.is_file() {
                continue;
            }
            // Allocated: the path from the folder, kept in the list (the name itself at the top).
            let path = match rel.is_empty() {
                true => name,
                false => format!("{rel}/{name}"),
            };
            if walked {
                todo.push((e.path(), path));
            } else {
                found.push(path);
            }
        }
    }
    found
}

/// How `path` (lowercase) matches the words typed (`typed`, lowercase): its kind of match (3,
/// typed whole in the file's name; 2, anywhere in the path; 1, letter by letter; 0, nothing
/// typed), how well the letters fall letter by letter (a letter that starts a part of the path
/// or follows the one before counts more; 0 for the other kinds), and its points within its kind
/// (a shorter path first among equals). None when it does not hold them in order.
fn score(path: &str, typed: &str) -> Option<(u8, i64, i64)> {
    let short = -(path.len() as i64);
    if typed.is_empty() {
        return Some((0, 0, short));
    }
    let name = path.rfind('/').map_or(0, |k| k + 1);
    if let Some(k) = path[name..].find(typed) {
        let start = if k == 0 { 2_000 } else { 0 };
        return Some((3, 0, start + short));
    }
    if path.contains(typed) {
        return Some((2, 0, short));
    }
    // Letter by letter: each at the start of a part of the path when one lies ahead, else the
    // next one; and if starts alone cannot hold them all, the next ones only.
    letters(path, typed, true)
        .or_else(|| letters(path, typed, false))
        .map(|fall| (1, fall, short))
}

/// The letters of `typed` found in order in `path`, scored; `starts`: each taken where a part of
/// the path starts when one lies ahead.
fn letters(path: &str, typed: &str, starts: bool) -> Option<i64> {
    let start = |k: usize| k == 0 || path[..k].ends_with(['/', '_', '-', '.', ' ']);
    let mut points = 0i64;
    let mut from = 0;
    let mut last: Option<usize> = None;
    for t in typed.chars() {
        let rest = &path[from..];
        let mut at = rest
            .char_indices()
            .filter(|&(_, c)| c == t)
            .map(|(k, _)| from + k);
        let k = match starts {
            true => rest
                .char_indices()
                .filter(|&(k, c)| c == t && start(from + k))
                .map(|(k, _)| from + k)
                .next()
                .or_else(|| at.next())?,
            false => at.next()?,
        };
        points += 1;
        if start(k) {
            points += 10;
        }
        if last.is_some_and(|l| path[l..].chars().next().map_or(l, |c| l + c.len_utf8()) == k) {
            points += 5;
        }
        last = Some(k);
        from = k + t.len_utf8();
    }
    Some(points)
}

impl crate::Engine {
    /// The files of conversation `id`'s folders that `query` finds (`found`), `most` at most.
    /// Runs on the engine's runtime; the answer comes through the future.
    pub fn files_in(
        &self,
        id: &str,
        query: &str,
        most: usize,
    ) -> impl Future<Output = Offered> + Send + 'static {
        let (tx, rx) = tokio::sync::oneshot::channel();
        let folders = self.inner.folders_of(id);
        let agent = crate::attach::Reader::for_chat(&self.inner, id).tools;
        // Owned: the words outlive this call.
        let query = query.to_string();
        self.inner.rt.spawn(async move {
            let (rows, written) = match folders.is_empty() {
                true => (Vec::new(), Vec::new()),
                false => found(&folders, &query, most).await.into_iter().unzip(),
            };
            let _ = tx.send(Offered {
                rows,
                written,
                agent,
            });
        });
        async move { rx.await.unwrap_or_default() }
    }

    /// The file `path` of conversation `id`'s folders (as `files_in` shows it), its `lines` when
    /// a range names them, as it joins a draft (`clip`).
    pub fn file_clip(
        &self,
        id: &str,
        path: &str,
        lines: Option<(u32, u32)>,
    ) -> impl Future<Output = Option<Clip>> + Send + 'static {
        let (tx, rx) = tokio::sync::oneshot::channel();
        let folders = self.inner.folders_of(id);
        // Owned: the path outlives this call.
        let path = path.to_string();
        self.inner.rt.spawn(async move {
            let _ = tx.send(clip(folders, path, lines).await);
        });
        async move { rx.await.ok().flatten() }
    }
}

#[cfg(test)]
mod tests;
