//! Undo: the repository put back as it was kept, only where the resolution changed it, and
//! only what still holds what the resolution left. An Undo that stopped halfway (a file held by
//! another program) is taken up again where it stopped.

use std::path::Path;
use std::time::Duration;

use super::{Folder, Kept, Print, Snapshot, head_commit, keep, put, refs, state_file};
use crate::run::{GitError, command, git};
use crate::{LOCAL, Repo};

/// How long Undo waits for another git to let go of the index, a try every tenth of a second.
const LOCK_TRIES: u32 = 10;

/// What a file is put back to.
enum Back<'s> {
    Bytes(&'s Kept),
    /// Its entry in the index put back (or nothing, when it has none).
    Index,
}

/// Puts `snap` back in the repository: refused when the repository or a branch the operation
/// moved moved since, when what the operation left could not be read, or while another git
/// holds the index.
pub(crate) async fn restore(repo: &Repo, snap: &Snapshot) -> Result<(), GitError> {
    let (root, dir) = (repo.root.as_path(), repo.git_dir.as_path());
    // The system's words, as git's would be.
    let failed = |e: std::io::Error| GitError::Failed(e.to_string());
    if snap.after.as_ref().is_some_and(|a| a.unread) {
        return Err(GitError::Unread);
    }
    let now = head_commit(root).await;
    let expected = snap.after.as_ref().map_or(&snap.head_sha, |a| &a.head);
    // HEAD where the operation left it, or already back where it was (an Undo that stopped
    // halfway, its references put back): anything else moved since.
    if now.as_deref() != Some(expected.as_str()) && now.as_deref() != Some(snap.head_sha.as_str()) {
        return Err(GitError::Moved);
    }
    // The references still to put back, decided before anything changes.
    let moved = match &snap.after {
        Some(after) => refs::still_moved(root, &after.moved).await?,
        None => Vec::new(),
    };
    let plan = plan(root, snap).await?;
    // The index's lock first: another git at work stops everything here, before any change. It
    // usually lets go within a moment.
    let lock = dir.join("index.lock");
    let mut tries = 0;
    let mut held = loop {
        match std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&lock)
        {
            Ok(held) => break held,
            Err(_) if tries < LOCK_TRIES => {
                tries += 1;
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
            Err(_) => return Err(GitError::Locked),
        }
    };
    let release = |lock: &Path| {
        let _ = std::fs::remove_file(lock);
    };
    // The references, all or none, then HEAD.
    if let Err(e) = refs::put_back(root, &moved).await {
        release(&lock);
        return Err(e);
    }
    let head = match &snap.head {
        Some(branch) => git(root, &["symbolic-ref", "HEAD", branch], LOCAL).await,
        None => {
            let args = ["update-ref", "--no-deref", "HEAD", snap.head_sha.as_str()];
            git(root, &args, LOCAL).await
        }
    };
    if let Err(e) = head {
        release(&lock);
        return Err(e);
    }
    // What follows goes on past a file that cannot be written: the first failure is said.
    let mut first: Option<GitError> = None;
    for (name, bytes) in &snap.state {
        keep(
            &mut first,
            put(&dir.join(name), bytes.as_deref()).map_err(failed),
        );
    }
    for (name, folder) in &snap.dirs {
        // The folder's path, once.
        let d = dir.join(name);
        if *folder == Folder::Unread {
            continue;
        }
        if d.is_dir() {
            keep(&mut first, std::fs::remove_dir_all(&d).map_err(failed));
        }
        if let Folder::Files(files) = folder {
            for (rel, bytes) in files {
                // Each file's path, once.
                keep(&mut first, put(&d.join(rel), Some(bytes)).map_err(failed));
            }
        }
    }
    // The index as it was, conflicts included, through the lock taken.
    match &snap.index {
        Some(index) => {
            let written = std::io::Write::write_all(&mut held, index);
            drop(held);
            if let Err(e) = written.and_then(|()| std::fs::rename(&lock, dir.join("index"))) {
                release(&lock);
                return Err(failed(e));
            }
        }
        None => {
            drop(held);
            release(&lock);
        }
    }
    for (path, to) in plan {
        put_file(root, path, to, &mut first).await;
    }
    if let Some(after) = &snap.after {
        // Rerere records a resolution only once the operation goes on (its commit): forgotten
        // once the conflicts are back, as git needs them to find it.
        if let (Some(rerere), Some(merge_rr)) = (&snap.rerere, state_file(&snap.state, "MERGE_RR"))
        {
            // Borrowed: the paths written, for git's command line.
            let written: Vec<&str> = snap.written.iter().map(|(p, _)| p.as_str()).collect();
            // The file's path, once.
            let at = dir.join("MERGE_RR");
            rerere
                .put_back(root, &written, &after.rr_made, (&at, merge_rr), &mut first)
                .await;
        }
        keep(&mut first, drop_autostash(root, snap).await);
    }
    first.map_or(Ok(()), Err)
}

/// An autostash git could not apply at the operation's end is kept in the stash list, and the
/// operation put back holds it again: its entry goes, so the changes are not there twice.
async fn drop_autostash(root: &Path, snap: &Snapshot) -> Result<(), GitError> {
    let kept = snap
        .dirs
        .iter()
        .filter_map(|(_, folder)| match folder {
            Folder::Files(files) => files.iter().find(|(rel, _)| rel == "autostash"),
            _ => None,
        })
        .map(|(_, bytes)| bytes.as_slice())
        .chain(state_file(&snap.state, "MERGE_AUTOSTASH"))
        .next();
    let Some(sha) = kept
        .and_then(|b| std::str::from_utf8(b).ok())
        .map(str::trim)
    else {
        return Ok(());
    };
    let top = git(root, &["rev-parse", "--verify", "-q", "refs/stash"], LOCAL).await;
    if top.is_ok_and(|top| top.trim() == sha) {
        git(root, &["stash", "drop", "--quiet"], LOCAL).await?;
    }
    Ok(())
}

/// The files to put back, decided before anything changes: those written for the user, and
/// once the operation went on, those it changed (its commits, what it left in the working tree),
/// each as long as it still holds what was left there.
async fn plan<'s>(root: &Path, snap: &'s Snapshot) -> Result<Vec<(String, Back<'s>)>, GitError> {
    // Built once per Undo: a path and where it goes, for each file to put back.
    let mut plan = Vec::new();
    let Some(after) = &snap.after else {
        for (path, wrote) in &snap.written {
            if Print::at(&root.join(path)) == *wrote {
                // Owned: the plan outlives the borrow of the paths it is made from.
                plan.push((path.clone(), back(snap, path)));
            }
        }
        return Ok(plan);
    };
    // Owned, not borrowed: some come from git's output, which ends here (a list of paths).
    let mut paths: Vec<String> = Vec::new();
    if after.head != snap.head_sha {
        let args = [
            "diff",
            "--name-only",
            "-z",
            "--no-renames",
            &snap.head_sha,
            &after.head,
        ];
        let out = git(root, &args, LOCAL).await?;
        paths.extend(
            out.split('\0')
                .filter(|p| !p.is_empty())
                .map(str::to_string),
        );
    }
    // Owned: each path once, with those git named (a list of paths).
    paths.extend(snap.written.iter().map(|(p, _)| p.clone()));
    paths.extend(after.files.iter().map(|(p, _)| p.clone()));
    paths.sort_unstable();
    paths.dedup();
    for path in paths {
        let now = Print::at(&root.join(&path));
        // As the operation left it: its print when it differed from HEAD, else HEAD's own.
        let left = match after.files.iter().find(|(p, _)| *p == path) {
            Some((_, print)) => now == *print,
            None => {
                let blob = blob(root, &after.head, &path).await;
                now == blob.as_deref().map_or(Print::Absent, Print::of)
            }
        };
        if left {
            let to = back(snap, &path);
            plan.push((path, to));
        }
    }
    Ok(plan)
}

/// Puts one file back; a failure kept in `first`.
async fn put_file(root: &Path, path: String, to: Back<'_>, first: &mut Option<GitError>) {
    // The system's words, as git's would be.
    let failed = |e: std::io::Error| GitError::Failed(e.to_string());
    // The file's path, once.
    let full = root.join(&path);
    match to {
        Back::Bytes(Kept::File(bytes)) => {
            // Already as it was (a change of the user's the operation did not touch).
            if Print::at(&full) != Print::of(bytes) {
                keep(first, put(&full, Some(bytes)).map_err(failed));
            }
        }
        Back::Bytes(Kept::Absent) => keep(first, put(&full, None).map_err(failed)),
        Back::Bytes(Kept::Folder) => {}
        Back::Index => {
            let args = ["--literal-pathspecs", "ls-files", "--stage", "--", &path];
            // Unread, the file is left as it is: nothing is removed on a guess.
            let staged = match git(root, &args, LOCAL).await {
                Ok(staged) => staged,
                Err(e) => return keep(first, Err(e)),
            };
            if staged.lines().any(|l| l.contains(" 0\t")) {
                let args = ["--literal-pathspecs", "checkout-index", "-f", "--", &path];
                keep(first, git(root, &args, LOCAL).await.map(drop));
            } else if staged.is_empty() {
                keep(first, put(&full, None).map_err(failed));
            }
        }
    }
}

/// How `path` is put back: its bytes kept, or its index's entry.
fn back<'s>(snap: &'s Snapshot, path: &str) -> Back<'s> {
    match snap.files.iter().find(|(p, _)| p == path) {
        Some((_, kept)) => Back::Bytes(kept),
        None => Back::Index,
    }
}

/// The bytes of `path` at commit `rev`, as the working tree would hold them (its line ends, its
/// filters); None when it has none there.
async fn blob(root: &Path, rev: &str, path: &str) -> Option<Vec<u8>> {
    // The object's name, once per file read (a commit's id and a path).
    let object = format!("{rev}:{path}");
    let out = command(
        root,
        &["cat-file", "--filters", &object],
        crate::run::Mode::Asked,
    )
    .output()
    .await
    .ok()?;
    out.status.success().then_some(out.stdout)
}
