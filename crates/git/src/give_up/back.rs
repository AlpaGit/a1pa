//! What a giving up holds, listed on disk, and its writing back: over what a1pa left at each
//! path, never over what someone wrote since (the held version then goes beside it).

use std::path::Path;

use crate::find;
use crate::record::{print_of, write_print};
use crate::run::GitError;
use crate::settled::git_settled;
use crate::snapshot::Print;

/// Each path someone wrote while it was held, and where its held version went beside it.
pub(super) type Beside = Vec<(String, String)>;

/// Where what a giving up holds waits, in the git folder.
pub(super) const HELD: &str = "a1pa-sync-held";
/// The list of what waits there, written whole before the tree is touched, and again once a
/// file had to be copied rather than moved.
pub(super) const MANIFEST: &str = "manifest";
/// Written once all is back: what waits there is no longer needed.
pub(super) const BACK: &str = "back";
/// The list's form, its first field.
pub(super) const FORM: &str = "3";
/// What marks a held copy put beside its path, someone having written there since.
pub(super) const KEPT_MARK: &str = "kept";

/// How a held path is kept: the file itself, moved there (its bytes copied where it cannot be
/// moved: the git folder on another disk, a program that holds it), a link's target, absent, or
/// a file git does not follow, in the way, moved aside.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Kind {
    File,
    Link,
    Absent,
    Aside,
}

impl Kind {
    fn tag(self) -> &'static str {
        match self {
            Kind::File => "F",
            Kind::Link => "L",
            Kind::Absent => "A",
            Kind::Aside => "S",
        }
    }

    fn of(tag: &str) -> Option<Kind> {
        match tag {
            "F" => Some(Kind::File),
            "L" => Some(Kind::Link),
            "A" => Some(Kind::Absent),
            "S" => Some(Kind::Aside),
            _ => None,
        }
    }
}

/// A path held, how, its index entry to put back (`<mode> <id>`, empty: none to put back), and
/// what a1pa left there at each step since (written back only over one of those): a file moved
/// away left its place empty first.
pub(super) struct Held {
    pub(super) path: String,
    pub(super) kind: Kind,
    pub(super) entry: String,
    pub(super) left: Vec<Print>,
}

/// Writes the list of `held` in `dir`, whole or not at all: its form, then each path's kind,
/// path, index entry to put back and what a1pa left there at each step, each field ended by a
/// NUL.
pub(super) fn list(dir: &Path, held: &[Held]) -> std::io::Result<()> {
    // Allocated: the list, once a step.
    let mut bytes = Vec::new();
    let put = |bytes: &mut Vec<u8>, s: &str| {
        bytes.extend_from_slice(s.as_bytes());
        bytes.push(0);
    };
    put(&mut bytes, FORM);
    for h in held {
        for part in [h.kind.tag(), h.path.as_str(), h.entry.as_str()] {
            put(&mut bytes, part);
        }
        for (k, print) in h.left.iter().enumerate() {
            if k > 0 {
                bytes.push(b',');
            }
            write_print(&mut bytes, *print);
        }
        bytes.push(0);
    }
    let tmp = dir.join("manifest.new");
    std::fs::write(&tmp, &bytes).and_then(|()| std::fs::rename(&tmp, dir.join(MANIFEST)))
}

/// What a path holds now, as the list compares it: a link's target, else its bytes.
pub(super) fn now_print(at: &Path) -> Print {
    match std::fs::read_link(at) {
        Ok(target) => Print::of(target.as_os_str().as_encoded_bytes()),
        Err(_) => Print::at(at),
    }
}

/// Writes back what a giving up in `folder`'s repository held and did not write back (a failure,
/// a1pa closed halfway): every path as it was held, its index entry put back, but where someone
/// wrote since (its held version then beside it). Answers whether there was any, and each path
/// whose held version went beside it. Called before a sync cut short is taken up again.
pub async fn restore_held(folder: &Path) -> Result<(bool, Vec<(String, String)>), GitError> {
    let repo = find(folder).await?;
    // A git a1pa left to run on alone still at work: nothing is written under it.
    if crate::settled::left_running(&repo.git_dir) {
        return Err(GitError::Timeout);
    }
    let there = repo.git_dir.join(HELD).is_dir();
    let beside = restore_in(&repo.root, &repo.git_dir, None).await?;
    Ok((there, beside))
}

/// Writes back what waits in the git folder `git_dir`, if anything does, then lets it go; what
/// does not write back stays there, for the next try (`NotBack`, its path). `known`: the list as
/// this giving up holds it (newer than any written), else the one on disk. Answers each path
/// someone wrote since, and where its held version went beside it.
pub(super) async fn restore_in(
    root: &Path,
    git_dir: &Path,
    known: Option<&[Held]>,
) -> Result<Vec<(String, String)>, GitError> {
    let dir = git_dir.join(HELD);
    if !dir.is_dir() {
        return Ok(Vec::new());
    }
    let (entries, beside) = restore_dir(root, &dir, known)?;
    if !entries.is_empty() {
        let args = ["update-index", "-z", "--index-info"];
        git_settled(root, git_dir, &args, Some(&entries)).await?;
    }
    // Back: written first, so a stop before the folder goes never writes it all again.
    let _ = std::fs::write(dir.join(BACK), b"");
    if let Err(e) = std::fs::remove_dir_all(&dir) {
        // Owned: the system's words, in the error.
        return Err(GitError::System(e.to_string()));
    }
    Ok(beside)
}

/// Writes back each path the list in `dir` names, all of them whatever fails: over what a1pa
/// left there (or what was held, already back), else beside it. Answers the index entries to put
/// back (as `update-index --index-info` reads them) of the paths written back, and the paths
/// whose held version went beside; the first failure once all were tried. A list never written
/// (a stop before it) names nothing: the tree was not touched yet; one that does not read whole
/// (damaged) writes nothing back and stays.
fn restore_dir(
    root: &Path,
    dir: &Path,
    known: Option<&[Held]>,
) -> Result<(Vec<u8>, Beside), GitError> {
    // Allocated: the index entries, as git reads them, and the paths put beside, a few.
    let (mut entries, mut beside) = (Vec::new(), Vec::new());
    if dir.join(BACK).exists() {
        return Ok((entries, beside));
    }
    let read;
    let (legacy, held) = match known {
        Some(held) => (false, held),
        None => {
            let Ok(bytes) = std::fs::read(dir.join(MANIFEST)) else {
                return Ok((entries, beside));
            };
            read = read_list(&bytes).ok_or_else(|| GitError::NotBack(HELD.into()))?;
            (read.0, read.1.as_slice())
        }
    };
    let mut failed = None;
    for (n, h) in held.iter().enumerate() {
        // Allocated: the copy's name and its path, once a path.
        let (at, from) = (root.join(&h.path), dir.join(n.to_string()));
        let was = match h.kind {
            Kind::Absent => Print::Absent,
            Kind::Link => std::fs::read(&from).map_or(Print::Absent, |t| Print::of(&t)),
            // A stop can leave a published beside copy or a file already returned without its
            // final index update. A new holding that never reached it owns neither.
            Kind::File | Kind::Aside if !from.exists() => {
                if let Some(aside) = beside_name(dir, n, &h.path)? {
                    // Owned: recovery reports a version published beside before its stop.
                    beside.push((h.path.clone(), aside));
                    continue;
                }
                // Allocated: the receipt's name, once a path. No backup can also mean the
                // holding never reached this file: its current index then stays untouched.
                if h.kind == Kind::File && (legacy || dir.join(format!("{n}.back")).exists()) {
                    put_entry(&mut entries, &h.entry, &h.path);
                }
                continue;
            }
            Kind::File | Kind::Aside => Print::at(&from),
        };
        let now = now_print(&at);
        if now == was {
            put_entry(&mut entries, &h.entry, &h.path);
            continue;
        }
        if !h.left.contains(&now) {
            // Someone wrote there since: theirs stays, the held version beside it.
            if h.kind == Kind::Absent {
                continue;
            }
            let aside = match beside_name(dir, n, &h.path)? {
                Some(aside) if now_print(&root.join(&aside)) == was => {
                    // Published before a stop, with the source still held: finish that step,
                    // never make another beside copy of the same version.
                    if std::fs::remove_file(&from).is_err() {
                        return Err(GitError::NotBack(h.path.clone()));
                    }
                    beside.push((h.path.clone(), aside));
                    continue;
                }
                _ => crate::both::free_beside(root, &h.path, KEPT_MARK),
            };
            // Allocated: the published beside path is recoverable even across volumes, where
            // a stop can come between copying it and removing its held source.
            let mark = dir.join(format!("{n}.beside"));
            let temporary = mark.with_extension("beside.new");
            std::fs::write(&temporary, aside.as_bytes())
                .and_then(|()| std::fs::rename(temporary, mark))
                .map_err(|_| GitError::NotBack(h.path.clone()))?;
            let moved = match h.kind {
                Kind::Link => std::fs::copy(&from, root.join(&aside)).map(drop),
                _ => put_file(&from, &root.join(&aside), Print::Absent),
            };
            match moved {
                // Cloned: the outcome names the path, the list keeps its own.
                Ok(()) => beside.push((h.path.clone(), aside)),
                // Owned: the path, in the error.
                Err(_) => {
                    failed.get_or_insert_with(|| GitError::NotBack(h.path.clone()));
                }
            }
            continue;
        }
        let parent = || at.parent().map_or(Ok(()), std::fs::create_dir_all);
        let put = match h.kind {
            // Moved back whole (a stop halfway never leaves half a file): over what git wrote
            // there, or into its empty place.
            Kind::File | Kind::Aside => {
                // Allocated: a receipt before moving back, once a file. If a stop comes after
                // the move, recovery can still restore its index without mistaking an
                // unfinished holding for a completed restore.
                let receipt = dir.join(format!("{n}.back"));
                std::fs::write(receipt, b"")
                    .and_then(|()| parent())
                    .and_then(|()| put_file(&from, &at, now))
            }
            Kind::Link => link_back(&from, &at),
            Kind::Absent if at.is_file() => std::fs::remove_file(&at),
            Kind::Absent => Ok(()),
        };
        match put {
            Ok(()) => put_entry(&mut entries, &h.entry, &h.path),
            // Owned: the path, in the error.
            Err(_) => {
                failed.get_or_insert_with(|| GitError::NotBack(h.path.clone()));
            }
        }
    }
    failed.map_or(Ok((entries, beside)), Err)
}

/// The list as `list` wrote it, read whole (None: damaged, or of another form).
fn read_list(bytes: &[u8]) -> Option<(bool, Vec<Held>)> {
    let text = std::str::from_utf8(bytes).ok()?;
    let (form, body) = text.split_once('\0')?;
    let legacy = match form {
        "2" => true,
        FORM => false,
        _ => return None,
    };
    let mut f = body.split('\0');
    // Owned: the list outlives its bytes, a few paths.
    let mut held = Vec::new();
    loop {
        let tag = f.next()?;
        if tag.is_empty() {
            // The end: nothing may follow it.
            return f.next().is_none().then_some((legacy, held));
        }
        let (path, entry, left) = (f.next()?, f.next()?, f.next()?);
        let left = match left {
            "" => Vec::new(),
            some => some.split(',').map(print_of).collect::<Option<_>>()?,
        };
        held.push(Held {
            kind: Kind::of(tag)?,
            // Owned: as above.
            path: path.to_string(),
            entry: entry.to_string(),
            left,
        });
    }
}

/// A file already returned beside its path, named before publishing: only in that same
/// directory, never an absolute path or a traversal from a damaged receipt.
fn beside_name(dir: &Path, n: usize, path: &str) -> Result<Option<String>, GitError> {
    // Allocated once a path: the receipt and its short relative name.
    match std::fs::read_to_string(dir.join(format!("{n}.beside"))) {
        Ok(name) => {
            let relative = Path::new(&name);
            if relative.parent() != Path::new(path).parent()
                || !relative
                    .components()
                    .all(|p| matches!(p, std::path::Component::Normal(_)))
                || relative.file_name().is_none()
            {
                return Err(GitError::NotBack(path.to_string()));
            }
            Ok(Some(name))
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(_) => Err(GitError::NotBack(path.to_string())),
    }
}

/// Adds the index entry `entry` (`<mode> <id>`, empty: none) of `path` to `entries`, as
/// `update-index --index-info` reads it.
fn put_entry(entries: &mut Vec<u8>, entry: &str, path: &str) {
    let Some((mode, id)) = entry.split_once(' ') else {
        return;
    };
    let mode = if mode.bytes().all(|b| b == b'0') {
        "0"
    } else {
        mode
    };
    for part in [mode, " ", id, "\t", path] {
        entries.extend_from_slice(part.as_bytes());
    }
    entries.push(0);
}

/// The held file `from` moved back to `at`: into its empty place only while nothing came there
/// (`empty`: never over what someone wrote meanwhile), else over what a1pa left there; copied
/// where the git folder is on another disk.
fn put_file(from: &Path, at: &Path, before: Print) -> std::io::Result<()> {
    let moved = match before == Print::Absent {
        true => crate::move_new(from, at),
        false => std::fs::rename(from, at),
    };
    match moved {
        Err(e) if e.kind() == std::io::ErrorKind::CrossesDevices => {
            super::copy::put(from, at, before).and_then(|()| std::fs::remove_file(from))
        }
        other => other,
    }
}

/// A link made again at `at`, to the target kept in `from`.
#[cfg(unix)]
fn link_back(from: &Path, at: &Path) -> std::io::Result<()> {
    use std::os::unix::ffi::OsStrExt;
    let target = std::fs::read(from)?;
    let _ = std::fs::remove_file(at);
    if let Some(parent) = at.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::os::unix::fs::symlink(std::ffi::OsStr::from_bytes(&target), at)
}

/// Links are never held where they could not be made again (`take_back` stays).
#[cfg(not(unix))]
fn link_back(_from: &Path, _at: &Path) -> std::io::Result<()> {
    Ok(())
}

#[cfg(test)]
mod tests;
