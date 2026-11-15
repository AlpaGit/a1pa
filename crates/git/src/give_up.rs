//! A sync's integration given up without losing anything anyone did since (`take_back`), as its
//! record says it left it (`record`): every path whose index entry or bytes changed since, but
//! a1pa's own writes still as written, is held, put back as the operation left it (git refuses
//! to give up over it otherwise), the operation given up, then its bytes and its index entry
//! written back; a file git does not follow where the kept commit has one (recreated where the
//! other side deleted it) waits aside meanwhile.
//!
//! What is held waits on disk, never in memory only: in the git folder (`HELD`), copied whole and
//! listed (`manifest`) before the tree is touched, gone once all is written back. The list says,
//! for each path, what each step writes there (the index's version put back, then what giving up
//! writes), known before the step: written back only over one of those, never over what someone
//! wrote since (a1pa closed halfway, then an editor saved the file), whose own version then goes
//! beside it (`<name>.kept.<ext>`), said. A failure, or a1pa closed halfway, leaves it there; the
//! next giving up, or the sync taken up again (`restore_held`), writes it back first. Git runs to
//! its end there whatever becomes of a1pa (`settled`): an index is never left locked. Giving up
//! writes over nothing the operation did not touch: a file someone changes meanwhile stays
//! theirs, or keeps the operation as it is.
//!
//! It never forces: a conflict someone resolved by hand (the resolution means something only
//! inside the operation), a file it cannot read or hold, HEAD moved since, no record, git's
//! refusal: the operation stays as it is (`GitError::Stays`).

use std::collections::BTreeSet;
use std::path::Path;

mod back;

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
/// not write back is written back first. Answers each path someone wrote while it was held, and
/// where its held version went beside it.
pub async fn take_back(
    folder: &Path,
    kept: &str,
    record: Option<&Record>,
) -> Result<Vec<(String, String)>, GitError> {
    let repo = find(folder).await?;
    let (root, git_dir) = (repo.root.as_path(), repo.git_dir.as_path());
    let mut beside = restore_in(root, git_dir, None).await?;
    let Some(what) = own_kind(git_dir) else {
        return match crate::operation(git_dir) {
            None => Ok(beside),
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
            // A submodule's: git leaves its files; its index entry alone is held.
            Ok(m) if m.is_dir() => Kind::Absent,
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
            left: Vec::new(),
        });
    }
    let away = untracked(root, &gone, &held).await?;
    // What each step writes at each path, known before the tree is touched and listed with it:
    // a1pa closed (or ended) while git writes there never takes git's writing for someone's.
    // Putting back writes the index's version (none there: the file goes), giving up the kept
    // commit's; a file moved aside is put back by giving up alone.
    for h in held.iter_mut() {
        // Allocated: the objects' names, twice a path.
        let index = checkout_print(root, &format!(":0:{}", h.path)).await;
        let put = match index {
            Print::Absent if h.kind == Kind::Absent => now_print(&root.join(&h.path)),
            print => print,
        };
        h.left = vec![
            put,
            checkout_print(root, &format!("{kept}:{}", h.path)).await,
        ];
    }
    // Built once: each file in the way, and what giving up writes there.
    let mut aside = Vec::with_capacity(away.len());
    for path in away {
        // Allocated: as above.
        let after = checkout_print(root, &format!("{kept}:{path}")).await;
        aside.push((path, after));
    }
    let dir = git_dir.join(HELD);
    let copies = hold(root, &dir, &mut held, aside)?;
    // Back as the operation left them, so that git gives it up: each still as it was copied
    // (someone writing meanwhile keeps the operation as it is), then the index's version, by one
    // git right after the copies; out of the index, out of the way (its bytes are held).
    let still = held
        .iter()
        .zip(&copies)
        .all(|(h, was)| h.kind == Kind::Aside || now_print(&root.join(&h.path)) == *was);
    if !still {
        return Err(let_go(root, &dir, &held));
    }
    // Allocated: the paths as git reads them, once.
    let mut indexed = Vec::new();
    for h in held.iter().filter(|h| h.kind != Kind::Aside) {
        if matches!(h.left[0], Print::Absent | Print::Folder) {
            if h.kind != Kind::Absent {
                let _ = std::fs::remove_file(root.join(&h.path));
            }
        } else {
            indexed.extend_from_slice(h.path.as_bytes());
            indexed.push(0);
        }
    }
    if !indexed.is_empty() {
        // A path it could not write stays as it was: giving up then refuses over it, or the
        // list says what was there.
        let args = ["checkout-index", "--index", "--force", "-z", "--stdin"];
        let _ = git_settled(root, git_dir, &args, Some(&indexed)).await;
    }
    #[cfg(test)]
    if crate::tests_cut::cut_here(root) {
        return Err(GitError::Stopped);
    }
    if let Err(e) = give_up(root, git_dir, what).await {
        // Nothing given up: everything as it was before.
        restore_in(root, git_dir, Some(&held)).await?;
        let words = match e {
            GitError::Failed(words) => words,
            // Owned: the error said in words.
            other => other.to_string(),
        };
        return Err(GitError::Stays(Some(words)));
    }
    beside.extend(restore_in(root, git_dir, Some(&held)).await?);
    Ok(beside)
}

/// Gives up the merge or rebase under way (`what`) without writing over anything the operation
/// did not touch: a merge by `merge --abort`; a rebase by going back to the commit it started
/// from by a reset that refuses rather than write over someone's change (`--merge`, where
/// `rebase --abort` writes over every file), then leaving it, back on its branch.
async fn give_up(root: &Path, git_dir: &Path, what: &str) -> Result<(), GitError> {
    if what == "merge" {
        return git_settled(root, git_dir, &["merge", "--abort"], None)
            .await
            .map(drop);
    }
    // Read whole: a commit's id and the branch's name, a line each; owned past the files.
    let read = |name: &str| {
        ["rebase-merge", "rebase-apply"]
            .iter()
            .find_map(|d| std::fs::read_to_string(git_dir.join(d).join(name)).ok())
            .map(|s| s.trim().to_string())
    };
    let (Some(from), Some(branch)) = (read("orig-head"), read("head-name")) else {
        return Err(GitError::Stays(None));
    };
    git_settled(root, git_dir, &["reset", "--quiet", "--merge", &from], None).await?;
    git_settled(root, git_dir, &["rebase", "--quit"], None).await?;
    if branch.starts_with("refs/heads/") {
        // Back on its branch where the rebase found it, as `rebase --abort` leaves it.
        let args = ["update-ref", "-m", "a1pa: sync given up", &branch, &from];
        git_settled(root, git_dir, &args, None).await?;
        git_settled(root, git_dir, &["symbolic-ref", "HEAD", &branch], None).await?;
    }
    Ok(())
}

/// Nothing given up, the tree untouched but for the files moved aside: they go back, and what
/// was held goes. Answers the error that says so (`Stays`; `NotBack` for a file that does not
/// go back, left listed for the next try).
fn let_go(root: &Path, dir: &Path, held: &[Held]) -> GitError {
    for (n, h) in held.iter().enumerate() {
        // Allocated: the copy's name, once a path.
        let from = dir.join(n.to_string());
        if h.kind == Kind::Aside
            && from.exists()
            && std::fs::rename(&from, root.join(&h.path)).is_err()
        {
            // Owned: the path, in the error.
            return GitError::NotBack(h.path.clone());
        }
    }
    let _ = std::fs::remove_dir_all(dir);
    GitError::Stays(None)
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

/// Holds every path of `held` and each file of `away` (with what giving up writes there) in
/// `dir` (the git folder's `HELD`), before the tree is touched: copies first, then the list,
/// written whole, then the files in the way moved aside. Answers what each path of `held` held,
/// as it was copied. One that cannot be held leaves everything as it was, and the operation
/// stays.
fn hold(
    root: &Path,
    dir: &Path,
    held: &mut Vec<Held>,
    away: Vec<(String, Print)>,
) -> Result<Vec<Print>, GitError> {
    let refuse = |dir: &Path| {
        let _ = std::fs::remove_dir_all(dir);
        GitError::Stays(None)
    };
    if std::fs::create_dir_all(dir).is_err() {
        return Err(refuse(dir));
    }
    // Built once: what each path held as copied, a few.
    let mut copies = Vec::with_capacity(held.len());
    for (n, h) in held.iter().enumerate() {
        // Allocated: each copy's name, a number, once a path.
        let (from, to) = (root.join(&h.path), dir.join(n.to_string()));
        let copied = match h.kind {
            Kind::File => std::fs::copy(&from, &to).map(|_| Print::at(&to)),
            Kind::Link => std::fs::read_link(&from).and_then(|t| {
                let target = t.as_os_str().as_encoded_bytes();
                std::fs::write(&to, target).map(|()| Print::of(target))
            }),
            Kind::Absent | Kind::Aside => Ok(now_print(&from)),
        };
        match copied {
            Ok(print) => copies.push(print),
            Err(_) => return Err(refuse(dir)),
        }
    }
    let first_aside = held.len();
    // Moved aside, its place is empty: a1pa's own doing.
    held.extend(away.into_iter().map(|(path, after)| Held {
        path,
        kind: Kind::Aside,
        entry: String::new(),
        left: vec![Print::Absent, after],
    }));
    if list(dir, held).is_err() {
        return Err(refuse(dir));
    }
    for (n, h) in held.iter().enumerate().skip(first_aside) {
        // Allocated: the copy's name, once a file moved.
        if std::fs::rename(root.join(&h.path), dir.join(n.to_string())).is_err() {
            // The ones moved go back: nothing given up. One that does not stays there, listed,
            // for the next try.
            for (k, back) in held
                .iter()
                .enumerate()
                .skip(first_aside)
                .take(n - first_aside)
            {
                // Allocated: as above.
                if std::fs::rename(dir.join(k.to_string()), root.join(&back.path)).is_err() {
                    // Owned: the path, in the error.
                    return Err(GitError::NotBack(back.path.clone()));
                }
            }
            return Err(refuse(dir));
        }
    }
    Ok(copies)
}

/// Whether the merge or rebase under way in `folder`'s repository started from the commit `kept`
/// names (a sync's, cut before its record: one the user started from elsewhere is theirs).
pub async fn from_kept(folder: &Path, kept: &str) -> bool {
    let Ok(repo) = find(folder).await else {
        return false;
    };
    match own_kind(&repo.git_dir) {
        Some(what) => started_from(&repo.git_dir, what, &repo.root, kept).await,
        None => false,
    }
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
