//! A repository's state kept before conflicts are resolved for the user, put back on Undo: HEAD,
//! the operation's own files in the git folder, the index, the bytes of the files that differed
//! from it (unstaged changes, conflicts' markers), and rerere's records of the conflicts.
//!
//! Undo puts back only what the resolution changed: the files it wrote; once the operation went
//! on, the references it moved (its branches, a rebase's labels), the files it changed (the
//! commits it made, a rebase stopped again on its next commit, an autostash applied), what rerere
//! recorded, and an autostash git could not apply and kept in the stash. A file changed since by
//! someone else (the user's editor, a terminal) keeps their version; a file nobody touched, a
//! file git does not follow, a file git is told to leave alone (`assume-unchanged`) are never
//! written. A repository or a branch that moved since (a commit made elsewhere) is left as it is.

mod refs;
mod rerere;
mod restore;

pub(crate) use restore::restore;

use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::conflicts::continue_in;
use crate::live::Live;
use crate::run::{GitError, git};
use crate::{LOCAL, find};

/// The operation's files in the git folder, and its folders.
const STATE_FILES: [&str; 10] = [
    "MERGE_HEAD",
    "MERGE_MSG",
    "MERGE_MODE",
    "MERGE_AUTOSTASH",
    "MERGE_RR",
    "AUTO_MERGE",
    "CHERRY_PICK_HEAD",
    "REVERT_HEAD",
    "REBASE_HEAD",
    "ORIG_HEAD",
];
const STATE_DIRS: [&str; 3] = ["rebase-merge", "rebase-apply", "sequencer"];

/// What a path held.
#[derive(Debug, PartialEq, Eq)]
enum Kept {
    File(Vec<u8>),
    Absent,
    /// A folder (a submodule, a link to one): never touched.
    Folder,
}

/// What a path held, to know it again without keeping its bytes: its length and a hash of them.
/// Copy: two numbers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Print {
    File { len: u64, hash: u64 },
    Absent,
    Folder,
}

/// Where FNV-1a starts: the same bytes print the same in any run and any build, as a print kept
/// on disk (a sync's record, `record`) must.
const FNV_START: u64 = 0xcbf2_9ce4_8422_2325;

/// FNV-1a's hash `h` carried over `bytes`.
fn fnv(h: u64, bytes: &[u8]) -> u64 {
    bytes.iter().fold(h, |h, b| {
        (h ^ u64::from(*b)).wrapping_mul(0x0000_0100_0000_01b3)
    })
}

/// How much of a file is read at a time for its print.
const PIECE: usize = 64 * 1024;

impl Print {
    /// The print of `bytes`.
    pub(crate) fn of(bytes: &[u8]) -> Print {
        Print::File {
            len: bytes.len() as u64,
            hash: fnv(FNV_START, bytes),
        }
    }

    /// What `path` holds now, read a piece at a time: a large file is never whole in memory.
    pub(crate) fn at(path: &Path) -> Print {
        match std::fs::symlink_metadata(path) {
            Ok(m) if m.is_dir() => Print::Folder,
            Ok(_) => std::fs::File::open(path)
                .and_then(Print::read)
                .unwrap_or(Print::Absent),
            Err(_) => Print::Absent,
        }
    }

    /// The print of all `from` reads, a piece at a time.
    fn read(mut from: impl std::io::Read) -> std::io::Result<Print> {
        // Allocated: one piece, reused for the whole read.
        let mut piece = vec![0u8; PIECE];
        let (mut len, mut hash) = (0u64, FNV_START);
        loop {
            match from.read(&mut piece) {
                Ok(0) => return Ok(Print::File { len, hash }),
                Ok(n) => {
                    hash = fnv(hash, &piece[..n]);
                    len += n as u64;
                }
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
                Err(e) => return Err(e),
            }
        }
    }

    /// The print of all git writes on its standard output, read a piece at a time as it comes.
    pub(crate) async fn read_from(
        mut from: impl tokio::io::AsyncRead + Unpin,
    ) -> std::io::Result<Print> {
        use tokio::io::AsyncReadExt;
        // Allocated: as above.
        let mut piece = vec![0u8; PIECE];
        let (mut len, mut hash) = (0u64, FNV_START);
        loop {
            let n = from.read(&mut piece).await?;
            if n == 0 {
                return Ok(Print::File { len, hash });
            }
            hash = fnv(hash, &piece[..n]);
            len += n as u64;
        }
    }
}

/// A folder in the git folder (an operation's, a conflict's in rr-cache), as it was.
#[derive(Debug, PartialEq, Eq)]
enum Folder {
    Absent,
    /// Its files, from it, with their bytes, by name.
    Files(Vec<(String, Vec<u8>)>),
    /// Something in it could not be read: it is left as it is.
    Unread,
}

/// Numbers each snapshot: two are the same only if they are one.
static NEXT: AtomicU64 = AtomicU64::new(0);

/// What a repository was, to put it back.
pub struct Snapshot {
    id: u64,
    /// The branch HEAD was on (`refs/heads/...`), None when detached.
    head: Option<String>,
    head_sha: String,
    /// The operation's files, from the git folder, and its folders' files.
    state: Vec<(&'static str, Option<Vec<u8>>)>,
    dirs: Vec<(&'static str, Folder)>,
    index: Option<Vec<u8>>,
    /// The files that differed from the index, from the top.
    files: Vec<(String, Kept)>,
    /// Rerere's folders of the conflicts, when it tracks them.
    rerere: Option<rerere::Rerere>,
    /// What going on with the operation left (None: it did not go on).
    after: Option<After>,
    /// Each file written for the user, and what was written.
    written: Vec<(String, Print)>,
}

/// What going on with the operation left.
struct After {
    /// The commit HEAD was on.
    head: String,
    /// The references it moved.
    moved: Vec<refs::Moved>,
    /// The files that differed from HEAD, as it left them.
    files: Vec<(String, Print)>,
    /// Rerere's folders it made (a rebase stopped again records its next conflicts).
    rr_made: Vec<std::path::PathBuf>,
    /// The references or the files could not be read once it went on: Undo refuses rather than
    /// take back what someone else did.
    unread: bool,
}

// Compared by identity: a snapshot is the one it is, whatever bytes another holds.
impl PartialEq for Snapshot {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
    }
}

impl Eq for Snapshot {}

impl std::fmt::Debug for Snapshot {
    // Its bytes say nothing in a log: where it was, and how much it keeps.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Snapshot")
            .field("head", &self.head)
            .field("head_sha", &self.head_sha)
            .field("files", &self.files.len())
            .field("written", &self.written.len())
            .field("went_on", &self.after.is_some())
            .finish()
    }
}

impl Snapshot {
    /// The commit HEAD was on.
    pub fn head_sha(&self) -> &str {
        &self.head_sha
    }

    /// A file written for the user, and what was written: Undo puts back what it held, unless
    /// it changed since.
    pub fn wrote(&mut self, path: &str, bytes: &[u8]) {
        // Owned: kept for Undo, past the path given (a short string; the bytes only printed).
        self.written.push((path.to_string(), Print::of(bytes)));
    }

    /// Whether anything was written for the user: without, there is nothing to take back.
    pub fn changed(&self) -> bool {
        !self.written.is_empty()
    }

    /// Goes on with the operation the conflicts stopped (`continue_in`), noting first where each
    /// reference it may move is, then what it left: HEAD, the references it moved, the files
    /// that differ from HEAD, rerere's new folders. Undo takes all of it back. A failure to read
    /// the references first is git's words, and the operation waits.
    pub async fn go_on(&mut self, folder: &Path, live: Live<'_>) -> Result<(), GitError> {
        let repo = find(folder).await?;
        let root = repo.root.as_path();
        let tracked = refs::tracked(root, &repo.git_dir, self.head.as_deref()).await;
        let before = tracked.read(root).await?;
        let rr_before = self.rerere.as_ref().and_then(rerere::Rerere::folders);
        let done = continue_in(&repo, live).await;
        // Where it took HEAD, even when it stopped again on the next commit or failed halfway.
        if let Some(head) = head_commit(root).await {
            // Each read tried twice: a git that answers once in a while is no reason to refuse.
            let refs = match tracked.read(root).await {
                Ok(refs) => Ok(refs),
                Err(_) => tracked.read(root).await,
            };
            let files = match differ(root, &["diff", "HEAD"]).await {
                Ok(files) => Ok(files),
                Err(_) => differ(root, &["diff", "HEAD"]).await,
            };
            // Either unread, Undo refuses: what is kept of the other is never used.
            let unread = refs.is_err() || files.is_err();
            let moved = refs.map_or_else(|_| Vec::new(), |after| refs::moved(&before, &after));
            // Built once: each file's path (moved in, not copied) with its print, a few bytes.
            let files = files
                .unwrap_or_default()
                .into_iter()
                .map(|path| {
                    let print = Print::at(&root.join(&path));
                    (path, print)
                })
                .collect();
            let rr_made = match (&self.rerere, rr_before) {
                (Some(rr), Some(before)) => rr.made_since(&before),
                _ => Vec::new(),
            };
            self.after = Some(After {
                head,
                moved,
                files,
                rr_made,
                unread,
            });
        }
        done
    }
}

/// The commit HEAD is on in `folder`'s repository, if any.
pub(crate) async fn head_commit(folder: &Path) -> Option<String> {
    git(folder, &["rev-parse", "--verify", "-q", "HEAD"], LOCAL)
        .await
        .ok()
        // Owned: the sha outlives git's output.
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

/// Keeps the state of `folder`'s repository.
pub async fn snapshot(folder: &Path) -> Result<Snapshot, GitError> {
    let repo = find(folder).await?;
    let (root, dir) = (repo.root.as_path(), repo.git_dir.as_path());
    let head = git(root, &["symbolic-ref", "-q", "HEAD"], LOCAL)
        .await
        .ok()
        // Owned: the snapshot outlives git's output (a branch's name).
        .map(|h| h.trim().to_string())
        .filter(|h| !h.is_empty());
    let head_sha = head_commit(root)
        .await
        .ok_or_else(|| GitError::Failed("HEAD names no commit".into()))?;
    // Built once: the operation's few files, read whole.
    let state: Vec<(&'static str, Option<Vec<u8>>)> = STATE_FILES
        .iter()
        .map(|f| (*f, std::fs::read(dir.join(f)).ok()))
        .collect();
    // Built once: the operation's folders, a few small files each.
    let dirs = STATE_DIRS
        .iter()
        .map(|d| (*d, read_dir(&dir.join(d))))
        .collect();
    let index = std::fs::read(dir.join("index")).ok();
    // The files that differ from the index (unstaged changes, conflicts): only those need their
    // bytes; any other file is its index's entry, which the index kept holds.
    // Built once: each file's path (moved in, not copied) with its bytes.
    let files = differ(root, &["diff"])
        .await?
        .into_iter()
        .map(|path| {
            let kept = kept(&root.join(&path));
            (path, kept)
        })
        .collect();
    let rerere = match state_file(&state, "MERGE_RR") {
        Some(bytes) => rerere::kept(root, bytes).await,
        None => None,
    };
    Ok(Snapshot {
        id: NEXT.fetch_add(1, Ordering::Relaxed),
        head,
        head_sha,
        state,
        dirs,
        index,
        files,
        rerere,
        after: None,
        written: Vec::new(),
    })
}

/// The bytes of the operation's file `name`, as kept.
fn state_file<'s>(state: &'s [(&str, Option<Vec<u8>>)], name: &str) -> Option<&'s [u8]> {
    state
        .iter()
        .find(|(f, _)| *f == name)
        .and_then(|(_, bytes)| bytes.as_deref())
}

/// The files `git <diff…> --name-only` names, each once.
async fn differ(root: &Path, diff: &[&str]) -> Result<Vec<String>, GitError> {
    // A few words, once per read.
    let args = [
        diff,
        &["--name-only", "-z", "--no-renames", "--no-ext-diff"],
    ]
    .concat();
    let out = git(root, &args, LOCAL).await?;
    // Built once per read: each file named.
    let mut files: Vec<String> = Vec::new();
    for path in out.split('\0').filter(|p| !p.is_empty()) {
        // A file in conflict is named once per side: kept once.
        if !files.iter().any(|p| p == path) {
            // Owned: kept past git's output.
            files.push(path.to_string());
        }
    }
    Ok(files)
}

/// What `path` holds now.
fn kept(path: &Path) -> Kept {
    match std::fs::symlink_metadata(path) {
        Ok(m) if m.is_dir() => Kept::Folder,
        Ok(_) => std::fs::read(path).map_or(Kept::Absent, Kept::File),
        Err(_) => Kept::Absent,
    }
}

/// Every file under `dir`, from it, with its bytes, by name; `Unread` as soon as one cannot be
/// read (put back in part, an operation's folder would lose its plan).
fn read_dir(dir: &Path) -> Folder {
    if !dir.is_dir() {
        return Folder::Absent;
    }
    // Built once: the folder's few small files, and the folders still to read.
    let mut out = Vec::new();
    let mut todo = vec![dir.to_path_buf()];
    while let Some(d) = todo.pop() {
        let Ok(entries) = std::fs::read_dir(&d) else {
            return Folder::Unread;
        };
        for entry in entries {
            let Ok(entry) = entry else {
                return Folder::Unread;
            };
            let path = entry.path();
            if path.is_dir() {
                todo.push(path);
                continue;
            }
            match (std::fs::read(&path), path.strip_prefix(dir)) {
                // Owned: the path from the folder, kept with the bytes.
                (Ok(bytes), Ok(rel)) => out.push((rel.to_string_lossy().into_owned(), bytes)),
                _ => return Folder::Unread,
            }
        }
    }
    // By name: two reads of the same folder compare equal, whatever order the system lists it.
    out.sort_by(|a, b| a.0.cmp(&b.0));
    Folder::Files(out)
}

/// Keeps the first failure of a restore that goes on past each.
fn keep(first: &mut Option<GitError>, r: Result<(), GitError>) {
    if let Err(e) = r {
        first.get_or_insert(e);
    }
}

/// Writes `bytes` at `path` (its folders made), or removes it when None.
fn put(path: &Path, bytes: Option<&[u8]>) -> std::io::Result<()> {
    match bytes {
        Some(bytes) => {
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent)?;
            }
            std::fs::write(path, bytes)
        }
        None if path.is_file() => std::fs::remove_file(path),
        None => Ok(()),
    }
}
