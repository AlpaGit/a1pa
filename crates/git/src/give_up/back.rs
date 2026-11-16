//! What a giving up holds, listed on disk, and its writing back: over what a1pa left at each
//! path, never over what someone wrote since (the held version then goes beside it).

use std::path::Path;

use crate::find;
use crate::record::{print_of, write_print};
use crate::run::GitError;
use crate::settled::git_settled;
use crate::snapshot::Print;

/// Where what a giving up holds waits, in the git folder.
/// Each path someone wrote while it was held, and where its held version went beside it.
pub(super) type Beside = Vec<(String, String)>;

pub(super) const HELD: &str = "a1pa-sync-held";
/// The list of what waits there, written whole once every copy is, and again after each step.
pub(super) const MANIFEST: &str = "manifest";
/// Written once all is back: what waits there is no longer needed.
pub(super) const BACK: &str = "back";
/// The list's form, its first field.
pub(super) const FORM: &str = "2";
/// What marks a held copy put beside its path, someone having written there since.
pub(super) const KEPT_MARK: &str = "kept";

/// How a held path is kept: its bytes copied, a link's target, absent, or the file itself moved
/// aside (one git does not follow, in the way).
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
/// what a1pa left there at each step since (written back only over one of those).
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
    let held = match known {
        Some(held) => held,
        None => {
            let Ok(bytes) = std::fs::read(dir.join(MANIFEST)) else {
                return Ok((entries, beside));
            };
            read = read_list(&bytes).ok_or_else(|| GitError::NotBack(HELD.into()))?;
            &read
        }
    };
    let mut failed = None;
    for (n, h) in held.iter().enumerate() {
        // Allocated: the copy's name and its path, once a path.
        let (at, from) = (root.join(&h.path), dir.join(n.to_string()));
        let was = match h.kind {
            Kind::Absent => Print::Absent,
            Kind::Link => std::fs::read(&from).map_or(Print::Absent, |t| Print::of(&t)),
            // Moved back already (nothing left aside): what is there is the file, its entry put
            // back again (a stop may have come before it was).
            Kind::Aside if !from.exists() => continue,
            Kind::File if !from.exists() => {
                put_entry(&mut entries, &h.entry, &h.path);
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
            let aside = crate::both::free_beside(root, &h.path, KEPT_MARK);
            let moved = match h.kind {
                Kind::Link => std::fs::copy(&from, root.join(&aside)).map(drop),
                _ => std::fs::rename(&from, root.join(&aside)),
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
            // Moved back whole (a stop halfway never leaves half a file), copied where the git
            // folder is on another disk.
            Kind::File => parent().and_then(|()| {
                std::fs::rename(&from, &at).or_else(|_| std::fs::copy(&from, &at).map(drop))
            }),
            Kind::Link => link_back(&from, &at),
            Kind::Absent if at.is_file() => std::fs::remove_file(&at),
            Kind::Absent => Ok(()),
            // Moved back over what git wrote there.
            Kind::Aside => parent().and_then(|()| std::fs::rename(&from, &at)),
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
fn read_list(bytes: &[u8]) -> Option<Vec<Held>> {
    let text = std::str::from_utf8(bytes).ok()?;
    let body = text.strip_prefix(FORM)?.strip_prefix('\0')?;
    let mut f = body.split('\0');
    // Owned: the list outlives its bytes, a few paths.
    let mut held = Vec::new();
    loop {
        let tag = f.next()?;
        if tag.is_empty() {
            // The end: nothing may follow it.
            return f.next().is_none().then_some(held);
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
mod tests {
    use super::*;
    use crate::run::git;

    /// What a giving up cut halfway held is written back at the next try, over what a1pa left
    /// there and nowhere else: a file someone wrote since stays theirs, the held version beside
    /// it, said; a file moved aside goes back; the index entry held is put back. A list that does
    /// not read whole writes nothing back and stays.
    #[test]
    fn what_was_held_goes_back_never_over_a_later_write() {
        let rt = crate::tests::rt();
        let dir = tempfile::tempdir().expect("tempdir");
        rt.block_on(async {
            let root = dir.path();
            if !crate::tests::repo(root).await {
                return;
            }
            let held_dir = root.join(".git").join(HELD);
            std::fs::create_dir_all(&held_dir).expect("held");
            std::fs::write(root.join("a.txt"), "mine\n").expect("write");
            let staged = git(root, &["hash-object", "-w", "a.txt"], crate::LOCAL)
                .await
                .expect("blob");
            // a1pa was cut once it had put the commit's version back.
            std::fs::write(root.join("a.txt"), "base\n").expect("write");
            for (n, bytes) in [&b"mine\n"[..], b"b mine\n", b"aside\n"].iter().enumerate() {
                std::fs::write(held_dir.join(n.to_string()), bytes).expect("copy");
            }
            let held = [
                (
                    "a.txt",
                    Kind::File,
                    format!("100644 {}", staged.trim()),
                    Print::of(b"base\n"),
                ),
                ("b.txt", Kind::File, String::new(), Print::of(b"op\n")),
                ("c.txt", Kind::Aside, String::new(), Print::Absent),
            ]
            .map(|(path, kind, entry, left)| Held {
                path: path.into(),
                kind,
                entry,
                left: vec![left],
            });
            list(&held_dir, &held).expect("listed");
            // Someone wrote b.txt since.
            std::fs::write(root.join("b.txt"), "later\n").expect("write");

            let (there, beside) = restore_held(root).await.expect("written back");
            assert!(there);
            assert_eq!(beside, [("b.txt".to_string(), "b.kept.txt".to_string())]);
            let read = |p: &str| std::fs::read_to_string(root.join(p)).expect("read");
            assert_eq!(read("a.txt"), "mine\n");
            assert_eq!(
                (read("b.txt"), read("b.kept.txt")),
                ("later\n".into(), "b mine\n".into())
            );
            assert_eq!(read("c.txt"), "aside\n");
            let index = git(root, &["diff", "--cached", "--name-only"], crate::LOCAL)
                .await
                .expect("diff");
            assert_eq!(index.trim(), "a.txt", "staged as it was");
            assert!(!held_dir.exists());

            std::fs::create_dir_all(&held_dir).expect("held");
            std::fs::write(held_dir.join(MANIFEST), b"2\0F\0a.txt\0").expect("torn");
            assert_eq!(
                restore_held(root).await,
                Err(GitError::NotBack(HELD.into()))
            );
            assert!(held_dir.exists(), "kept for the next try");
        });
    }
}
