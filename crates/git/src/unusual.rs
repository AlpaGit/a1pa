//! A commit that carries far more than a commit usually does (`FILES` files, or `BYTES` of new
//! content): an agent that added a build's output or a folder of evidence. Said while it is the
//! last commit of a branch and recent, with a way back: taken off the branch while the remote
//! does not have it (its files stay, no longer added), else undone by a commit of its own, never a
//! rewrite of what was pushed. Each way back has its own Undo.

use std::path::Path;

use crate::run::{Mode, command, git};
use crate::{GitError, LOCAL};

/// A commit of this many files or more is unusual (a few under test: each file costs git a
/// moment).
pub const FILES: u32 = if cfg!(test) { 20 } else { 1000 };
/// A commit that adds this much content or more is unusual (decimal units, as sizes show).
pub const BYTES: u64 = 50_000_000;
/// A commit older than this, in seconds, is no news any more.
const RECENT: i64 = 24 * 3600;

/// The commits weighed lately in this process, the latest last, with the moment each was made:
/// what a commit carries never changes, and a sync weighs the commit a look has just weighed
/// (three git processes each, none once kept). Only a commit that was recent, of one parent and
/// no revert is weighed, so kept. A short list searched by id (`WEIGHED_KEPT` at most), the
/// oldest dropped first: shared, looks and syncs run on the engine's threads.
static WEIGHED: std::sync::Mutex<Vec<(Carried, i64)>> = std::sync::Mutex::new(Vec::new());
/// The weighings kept at most: a few repositories' last commits.
const WEIGHED_KEPT: usize = 16;

/// The last commit, when it is unusual.
// Clone: the window keeps it with the repository's weighing, and its Undo button holds a copy.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unusual {
    /// Its id, whole.
    pub oid: String,
    /// The files it adds or changes.
    pub files: u32,
    /// The content it brings in: a file added whole, a file changed by what it grew.
    pub bytes: u64,
    /// A remote branch has it already: it is undone by a commit, not taken off.
    pub pushed: bool,
}

/// What a commit carries, as weighed once by its id: a look keeps it while HEAD stays, and
/// weighs a commit of a hundred thousand files once, not at every look.
// Clone: the engine keeps the last one per repository and hands a copy to the next look.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Carried {
    pub oid: String,
    pub files: u32,
    pub bytes: u64,
}

/// The last commit of `folder`'s repository if it is unusual and recent (`now`: seconds since
/// the Unix epoch), and what it carries (`known`: what the last look weighed, taken again while
/// HEAD is the same commit). A merge is never one (it brings what its branches already had), nor
/// a commit at a detached HEAD or during a merge, a rebase… (HEAD is not the branch's own then).
pub async fn unusual(
    folder: &Path,
    now: i64,
    known: Option<Carried>,
) -> (Option<Unusual>, Option<Carried>) {
    found(last(folder, now, known, None).await).await
}

/// The same for a caller that read HEAD on its branch at commit `head` (a sync's state): a commit
/// weighed lately in this process is taken again with no git process.
pub(crate) async fn unusual_at(folder: &Path, now: i64, head: &str) -> Option<Unusual> {
    found(last(folder, now, None, Some(head)).await).await.0
}

/// The last commit as weighed: unusual when it carries enough, and whether a remote has it.
async fn found(last: Option<(std::path::PathBuf, Carried)>) -> (Option<Unusual>, Option<Carried>) {
    match last {
        Some((root, c)) if c.files >= FILES || c.bytes >= BYTES => {
            let pushed = on_remote(&root, &c.oid).await;
            let found = Unusual {
                // Cloned: the row and the weighing kept for the next look each hold the id.
                oid: c.oid.clone(),
                files: c.files,
                bytes: c.bytes,
                pushed,
            };
            (Some(found), Some(c))
        }
        Some((_, c)) => (None, Some(c)),
        None => (None, None),
    }
}

/// The last commit when it may be unusual (recent, its branch's own, no merge), with its
/// repository's root and what it carries. `head`: HEAD's commit as the caller read it, HEAD on
/// its branch.
async fn last(
    folder: &Path,
    now: i64,
    known: Option<Carried>,
    head: Option<&str>,
) -> Option<(std::path::PathBuf, Carried)> {
    let repo = crate::find(folder).await.ok()?;
    if crate::operation(&repo.git_dir).is_some() {
        return None;
    }
    let root = repo.root;
    let weighed = || WEIGHED.lock().unwrap_or_else(|e| e.into_inner());
    // Weighed lately: of one parent and no revert, it is unusual while it is recent. Cloned: the
    // caller keeps its own (an id and two numbers).
    if let Some(head) = head
        && let Some((known, at)) = weighed().iter().find(|(k, _)| k.oid == head).cloned()
    {
        return (now - at <= RECENT).then_some((root, known));
    }
    // `%D` names the branch HEAD is on (`HEAD -> main`); `%B` is its message.
    let head = git(
        &root,
        &[
            "log",
            "-1",
            "--no-show-signature",
            "--format=%H %ct %P%x00%D%x00%B",
            "HEAD",
        ],
        LOCAL,
    )
    .await
    .ok()?;
    let mut parts = head.splitn(3, '\0');
    let (head, refs, message) = (parts.next()?, parts.next()?, parts.next()?);
    // A revert brings back what was there (the one a1pa makes to undo a pushed commit too): no
    // news, whatever it touches.
    if !refs.contains("HEAD -> ") || message.contains("This reverts commit ") {
        return None;
    }
    let mut words = head.split_whitespace();
    let (oid, at) = (words.next()?, words.next()?.parse::<i64>().ok()?);
    if words.count() > 1 || now - at > RECENT {
        return None;
    }
    if let Some(known) = known.filter(|k| k.oid == oid) {
        return Some((root, known));
    }
    // Cloned: the caller keeps its own, the list its own (an id and two numbers).
    if let Some((known, _)) = weighed().iter().find(|(k, _)| k.oid == oid).cloned() {
        return Some((root, known));
    }
    let raw = git(
        &root,
        &[
            "diff-tree",
            "-r",
            "--root",
            "--no-commit-id",
            "--no-renames",
            "-z",
            oid,
        ],
        LOCAL,
    )
    .await
    .ok()?;
    let (files, blobs) = changed(&raw);
    // Sizes git could not read: what the commit adds is not known, nothing is said of it.
    let bytes = grown(&root, &blobs).await.ok()?;
    let carried = Carried {
        // Owned: the commit's id outlives git's output.
        oid: oid.to_string(),
        files,
        bytes,
    };
    let mut kept = weighed();
    if kept.len() >= WEIGHED_KEPT {
        kept.remove(0);
    }
    // Cloned: as above.
    kept.push((carried.clone(), at));
    drop(kept);
    Some((root, carried))
}

/// From `diff-tree -r -z` in its raw form: how many files the commit adds or changes (a deletion
/// carries nothing in: a commit that undoes another one is no news), and for each its contents'
/// id and, for a file changed, the id it had (a submodule's commit has no content).
fn changed(raw: &str) -> (u32, Vec<(&str, Option<&str>)>) {
    let mut files = 0u32;
    // Borrowed from git's output: the ids of each file added or changed.
    let mut blobs = Vec::new();
    let mut parts = raw.split('\0');
    let blob = |mode: &str, id| (mode != "160000" && !is_none(id)).then_some(id);
    while let Some(head) = parts.next() {
        let Some(head) = head.strip_prefix(':') else {
            continue;
        };
        // The path follows its head.
        parts.next();
        // `<old mode> <new mode> <old id> <new id> <status>`.
        let mut f = head.split(' ');
        let (Some(was_mode), Some(mode), Some(was), Some(new), Some(status)) =
            (f.next(), f.next(), f.next(), f.next(), f.next())
        else {
            continue;
        };
        if status == "D" {
            continue;
        }
        files = files.saturating_add(1);
        if let Some(new) = blob(mode, new) {
            blobs.push((new, blob(was_mode, was)));
        }
    }
    (files, blobs)
}

/// An id of zeros: no content on that side.
fn is_none(id: &str) -> bool {
    id.bytes().all(|b| b == b'0')
}

/// What `blobs` bring in, summed: a new file's size, a changed file's growth (a file that shrank
/// brings nothing), by one `cat-file --batch-check` fed on its input as its output is read (a
/// large commit names a hundred thousand ids).
async fn grown(root: &Path, blobs: &[(&str, Option<&str>)]) -> Result<u64, GitError> {
    let sizes = sizes(root, blobs).await?;
    let ids: usize = blobs
        .iter()
        .map(|(_, was)| 1 + usize::from(was.is_some()))
        .sum();
    // Git stopped short: what the commit brings in is not known.
    if sizes.len() != ids {
        return Err(GitError::Failed(String::new()));
    }
    let mut sizes = sizes.into_iter();
    let mut sum = 0u64;
    for (_, was) in blobs {
        // INVARIANT: as many sizes as ids, checked above.
        let now = sizes.next().unwrap_or(0);
        let before = match was {
            Some(_) => sizes.next().unwrap_or(0),
            None => 0,
        };
        sum = sum.saturating_add(now.saturating_sub(before));
    }
    Ok(sum)
}

/// The size of each id of `blobs`, in order (the new one, then the one it had): a line of git's
/// per id, 0 for one it does not have.
async fn sizes(root: &Path, blobs: &[(&str, Option<&str>)]) -> Result<Vec<u64>, GitError> {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    if blobs.is_empty() {
        return Ok(Vec::new());
    }
    let failed = |e: std::io::Error| GitError::Failed(e.to_string());
    let mut child = command(
        root,
        &["cat-file", "--batch-check=%(objectsize)"],
        Mode::Asked,
    )
    .stdin(std::process::Stdio::piped())
    .spawn()
    .map_err(failed)?;
    let (Some(mut input), Some(mut out)) = (child.stdin.take(), child.stdout.take()) else {
        return Err(GitError::Failed("git started without its pipes".into()));
    };
    // The ids, one per line, written once.
    let mut lines = String::with_capacity(blobs.len() * 82);
    for (now, was) in blobs {
        for id in std::iter::once(now).chain(was) {
            lines.push_str(id);
            lines.push('\n');
        }
    }
    let write = async move {
        let _ = input.write_all(lines.as_bytes()).await;
        // Dropped: git sees the end of its input.
    };
    // Git's answer, a short line per id, read whole once.
    let mut text = Vec::new();
    let read = out.read_to_end(&mut text);
    let work = async {
        let (_, r) = tokio::join!(write, read);
        r
    };
    tokio::time::timeout(LOCAL, work)
        .await
        .map_err(|_| GitError::Timeout)?
        .map_err(failed)?;
    let _ = child.wait().await;
    // Allocated: a size per id, in order. A line git could not size ("<id> missing", an object
    // a partial clone never fetched) counts nothing, and keeps the others in their places.
    Ok(String::from_utf8_lossy(&text)
        .lines()
        .map(|l| l.trim().parse::<u64>().unwrap_or(0))
        .collect())
}

/// Whether a remote branch has commit `oid`, as last fetched.
pub(crate) async fn on_remote(root: &Path, oid: &str) -> bool {
    git(
        root,
        &[
            "for-each-ref",
            "--count=1",
            "--format=%(refname)",
            "--contains",
            oid,
            "refs/remotes",
        ],
        LOCAL,
    )
    .await
    .is_ok_and(|out| !out.trim().is_empty())
}

#[cfg(test)]
mod tests {
    use super::changed;

    /// A file added brings its content, a file changed is weighed against what it had, a
    /// deletion brings nothing, and a submodule's commit has no content.
    #[test]
    fn each_file_says_what_it_brings_in() {
        let (z, a, b, c, d) = (
            "0".repeat(40),
            "a".repeat(40),
            "b".repeat(40),
            "c".repeat(40),
            "d".repeat(40),
        );
        let raw = format!(
            ":000000 100644 {z} {a} A\0new.txt\0\
             :100644 100644 {b} {c} M\0grown.txt\0\
             :100644 000000 {d} {z} D\0gone.txt\0\
             :160000 160000 {b} {c} M\0sub\0"
        );
        let (files, blobs) = changed(&raw);
        assert_eq!(files, 3);
        assert_eq!(
            blobs,
            vec![(a.as_str(), None), (c.as_str(), Some(b.as_str()))]
        );
    }
}
