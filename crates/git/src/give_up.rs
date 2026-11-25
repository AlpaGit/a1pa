//! A sync's integration given up without losing anything anyone did since (`take_back`), as its
//! record says it left it (`record`): every path whose index entry or bytes changed since, but
//! a1pa's own writes still as written, is held, put back as the operation left it (git refuses
//! to give up over it otherwise), the operation given up, then its bytes and its index entry
//! written back; a file git does not follow where the kept commit has one (recreated where the
//! other side deleted it) waits aside meanwhile.
//!
//! What is held waits on disk, never in memory only: in the git folder (`HELD`), listed
//! (`manifest`) before the tree is touched, then each file moved there whole (copied where it
//! cannot be moved), gone once all is written back. A file moved away leaves its place empty, and
//! git puts the index's version back only where it still is: nothing written there meanwhile is
//! ever written over. The list says, for each path, what each step leaves there (its place
//! emptied, the index's version put back, then what giving up writes), known before the step:
//! written back only over one of those, never over what someone wrote since (a1pa closed halfway,
//! then an editor saved the file), whose own version then goes beside it (`<name>.kept.<ext>`),
//! said. A failure, or a1pa closed halfway, leaves it there; the next giving up, or the sync taken
//! up again (`restore_held`), writes it back first. Git runs to its end there whatever becomes of
//! a1pa (`settled`): an index is never left locked. Giving up writes over nothing the operation
//! did not touch: a file someone changes meanwhile stays theirs, or keeps the operation as it is.
//!
//! It never forces: a conflict someone resolved by hand (the resolution means something only
//! inside the operation), a file it cannot read or hold, HEAD moved since, no record, git's
//! refusal: the operation stays as it is (`GitError::Stays`).

use std::collections::BTreeSet;
use std::path::Path;

mod back;
mod copy;
mod end;

use crate::record::{Record, checkout_print, entries, find_in, ours_at, own_kind, sign};
use crate::run::{GitError, git};
use crate::settled::git_settled;
use crate::snapshot::{Print, head_commit};
use crate::sync::tip;
use crate::{LOCAL, find};
pub use back::restore_held;
use back::{HELD, Held, Kind, list, now_print, restore_in};

/// Gives up the merge or rebase of a sync under way in `folder`'s repository, as `record` says
/// it left it, keeping everything someone else did since (see the module). Only the sync's own:
/// one that did not start from `kept` (the reference HEAD was kept under), or that bears
/// another mark, is the user's and stays theirs (`MidOperation`). Without its record, or where
/// giving up would lose something, it stays (`Stays`). What an earlier giving up held and could
/// not write back is written back first. Each path someone wrote while it was held, and where
/// its held version went beside it, joins `beside`, whatever comes of the rest: the line says it.
pub async fn take_back(
    folder: &Path,
    kept: &str,
    record: Option<&Record>,
    beside: &mut Vec<(String, String)>,
) -> Result<(), GitError> {
    let repo = find(folder).await?;
    let (root, git_dir) = (repo.root.as_path(), repo.git_dir.as_path());
    // A git a1pa left to run on alone still at work: nothing is written under it.
    if crate::settled::left_running(git_dir) {
        return Err(GitError::Timeout);
    }
    // A giving up begun and refused on its way back (a hook that says no): the rebase stays as
    // it is, and what it held goes back now rather than wait for a try that will not come.
    if let Err(e) = end::finish_begun(root, git_dir).await {
        if let GitError::Stays(_) = e {
            beside.extend(restore_in(root, git_dir, None).await?);
        }
        return Err(e);
    }
    beside.extend(restore_in(root, git_dir, None).await?);
    let Some(what) = own_kind(git_dir) else {
        return match crate::operation(git_dir) {
            None => Ok(()),
            Some(_) => Err(GitError::MidOperation),
        };
    };
    match started_from(git_dir, what, root, kept).await {
        Some(true) => {}
        Some(false) => return Err(GitError::MidOperation),
        // Unread an instant (a file another program holds): never taken for the user's, tried
        // again later.
        None => return Err(GitError::Timeout),
    }
    let Some(rec) = record else {
        // Kept as it is, the sync's own: a rebase bears its mark from now on, so one the user
        // gives up and starts again from the same commit is never taken for it (`from_kept`).
        if what == "rebase" {
            let _ = sign(git_dir, what, true);
        }
        return Err(GitError::Stays(None));
    };
    match sign(git_dir, what, false) {
        Some(sign) if sign == rec.sign => {}
        Some(_) => return Err(GitError::MidOperation),
        // A merge's mark unread an instant (its `MERGE_HEAD` is there): tried again later. A
        // rebase without the mark is one the user started again.
        None if what == "merge" => return Err(GitError::Timeout),
        None => return Err(GitError::MidOperation),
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
    // The paths whose bytes differ from the index are read alone, first: listing them refreshes
    // the index's stat data of a file touched but not changed (a touch is no change here), which
    // writes the index, and under Windows a git that opens the index while it is replaced fails.
    // The other reads only read it, side by side.
    let tree = git(root, &differ, LOCAL).await;
    let (now, gone) = tokio::join!(entries(root), git(root, &away, LOCAL));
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
            // A submodule's: git leaves its files; its index entry alone is held, where someone
            // staged it.
            Ok(m) if m.is_dir() && at.join(".git").exists() && was != is => Kind::Absent,
            Ok(m) if m.is_dir() && at.join(".git").exists() => continue,
            // A folder someone made of a file: what is in it is not held one by one.
            Ok(m) if m.is_dir() => return Err(GitError::Stays(None)),
            Ok(_) => Kind::File,
            // Under a file someone made of a folder: putting the folder back would take it.
            Err(e) if e.kind() == std::io::ErrorKind::NotFound && under_file(root, path) => {
                return Err(GitError::Stays(None));
            }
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
            left: Vec::new(),
        });
    }
    let away = untracked(root, &gone, &held).await?;
    // What each step writes at each path, known before the tree is touched and listed with it:
    // a1pa closed (or ended) while git writes there never takes git's writing for someone's.
    // Holding a file moves it away (its place empty), putting back writes the index's version
    // (none there: nothing), giving up the kept commit's; a file moved aside is put back by
    // giving up alone.
    // Built once: the index's version of each path held, which putting back writes.
    let mut puts = Vec::with_capacity(held.len());
    for h in held.iter_mut() {
        // Allocated: the objects' names, twice a path.
        let index = checkout_print(root, &format!(":0:{}", h.path)).await;
        let put = match index {
            Print::Absent if h.kind == Kind::Absent => now_print(&root.join(&h.path)),
            print => print,
        };
        let after = checkout_print(root, &format!("{kept}:{}", h.path)).await;
        h.left = match h.kind {
            Kind::File => vec![Print::Absent, put, after],
            _ => vec![put, after],
        };
        puts.push(put);
    }
    // Built once: each file in the way, and what giving up writes there.
    let mut aside = Vec::with_capacity(away.len());
    for path in away {
        // Allocated: as above.
        let after = checkout_print(root, &format!("{kept}:{path}")).await;
        aside.push((path, after));
    }
    let dir = git_dir.join(HELD);
    let how = hold(root, &dir, &mut held, aside)?;
    // Back as the operation left them, so that git gives it up: the index's version, written by
    // git right after, where a file moved away left its place empty (one someone writes there
    // meanwhile is never written over: git refuses to give up over it, or the list says it is
    // theirs). A file that could only be copied is written over once it is seen as it was
    // copied (its size and time, read in an instant: someone writing meanwhile keeps the
    // operation as it is). Out of the index, out of the way: nothing to write.
    let still = held
        .iter()
        .zip(&how)
        .all(|(h, t)| !matches!(t, Taken::Copied(was) if stamp(&root.join(&h.path)) != *was));
    if !still {
        return Err(let_go(root, &dir, &held, &how));
    }
    // Allocated: the paths as git reads them, written over and into an empty place, once.
    let (mut over, mut empty) = (Vec::new(), Vec::new());
    for ((h, t), put) in held.iter().zip(&how).zip(&puts) {
        if h.kind == Kind::Aside {
            continue;
        }
        let paths = match (put, h.kind, t) {
            (Print::Absent | Print::Folder, Kind::Absent, _) => continue,
            (Print::Absent | Print::Folder, _, Taken::Moved) => continue,
            (Print::Absent | Print::Folder, _, _) => {
                let _ = std::fs::remove_file(root.join(&h.path));
                continue;
            }
            (_, Kind::Absent, _) | (_, _, Taken::Moved) => &mut empty,
            _ => &mut over,
        };
        paths.extend_from_slice(h.path.as_bytes());
        paths.push(0);
    }
    for (paths, force) in [(&over, true), (&empty, false)] {
        if paths.is_empty() {
            continue;
        }
        // A path it could not write stays as it was: giving up then refuses over it, or the
        // list says what was there.
        let args = ["checkout-index", "--index", "-z", "--stdin", "--force"];
        let args = if force { &args[..] } else { &args[..4] };
        if git_settled(root, git_dir, args, Some(paths)).await == Err(GitError::Timeout) {
            // Git still owns the checkout: keep the held files for a retry after it ends.
            return Err(GitError::Timeout);
        }
    }
    #[cfg(test)]
    if crate::tests_cut::cut_here(root) {
        return Err(GitError::Stopped);
    }
    if let Err(e) = end::give_up(root, git_dir, what).await {
        // Git still at work past its time: nothing is written back over what it writes, the list
        // waits for the next try (which waits for git).
        if crate::settled::left_running(git_dir) {
            return Err(GitError::Timeout);
        }
        // Given up, back on its branch at the next try: what was held goes back now.
        if e == GitError::Timeout {
            beside.extend(restore_in(root, git_dir, Some(&held)).await?);
            return Err(GitError::Timeout);
        }
        // Nothing given up, or a step past the reset that git refuses: what was held back as it
        // was, the operation kept as it is, in git's words.
        beside.extend(restore_in(root, git_dir, Some(&held)).await?);
        let words = match e {
            GitError::Failed(words) => Some(words),
            GitError::Stays(words) => words,
            // Owned: the error said in words.
            other => Some(other.to_string()),
        };
        return Err(GitError::Stays(words));
    }
    beside.extend(restore_in(root, git_dir, Some(&held)).await?);
    Ok(())
}

/// Nothing given up, the tree untouched but for the files moved away: they go back into their
/// places, and what was held goes. Answers the error that says so (`Stays`; `NotBack` for a file
/// that does not go back, someone having written in its place, left listed for the next try).
fn let_go(root: &Path, dir: &Path, held: &[Held], how: &[Taken]) -> GitError {
    if let Err(e) = put_back(root, dir, held, how) {
        return e;
    }
    let _ = std::fs::remove_dir_all(dir);
    GitError::Stays(None)
}

/// Each file `hold` moved away (`how`) moved back into its place, never over what came there
/// meanwhile, all of them whatever fails. The first that does not go back is said (`NotBack`).
fn put_back(root: &Path, dir: &Path, held: &[Held], how: &[Taken]) -> Result<(), GitError> {
    let mut failed = None;
    for (n, (h, t)) in held.iter().zip(how).enumerate() {
        // Allocated: the held name, once a path.
        let from = dir.join(n.to_string());
        let moved = *t == Taken::Moved && from.exists();
        if moved && crate::move_new(&from, &root.join(&h.path)).is_err() {
            // Owned: the path, in the error.
            failed.get_or_insert_with(|| GitError::NotBack(h.path.clone()));
        }
    }
    failed.map_or(Ok(()), Err)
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

/// How `hold` took a path of the list. Copy: a tag, or a size and a time.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Taken {
    /// The file itself moved into the held folder: its place is empty, and git writes there only
    /// while it still is (nothing anyone writes meanwhile is ever written over).
    Moved,
    /// Its bytes, or a link's target, copied (a file that could not be moved: the git folder on
    /// another disk, a program that holds it), as it was then: git writes over it once it is
    /// seen unchanged.
    Copied(Stamp),
    /// Nothing of it to hold: absent, or only its index entry.
    Left,
}

/// Holds every path of `held` and each file of `away` (with what giving up writes there) in
/// `dir` (the git folder's `HELD`): the list first, written whole, before the tree is touched,
/// then each file moved there (copied where it cannot be moved), and the files in the way moved
/// aside. Answers how each path was taken, in the list's order. One that cannot be held, or
/// changes while it is copied, leaves everything as it was (the moved files back in their
/// places), and the operation stays.
fn hold(
    root: &Path,
    dir: &Path,
    held: &mut Vec<Held>,
    away: Vec<(String, Print)>,
) -> Result<Vec<Taken>, GitError> {
    let refuse = |dir: &Path| {
        let _ = std::fs::remove_dir_all(dir);
        GitError::Stays(None)
    };
    if std::fs::create_dir_all(dir).is_err() {
        return Err(refuse(dir));
    }
    // A link's target is copied, the tree still untouched; the link stays (git writes over it).
    // Built once: how each path is taken, a few.
    let mut how = Vec::with_capacity(held.len() + away.len());
    for (n, h) in held.iter().enumerate() {
        let taken = match h.kind {
            Kind::Link => {
                // Allocated: the copy's name, a number, once a link.
                let (from, to) = (root.join(&h.path), dir.join(n.to_string()));
                let before = stamp(&from);
                let copied = std::fs::read_link(&from)
                    .and_then(|t| std::fs::write(&to, t.as_os_str().as_encoded_bytes()));
                if copied.is_err() || stamp(&from) != before {
                    return Err(refuse(dir));
                }
                Taken::Copied(before)
            }
            Kind::File | Kind::Aside => Taken::Moved,
            Kind::Absent => Taken::Left,
        };
        how.push(taken);
    }
    // Moved aside, its place is empty: a1pa's own doing.
    held.extend(away.into_iter().map(|(path, after)| Held {
        path,
        kind: Kind::Aside,
        entry: String::new(),
        left: vec![Print::Absent, after],
    }));
    how.resize(held.len(), Taken::Moved);
    if list(dir, held).is_err() {
        return Err(refuse(dir));
    }
    for n in 0..held.len() {
        if how[n] != Taken::Moved {
            continue;
        }
        // Allocated: the held name and the path, once a file.
        let (from, to) = (root.join(&held[n].path), dir.join(n.to_string()));
        if crate::move_new(&from, &to).is_ok() {
            continue;
        }
        // Not moved: a file the list holds is copied, as it is; a file in the way stays.
        let before = stamp(&from);
        // Allocated: a provisional name in the held folder, once a copy. Recovery only reads
        // the final name: a stop halfway through copying never publishes partial user bytes.
        let tmp = dir.join(format!("{n}.new"));
        let ready = held[n].kind == Kind::File
            && std::fs::copy(&from, &tmp).is_ok()
            && stamp(&from) == before;
        // Copying did not empty the original's place. Publish that fact before the backup:
        // recovery must never take a later deletion there for our own move.
        if ready && held[n].left.first() == Some(&Print::Absent) {
            held[n].left.remove(0);
        }
        let kept = ready && list(dir, held).is_ok() && crate::move_new(&tmp, &to).is_ok();
        if !kept {
            let _ = std::fs::remove_file(&tmp);
            how[n] = Taken::Left;
            return Err(match put_back(root, dir, held, &how) {
                Ok(()) => refuse(dir),
                Err(e) => e,
            });
        }
        how[n] = Taken::Copied(before);
    }
    Ok(how)
}

/// What a path is, read in an instant (never its bytes): its size and its time; a folder is one
/// whatever its time (what is in a submodule changes it); None: nothing there.
type Stamp = Option<(u64, Option<std::time::SystemTime>)>;

fn stamp(path: &Path) -> Stamp {
    let m = std::fs::symlink_metadata(path).ok()?;
    match m.is_dir() {
        true => Some((0, None)),
        false => Some((m.len(), m.modified().ok())),
    }
}

/// Whether a folder above `path` (from the top `root`) is a file now: someone made a file of it.
fn under_file(root: &Path, path: &str) -> bool {
    Path::new(path)
        .ancestors()
        .skip(1)
        .filter(|a| !a.as_os_str().is_empty())
        // Allocated: each folder's path, a few.
        .any(|a| std::fs::symlink_metadata(root.join(a)).is_ok_and(|m| !m.is_dir()))
}

/// Whether the merge or rebase under way in `folder`'s repository is the sync's that was kept as
/// it is with no record: started from the commit `kept` names (one the user started from
/// elsewhere is theirs), and for a rebase, bearing the mark its giving up left (one the user
/// started again from the same commit has none).
pub async fn from_kept(folder: &Path, kept: &str) -> bool {
    let Ok(repo) = find(folder).await else {
        return false;
    };
    match own_kind(&repo.git_dir) {
        Some("rebase") if sign(&repo.git_dir, "rebase", false).is_none() => false,
        // Unread an instant: still the sync's, its pause kept until it is read.
        Some(what) => started_from(&repo.git_dir, what, &repo.root, kept).await != Some(false),
        None => false,
    }
}

/// Whether the merge or rebase under way (`what`) started from the commit `kept` names: the
/// sync's own, not one of the user's (None: where it started from unread).
async fn started_from(git_dir: &Path, what: &str, root: &Path, kept: &str) -> Option<bool> {
    // Read whole: a commit's id, a line.
    let from = match what {
        "rebase" => ["rebase-merge", "rebase-apply"]
            .iter()
            .find_map(|d| std::fs::read_to_string(git_dir.join(d).join("orig-head")).ok()),
        _ => std::fs::read_to_string(git_dir.join("ORIG_HEAD")).ok(),
    }?;
    Some(
        tip(root, kept)
            .await
            .is_some_and(|k| k.trim() == from.trim()),
    )
}
