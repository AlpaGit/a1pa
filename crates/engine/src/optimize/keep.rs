//! What an optimizing work may change, kept before it starts, so one gesture puts it back
//! (AGENTS.md §3: nothing is irreversible, in a git repository or not): the instruction files,
//! the Markdown files of the `docs/` folder where the work moves what it takes out (up to `MOST`
//! bytes), and the docs a1pa itself splits out. Putting back swaps: what the files hold then is
//! kept in turn, so the same gesture undoes it. A file changed after the work ended (by the
//! user, by another conversation) is left as it is, and said.
//!
//! On disk (docs/STORAGE.md): `<data>/optimize/<conversation>/index.json` (each path, and the
//! file of the copy that holds what it was, none for a path that did not exist) and those
//! files, compressed (zstd). A swap writes what the files hold now beside them under new names,
//! then `intent.json` (the files it puts back, and the index that follows), puts the files back,
//! writes the index and removes the intent: cut anywhere (a crash, a machine that stops), the
//! next swap or start finishes it from the intent, which putting back again leaves the same. A
//! copy goes `KEEP_FOR` after it was made. The files beside the copies' folders are not theirs
//! (`since`).

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use parking_lot::Mutex;
use serde::{Deserialize, Serialize};

/// The most bytes of `docs/` kept: past it, its Markdown files are neither kept nor taken out
/// (git is the undo there), only the instruction files and the docs a1pa splits out.
const MOST: u64 = 16 * 1024 * 1024;
/// How deep `docs/` is looked into.
const DOCS_DEPTH: usize = 3;
/// How long a copy is kept.
const KEEP_FOR: Duration = Duration::from_secs(30 * 86_400);
/// zstd's level for the copies: small text files, written once per gesture.
const LEVEL: i32 = 9;
/// A file written this long after the work's last activity was changed by someone else.
const AFTER: Duration = Duration::from_secs(2);

#[derive(Debug, Default, Serialize, Deserialize)]
struct Index {
    /// Every path kept, and the name of the file in the copy that holds what it was; None: it
    /// did not exist.
    paths: Vec<(PathBuf, Option<String>)>,
    /// The `docs/` folders watched: a Markdown file found there later that the copy does not
    /// name did not exist.
    watch: Vec<PathBuf>,
    /// The conversation's folders: a path under none of them that still exists is not put back
    /// (the project moved, or went).
    #[serde(default)]
    roots: Vec<PathBuf>,
    /// When the copy last traded places with the files (ms since the epoch): a file written
    /// after it, not the work's last activity, is someone else's change.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    at: Option<u64>,
}

/// A swap on its way: the files it puts back (each path and the file of the copy that holds
/// it, None to remove it), and the index once they are.
#[derive(Debug, Serialize, Deserialize)]
struct Intent {
    put: Vec<(PathBuf, Option<String>)>,
    next: Index,
}

/// What a swap did: the files put back, and those left as they are (changed after the work, or
/// in a folder that is gone). Copied: two counts, handed to the answer.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Swapped {
    pub put: usize,
    pub left: usize,
}

/// A path a swap weighs, with the file of the copy that holds what it was, and what it holds
/// now (None: no file there).
type Step = (PathBuf, Option<String>, Option<Vec<u8>>);

/// The copies of this data folder's optimizing works.
pub(crate) struct Kept {
    dir: PathBuf,
    /// The conversations with a copy, read at the start.
    ids: Mutex<HashSet<String>>,
    /// The folders a work is starting on now.
    busy: Mutex<Vec<PathBuf>>,
    /// Held through a swap: two gestures (two clicks, the window and the terminal) never write
    /// the same files at once. On the blocking pool only.
    swapping: Mutex<()>,
}

/// A work starting on folders; dropped, they are free again.
pub(crate) struct Claim<'a> {
    kept: &'a Kept,
    folders: Vec<PathBuf>,
}

impl Drop for Claim<'_> {
    fn drop(&mut self) {
        self.kept
            .busy
            .lock()
            .retain(|b| !self.folders.iter().any(|f| same(f, b)));
    }
}

impl Kept {
    pub(crate) fn new(data: &Path) -> Kept {
        Kept {
            dir: data.join("optimize"),
            ids: Mutex::new(HashSet::new()),
            busy: Mutex::new(Vec::new()),
            swapping: Mutex::new(()),
        }
    }

    /// `folders` for a work starting now; None: one starts in one of them already.
    pub(crate) fn claim(&self, folders: &[PathBuf]) -> Option<Claim<'_>> {
        let mut busy = self.busy.lock();
        if folders.iter().any(|f| busy.iter().any(|b| same(f, b))) {
            return None;
        }
        // Copied: the list and the claim each name them (a few paths).
        busy.extend_from_slice(folders);
        Some(Claim {
            kept: self,
            folders: folders.to_vec(),
        })
    }

    /// At the start, off the start's path: a swap cut halfway finished, the copies older than
    /// `KEEP_FOR` gone, the others known.
    pub(crate) fn load(&self) {
        let Ok(entries) = std::fs::read_dir(&self.dir) else {
            return;
        };
        let _swapping = self.swapping.lock();
        for e in entries.flatten() {
            // A copy is a folder; a file beside them is another record (`since::NAME`), never
            // a copy, nor swept with them.
            if !e.file_type().is_ok_and(|t| t.is_dir()) {
                continue;
            }
            let old = e
                .metadata()
                .and_then(|m| m.modified())
                .ok()
                .and_then(|t| t.elapsed().ok())
                .is_some_and(|age| age > KEEP_FOR);
            if old {
                if let Err(err) = std::fs::remove_dir_all(e.path()) {
                    tracing::debug!("optimize {}: {err}", e.path().display());
                }
                continue;
            }
            if let Err(err) = finish(&e.path()) {
                tracing::warn!("optimize {}: {err}", e.path().display());
            }
            // Owned: the set keeps the id.
            self.ids
                .lock()
                .insert(e.file_name().to_string_lossy().into_owned());
        }
    }

    pub(crate) fn has(&self, id: &str) -> bool {
        self.ids.lock().contains(id)
    }

    /// Keeps `files` as they are now, and the Markdown files of the `docs` folders (`watch`),
    /// for conversation `id` working in `roots`. Reads and writes the disk: off the interface's
    /// thread. Failed, nothing of it stays.
    pub(crate) fn keep(
        &self,
        id: &str,
        files: &[PathBuf],
        watch: &[PathBuf],
        roots: &[PathBuf],
    ) -> std::io::Result<()> {
        let docs = markdown_in(watch);
        let fits = docs
            .iter()
            .filter_map(|p| std::fs::metadata(p).ok())
            .map(|m| m.len())
            .sum::<u64>()
            <= MOST;
        // Allocated: every path kept, once per gesture.
        let mut paths: Vec<PathBuf> = files.to_vec();
        if fits {
            paths.extend(
                docs.into_iter()
                    .filter(|p| !files.iter().any(|f| same(f, p))),
            );
        }
        let at = self.dir.join(id);
        let _ = std::fs::remove_dir_all(&at);
        let written = copy(&at, &paths, "").and_then(|kept| {
            let index = Index {
                paths: kept,
                // Copied: the index owns them (a few paths).
                watch: if fits { watch.to_vec() } else { Vec::new() },
                roots: roots.to_vec(),
                at: None,
            };
            write_json(&at.join("index.json"), &index)
        });
        if let Err(e) = written {
            let _ = std::fs::remove_dir_all(&at);
            return Err(e);
        }
        // Owned: the set keeps the id.
        self.ids.lock().insert(id.to_string());
        Ok(())
    }

    /// Names `made` (docs a1pa wrote after the copy) in `id`'s copy as paths that did not exist.
    pub(crate) fn made(&self, id: &str, made: &[PathBuf]) -> std::io::Result<()> {
        let at = self.dir.join(id);
        let mut index: Index = read_json(&at.join("index.json"))?;
        for p in made {
            if !index.paths.iter().any(|(q, _)| same(q, p)) {
                // Copied: the index owns its paths.
                index.paths.push((p.clone(), None));
            }
        }
        write_json(&at.join("index.json"), &index)
    }

    /// Puts the files back as they are in `id`'s copy, all of them or none (a file that cannot
    /// be written puts back those done before it: the error names it); a file changed after
    /// `since` (the work's last activity) or after the last swap is left as it is, as one whose
    /// folder is gone. What the others hold now is kept in the copy's place. None: nothing kept
    /// for `id`.
    pub(crate) fn swap(
        &self,
        id: &str,
        since: Option<SystemTime>,
    ) -> std::io::Result<Option<Swapped>> {
        let _swapping = self.swapping.lock();
        let at = self.dir.join(id);
        // A swap cut halfway first: what follows reads the index it leaves.
        finish(&at)?;
        let Ok(index) = read_json::<Index>(&at.join("index.json")) else {
            return Ok(None);
        };
        // A copy swapped before: the files it put back were written then, not by someone else.
        let since = since.map(|s| match index.at {
            Some(ms) => s.max(SystemTime::UNIX_EPOCH + Duration::from_millis(ms)),
            None => s,
        });
        // Allocated: every path the swap weighs, once per gesture.
        let mut paths: Vec<PathBuf> = index.paths.iter().map(|(p, _)| p.clone()).collect();
        for p in markdown_in(&index.watch) {
            if !paths.iter().any(|q| same(q, &p)) {
                paths.push(p);
            }
        }
        let mut swapped = Swapped::default();
        // Allocated: what the files hold now, once per gesture (instruction files and docs).
        let mut plan: Vec<Step> = Vec::new();
        for p in &paths {
            // Copied: the plan and the intent name the copy's file.
            let file = index
                .paths
                .iter()
                .find(|(q, _)| same(q, p))
                .and_then(|(_, f)| f.clone());
            let was = match &file {
                Some(f) => Some(unpack(&at.join(f))?),
                None => None,
            };
            let now = std::fs::read(p).ok();
            if now == was {
                continue;
            }
            let changed_since = since.is_some_and(|since| {
                std::fs::metadata(p)
                    .and_then(|m| m.modified())
                    .is_ok_and(|t| t > since + AFTER)
            });
            let gone = !index.roots.is_empty()
                && !index.roots.iter().any(|r| p.starts_with(r) && r.exists());
            if changed_since || gone {
                swapped.left += 1;
                continue;
            }
            // Copied: the plan names each path past this loop.
            plan.push((p.clone(), file, now));
        }
        // What they all hold now is the next copy, the files left and those the work did not
        // change too: a Markdown file it does not name would be one that did not exist. Under
        // names of its own beside the copy (`<ms>-<n>`), so the copy stays whole until the end.
        let mut n = now_ms();
        let fresh = loop {
            // Allocated: the new names' start, once per gesture (one more for a name taken).
            let f = format!("{n}-");
            let taken = index
                .paths
                .iter()
                .any(|(_, x)| x.as_deref().is_some_and(|x| x.starts_with(&f)));
            if !taken {
                break f;
            }
            n += 1;
        };
        let kept = copy(&at, &paths, &fresh)?;
        let intent = Intent {
            // Copied: the intent names each path and its file (a few).
            put: plan
                .iter()
                .map(|(p, f, _)| (p.clone(), f.clone()))
                .collect(),
            next: Index {
                paths: kept,
                // Moved: the index that follows keeps them.
                watch: index.watch,
                roots: index.roots,
                at: None,
            },
        };
        let back = Index {
            // Moved: what the copy names until the swap is done.
            paths: index.paths,
            ..Index::default()
        };
        if let Err(e) = write_json(&at.join("intent.json"), &intent) {
            drop_unnamed(&at, &back);
            return Err(e);
        }
        for (k, (p, file, _)) in plan.iter().enumerate() {
            let put_back = match file {
                Some(f) => unpack(&at.join(f)).and_then(|b| put(p, Some(&b))),
                None => put(p, None),
            };
            if let Err(e) = put_back {
                // All or none: those done before it as they were a moment ago, and no intent.
                for (q, _, now) in &plan[..k] {
                    if let Err(e) = put(q, now.as_deref()) {
                        tracing::warn!("optimize: putting {} back: {e}", q.display());
                    }
                }
                let _ = std::fs::remove_file(at.join("intent.json"));
                drop_unnamed(&at, &back);
                return Err(std::io::Error::new(
                    e.kind(),
                    format!("{}: {e}", p.display()),
                ));
            }
            swapped.put += 1;
        }
        commit(&at, intent.next)?;
        Ok(Some(swapped))
    }

    /// Puts back what `id`'s copy holds, then forgets it: a work that could not start leaves the
    /// folder as it found it.
    pub(crate) fn abandon(&self, id: &str) -> std::io::Result<()> {
        self.swap(id, None)?;
        self.ids.lock().remove(id);
        std::fs::remove_dir_all(self.dir.join(id))
    }
}

/// A swap cut halfway in copy `at` finished: each file of its intent put back again (the same
/// bytes as the first time), then its index. Nothing to do without an intent.
fn finish(at: &Path) -> std::io::Result<()> {
    let Ok(intent) = read_json::<Intent>(&at.join("intent.json")) else {
        return Ok(());
    };
    for (p, file) in &intent.put {
        match file {
            Some(f) => put(p, Some(&unpack(&at.join(f))?))?,
            None => put(p, None)?,
        }
    }
    tracing::info!("optimize: a swap cut halfway finished");
    commit(at, intent.next)
}

/// The index that follows a swap written (stamped now), the intent gone, and the files of the
/// copy it no longer names.
fn commit(at: &Path, mut next: Index) -> std::io::Result<()> {
    next.at = Some(now_ms());
    write_json(&at.join("index.json"), &next)?;
    std::fs::remove_file(at.join("intent.json"))?;
    drop_unnamed(at, &next);
    Ok(())
}

/// Removes the files of copy `at` that `index` does not name (a swap's, given up or done).
fn drop_unnamed(at: &Path, index: &Index) {
    let Ok(entries) = std::fs::read_dir(at) else {
        return;
    };
    for e in entries.flatten() {
        let name = e.file_name();
        let name = name.to_string_lossy();
        let named = index
            .paths
            .iter()
            .any(|(_, f)| f.as_deref() == Some(name.as_ref()));
        if !named && name != "index.json" && name != "intent.json" {
            let _ = std::fs::remove_file(e.path());
        }
    }
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

/// Writes `bytes` to `p` (through a link, to the file it names), or removes it (None).
fn put(p: &Path, bytes: Option<&[u8]>) -> std::io::Result<()> {
    match bytes {
        Some(b) => {
            if let Some(dir) = p.parent() {
                std::fs::create_dir_all(dir)?;
            }
            let target = std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
            crate::saver::write_atomic(&target, b)
        }
        None => match std::fs::remove_file(p) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        },
    }
}

/// Whether two paths name one file: part by part (`docs/A.md` and `docs\A.md` are one), without
/// case on Windows, whose names ignore it.
fn same(a: &Path, b: &Path) -> bool {
    let (mut x, mut y) = (a.components(), b.components());
    loop {
        match (x.next(), y.next()) {
            (None, None) => return true,
            (Some(p), Some(q)) => {
                let (p, q) = (p.as_os_str(), q.as_os_str());
                let one = match cfg!(windows) {
                    true => p.eq_ignore_ascii_case(q),
                    false => p == q,
                };
                if !one {
                    return false;
                }
            }
            _ => return false,
        }
    }
}

fn unpack(file: &Path) -> std::io::Result<Vec<u8>> {
    zstd::decode_all(std::fs::File::open(file)?)
}

fn read_json<T: serde::de::DeserializeOwned>(p: &Path) -> std::io::Result<T> {
    let bytes = std::fs::read(p)?;
    serde_json::from_slice(&bytes)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))
}

fn write_json<T: Serialize>(p: &Path, value: &T) -> std::io::Result<()> {
    // Allocated: the file's bytes, once per write.
    let bytes = serde_json::to_vec(value)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
    crate::saver::write_atomic(p, &bytes)
}

/// `paths` as they are now, each in a file of copy `at` named `<prefix><n>`; each path with its
/// file, none for a path that does not exist.
fn copy(
    at: &Path,
    paths: &[PathBuf],
    prefix: &str,
) -> std::io::Result<Vec<(PathBuf, Option<String>)>> {
    std::fs::create_dir_all(at)?;
    // Allocated: one entry per path kept.
    let mut out = Vec::with_capacity(paths.len());
    for (k, p) in paths.iter().enumerate() {
        let file = match std::fs::read(p) {
            Ok(bytes) => {
                // Owned: the index names the copy's file.
                let name = format!("{prefix}{k}");
                std::fs::write(at.join(&name), zstd::bulk::compress(&bytes, LEVEL)?)?;
                Some(name)
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
            Err(e) => return Err(e),
        };
        // Copied: the index owns its paths.
        out.push((p.clone(), file));
    }
    Ok(out)
}

/// The Markdown files in `dirs`, a few levels deep, hidden ones left out.
fn markdown_in(dirs: &[PathBuf]) -> Vec<PathBuf> {
    // Allocated: the files found, once per gesture.
    let mut out = Vec::new();
    for d in dirs {
        walk(d, 1, &mut out);
    }
    out
}

fn walk(dir: &Path, depth: usize, out: &mut Vec<PathBuf>) {
    if depth > DOCS_DEPTH {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for e in entries.flatten() {
        if e.file_name().to_string_lossy().starts_with('.') {
            continue;
        }
        let path = e.path();
        match e.file_type() {
            Ok(t) if t.is_dir() => walk(&path, depth + 1, out),
            Ok(t) if t.is_file() && path.extension().is_some_and(|x| x == "md") => out.push(path),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(p: &Path) -> String {
        std::fs::read_to_string(p).unwrap()
    }

    /// A swap cut after some files were put back (a crash, a machine that stops) is finished at
    /// the next start: the files as the swap meant them, and the work kept, so the same gesture
    /// brings it back.
    #[test]
    fn a_swap_cut_halfway_is_finished_at_the_start() {
        let data = tempfile::tempdir().unwrap();
        let work = tempfile::tempdir().unwrap();
        let (a, b) = (work.path().join("AGENTS.md"), work.path().join("CLAUDE.md"));
        std::fs::write(&a, "long a").unwrap();
        std::fs::write(&b, "long b").unwrap();
        let kept = Kept::new(data.path());
        let files = vec![a.clone(), b.clone()];
        kept.keep("c1", &files, &[], &[]).unwrap();
        std::fs::write(&a, "short a").unwrap();
        std::fs::write(&b, "short b").unwrap();
        // The swap as a crash leaves it: the work copied, the intent written, one file put back.
        let at = data.path().join("optimize/c1");
        let index: Index = read_json(&at.join("index.json")).unwrap();
        let next = Index {
            paths: copy(&at, &files, "9-").unwrap(),
            ..Index::default()
        };
        let intent = Intent {
            put: index.paths.clone(),
            next,
        };
        write_json(&at.join("intent.json"), &intent).unwrap();
        std::fs::write(&a, "long a").unwrap();
        let again = Kept::new(data.path());
        again.load();
        assert_eq!((read(&a), read(&b)), ("long a".into(), "long b".into()));
        assert!(!at.join("intent.json").exists());
        assert!(again.has("c1"));
        assert_eq!(
            again.swap("c1", None).unwrap(),
            Some(Swapped { put: 2, left: 0 })
        );
        assert_eq!((read(&a), read(&b)), ("short a".into(), "short b".into()));
        // Only the files the index names are left in the copy.
        let left = std::fs::read_dir(&at).unwrap().count();
        assert_eq!(left, 3, "index.json and a file per path");
    }
}
