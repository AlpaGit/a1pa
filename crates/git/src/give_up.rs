//! A sync's integration given up without losing anything anyone did since (`take_back`), as its
//! record says it left it (`record`): every path whose index entry or bytes changed since, but
//! a1pa's own writes still as written, is held, put back as the operation left it (git refuses
//! to give up over it otherwise), the operation given up, then its bytes and its index entry
//! written back; a file git does not follow where the kept commit has one (recreated where the
//! other side deleted it) waits aside meanwhile.
//!
//! What is held waits on disk, never in memory only: in the git folder (`HELD`), copied whole and
//! listed (`manifest`) before the tree is touched, gone once all is written back. A failure, or
//! a1pa closed halfway, leaves it there; the next giving up, or the sync taken up again
//! (`restore_held`), writes it back first.
//!
//! It never forces: a conflict someone resolved by hand (the resolution means something only
//! inside the operation), a file it cannot read or hold, HEAD moved since, no record, git's
//! refusal: the operation stays as it is (`GitError::Stays`).

use std::collections::BTreeSet;
use std::path::Path;

use crate::record::{Record, entries, find_in, ours_at, own_kind, sign};
use crate::run::{GitError, git};
use crate::snapshot::{Print, head_commit};
use crate::sync::tip;
use crate::{LOCAL, find};

/// Where what a giving up holds waits, in the git folder.
const HELD: &str = "a1pa-sync-held";
/// The list of what waits there, written whole once every copy is.
const MANIFEST: &str = "manifest";
/// Written once all is back: what waits there is no longer needed.
const BACK: &str = "back";

/// How a held path is kept: its bytes copied, a link's target, absent, or the file itself moved
/// aside (one git does not follow, in the way).
#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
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

/// A path held, how, and its index entry to put back (`<mode> <id>`, empty: none to put back).
struct Held {
    path: String,
    kind: Kind,
    entry: String,
}

/// Gives up the merge or rebase of a sync under way in `folder`'s repository, as `record` says
/// it left it, keeping everything someone else did since (see the module). Only the sync's own:
/// one that did not start from `kept` (the reference HEAD was kept under), or that bears
/// another mark, is the user's and stays theirs (`MidOperation`). Without its record, or where
/// giving up would lose something, it stays (`Stays`). What an earlier giving up held and could
/// not write back is written back first.
pub async fn take_back(folder: &Path, kept: &str, record: Option<&Record>) -> Result<(), GitError> {
    let repo = find(folder).await?;
    let (root, git_dir) = (repo.root.as_path(), repo.git_dir.as_path());
    restore_in(root, git_dir).await?;
    let Some(what) = own_kind(git_dir) else {
        return match crate::operation(git_dir) {
            None => Ok(()),
            Some(_) => Err(GitError::MidOperation),
        };
    };
    if !started_from(git_dir, what, root, kept).await {
        return Err(GitError::MidOperation);
    }
    let Some(rec) = record else {
        return Err(GitError::Stays(None));
    };
    if sign(git_dir, what, false).as_deref() != Some(rec.sign.as_str()) {
        return Err(GitError::MidOperation);
    }
    if head_commit(root).await.as_deref() != Some(rec.head.as_str()) {
        return Err(GitError::Stays(None));
    }
    let differ = ["diff", "--name-only", "-z", "--no-renames"];
    // The paths the kept commit has and the index has not: a file git does not follow there is
    // in the way. Asked of git by name: on a system that ignores case, a file the operation
    // follows under another case is no such file.
    let away = [
        "diff",
        "--cached",
        "--name-only",
        "-z",
        "--no-renames",
        "--diff-filter=D",
        kept,
        "--",
    ];
    let (now, tree, gone) = tokio::join!(
        entries(root),
        git(root, &differ, LOCAL),
        git(root, &away, LOCAL),
    );
    let (now, tree, gone) = (now?, tree?, gone?);
    // A path git wrote in bytes that are not UTF-8 (a Linux name) reads otherwise here: nothing
    // of it could be held as it is, and the operation stays.
    let unreadable = |s: &str| s.contains(char::REPLACEMENT_CHARACTER);
    if unreadable(&tree) || unreadable(&gone) || now.iter().any(|(p, _)| unreadable(p)) {
        return Err(GitError::Stays(None));
    }
    // Borrowed from git's output: the paths whose bytes differ from the index.
    let tree: BTreeSet<&str> = tree.split('\0').filter(|p| !p.is_empty()).collect();
    // Borrowed: every path the record, the index or the tree names, each once, a few.
    let paths: BTreeSet<&str> = rec
        .entries
        .iter()
        .chain(&now)
        .map(|(p, _)| p.as_str())
        .chain(tree.iter().copied())
        .collect();
    // Built once: the paths to hold, a few.
    let mut held: Vec<Held> = Vec::new();
    for path in paths {
        let at = root.join(path);
        let (was, is) = (rec.entry(path), find_in(&now, path).map(String::as_str));
        let conflict = find_in(&rec.prints, path);
        let changed = was != is
            || match conflict {
                Some(print) => Print::at(&at) != *print,
                None => tree.contains(path),
            };
        let ours = ours_at(rec, path);
        if !changed || ours.is_some_and(|p| p == Print::at(&at)) {
            continue;
        }
        // Resolved by hand: it means something only inside the operation.
        if conflict.is_some() {
            return Err(GitError::Stays(None));
        }
        let kind = match std::fs::symlink_metadata(&at) {
            Ok(m) if m.file_type().is_symlink() && cfg!(unix) => Kind::Link,
            // A link git would write as a file here: it stays rather than be written another way.
            Ok(m) if m.file_type().is_symlink() => return Err(GitError::Stays(None)),
            // A submodule's: git leaves its files.
            Ok(m) if m.is_dir() => continue,
            Ok(_) => Kind::File,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Kind::Absent,
            Err(_) => return Err(GitError::Stays(None)),
        };
        // The entry someone gave it in the index (`<mode> <id> <status>`), put back after: not
        // one in conflict now (no one entry), nor one of a path a1pa wrote (its own add).
        let entry = is
            .filter(|e| was != is && !e.starts_with('U') && ours.is_none())
            .and_then(|e| {
                let mut f = e.split(' ');
                // Allocated: the entry as the list keeps it, once a path.
                Some(format!("{} {}", f.next()?, f.next()?))
            })
            .unwrap_or_default();
        held.push(Held {
            // Owned: the list outlives git's output.
            path: path.to_string(),
            kind,
            entry,
        });
    }
    let away = untracked(root, &gone, &held).await?;
    hold(root, git_dir, &mut held, &away)?;
    // Back as the operation left them, so that git gives it up: the index's version; out of the
    // index, out of the way (its bytes are held).
    for h in held.iter().filter(|h| h.kind != Kind::Aside) {
        let index = ["--literal-pathspecs", "checkout", "--", h.path.as_str()];
        if git(root, &index, LOCAL).await.is_err() && h.kind != Kind::Absent {
            let _ = std::fs::remove_file(root.join(&h.path));
        }
    }
    if let Err(e) = git(root, &[what, "--abort"], LOCAL).await {
        // Nothing given up: everything as it was before.
        restore_in(root, git_dir).await?;
        let words = match e {
            GitError::Failed(words) => words,
            // Owned: the error said in words.
            other => other.to_string(),
        };
        return Err(GitError::Stays(Some(words)));
    }
    restore_in(root, git_dir).await
}

/// The paths of `gone` git says it does not follow (ignored ones too) and that the list does not
/// hold already: files in the way of giving up. A folder in the way is none: git refuses to give
/// up over it, and the operation stays.
async fn untracked(root: &Path, gone: &str, held: &[Held]) -> Result<Vec<String>, GitError> {
    // Borrowed from git's output: the paths, a few.
    let paths: Vec<&str> = gone
        .split('\0')
        .filter(|p| !p.is_empty())
        .filter(|p| !held.iter().any(|h| h.path == *p))
        .filter(|p| std::fs::symlink_metadata(root.join(p)).is_ok_and(|m| !m.is_dir()))
        .collect();
    if paths.is_empty() {
        return Ok(Vec::new());
    }
    // A few words, once.
    let mut args = vec!["--literal-pathspecs", "ls-files", "--others", "-z", "--"];
    args.extend(paths);
    let out = git(root, &args, LOCAL).await?;
    // Owned: the list outlives git's output.
    Ok(out
        .split('\0')
        .filter(|p| !p.is_empty())
        .map(str::to_string)
        .collect())
}

/// Holds every path of `held` and each file of `away` in the git folder, before the tree is
/// touched: copies first, then the list, written whole, then the files in the way moved aside.
/// One that cannot be held leaves everything as it was, and the operation stays.
fn hold(
    root: &Path,
    git_dir: &Path,
    held: &mut Vec<Held>,
    away: &[String],
) -> Result<(), GitError> {
    let dir = git_dir.join(HELD);
    let refuse = |dir: &Path| {
        let _ = std::fs::remove_dir_all(dir);
        GitError::Stays(None)
    };
    if std::fs::create_dir_all(&dir).is_err() {
        return Err(refuse(&dir));
    }
    for (n, h) in held.iter().enumerate() {
        let (from, to) = (root.join(&h.path), dir.join(n.to_string()));
        let copied = match h.kind {
            Kind::File => std::fs::copy(&from, &to).map(drop),
            Kind::Link => std::fs::read_link(&from)
                .and_then(|t| std::fs::write(&to, t.as_os_str().as_encoded_bytes())),
            Kind::Absent | Kind::Aside => Ok(()),
        };
        if copied.is_err() {
            return Err(refuse(&dir));
        }
    }
    let first_aside = held.len();
    for path in away {
        held.push(Held {
            // Owned: the list keeps it.
            path: path.clone(),
            kind: Kind::Aside,
            entry: String::new(),
        });
    }
    // Allocated: the list, once.
    let mut list = Vec::new();
    for h in held.iter() {
        for part in [h.kind.tag(), h.path.as_str(), h.entry.as_str()] {
            list.extend_from_slice(part.as_bytes());
            list.push(0);
        }
    }
    let tmp = dir.join("manifest.new");
    let listed =
        std::fs::write(&tmp, &list).and_then(|()| std::fs::rename(&tmp, dir.join(MANIFEST)));
    if listed.is_err() {
        return Err(refuse(&dir));
    }
    for (n, h) in held.iter().enumerate().skip(first_aside) {
        if std::fs::rename(root.join(&h.path), dir.join(n.to_string())).is_err() {
            // The ones moved go back with the list: nothing given up. One that does not stays
            // there, listed, for the next try.
            return match restore_dir(root, &dir, false) {
                Ok(_) => Err(refuse(&dir)),
                Err(e) => Err(e),
            };
        }
    }
    Ok(())
}

/// Writes back what a giving up in `folder`'s repository held and did not write back (a failure,
/// a1pa closed halfway): every path as it was held, its index entry put back. Answers whether
/// there was any. Called before a sync cut short is taken up again.
pub async fn restore_held(folder: &Path) -> Result<bool, GitError> {
    let repo = find(folder).await?;
    let there = repo.git_dir.join(HELD).is_dir();
    restore_in(&repo.root, &repo.git_dir).await?;
    Ok(there)
}

/// Writes back what waits in the git folder `git_dir`, if anything does, then lets it go; what
/// does not write back stays there (the system's words), for the next try.
async fn restore_in(root: &Path, git_dir: &Path) -> Result<(), GitError> {
    let dir = git_dir.join(HELD);
    if !dir.is_dir() {
        return Ok(());
    }
    let entries = restore_dir(root, &dir, true)?;
    if !entries.is_empty() {
        crate::uncommit::feed(root, &["update-index", "-z", "--index-info"], entries).await?;
    }
    // Back: written first, so a stop before the folder goes never writes it all again.
    let _ = std::fs::write(dir.join(BACK), b"");
    if let Err(e) = std::fs::remove_dir_all(&dir) {
        // Owned: the system's words, in the error.
        return Err(GitError::System(e.to_string()));
    }
    Ok(())
}

/// Writes back each path the list in `dir` names (`all`: every one; else only the files moved
/// aside), all of them whatever fails, and answers the index entries to put back (as
/// `update-index --index-info` reads them); the first failure, once all were tried. A list
/// never written (a stop before it) names nothing: the tree was not touched yet.
fn restore_dir(root: &Path, dir: &Path, all: bool) -> Result<Vec<u8>, GitError> {
    // Allocated: the index entries, as git reads them.
    let mut entries = Vec::new();
    if dir.join(BACK).exists() {
        return Ok(entries);
    }
    let Ok(list) = std::fs::read(dir.join(MANIFEST)) else {
        return Ok(entries);
    };
    let text = String::from_utf8_lossy(&list);
    let mut f = text.split('\0');
    let mut failed = None;
    let mut n = 0usize;
    while let (Some(tag), Some(path), Some(entry)) = (f.next(), f.next(), f.next()) {
        let (Some(kind), at, from) = (Kind::of(tag), root.join(path), dir.join(n.to_string()))
        else {
            break;
        };
        n += 1;
        if !all && kind != Kind::Aside {
            continue;
        }
        let parent = || at.parent().map_or(Ok(()), std::fs::create_dir_all);
        let put = match kind {
            Kind::File => parent().and_then(|()| std::fs::copy(&from, &at).map(drop)),
            Kind::Link => link_back(&from, &at),
            Kind::Absent if at.is_file() => std::fs::remove_file(&at),
            Kind::Absent => Ok(()),
            // Moved back over what git wrote there; never there yet: nothing to move.
            Kind::Aside if from.exists() => parent().and_then(|()| std::fs::rename(&from, &at)),
            Kind::Aside => Ok(()),
        };
        if let Err(e) = put {
            // Owned: the system's words, in the error.
            failed.get_or_insert_with(|| GitError::System(e.to_string()));
        }
        // An entry of another shape (a list damaged on disk) is not put back: the file is.
        if let Some((mode, id)) = entry.split_once(' ') {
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
    }
    failed.map_or(Ok(entries), Err)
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

/// Whether the merge or rebase under way (`what`) started from the commit `kept` names: the
/// sync's own, not one of the user's.
async fn started_from(git_dir: &Path, what: &str, root: &Path, kept: &str) -> bool {
    // Read whole: a commit's id, a line.
    let from = match what {
        "rebase" => ["rebase-merge", "rebase-apply"]
            .iter()
            .find_map(|d| std::fs::read_to_string(git_dir.join(d).join("orig-head")).ok()),
        _ => std::fs::read_to_string(git_dir.join("ORIG_HEAD")).ok(),
    };
    let Some(from) = from else { return false };
    tip(root, kept)
        .await
        .is_some_and(|k| k.trim() == from.trim())
}
