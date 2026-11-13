//! Entries put aside (`heavy`): moved at once to where a repository's entries wait, on its own
//! volume and out of git's sight, then on to the system's trash once their Undo has had its time
//! (`alpaa_engine::heavy`), or kept there, marked, when that trash would not take them. Beside
//! each stamp's folder, small marks say where its entry came from (`.from`), that it went on to
//! the system's trash from here, where that trash would put it back (`.sent`), that the system's
//! trash would not take it (`.kept`, with what it weighs once weighed), and that a demo's or a
//! capture's run put it aside (`.played`). An entry is never moved over another: `move_new`.

use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::run::{deep_root, git};
use crate::{GitError, LOCAL, Repo, find};

/// The folder where a repository's entries wait once put aside: git never shows it, and it sits
/// on the repository's volume (a rename, at once, whatever it weighs).
pub const TRASH: &str = "a1pa-trash";

/// An empty stamp's folder older than this (milliseconds) goes, with its marks: a put aside
/// that failed, an entry brought back, or one restored where it was. Past the wait of its Undo
/// and of a look (`alpaa_engine::heavy`); taken away only under the lock of a send, so never a
/// folder a send is using. Sent from here, its marks stay (a few bytes) for `SENT_FOR`: restored
/// from the system's trash meanwhile, it comes back to them.
const EMPTY_FOR: u128 = 10 * 60 * 1000;

/// How long the marks of an entry sent from where it waited stay (milliseconds): 30 days, the
/// time Windows' storage sense leaves in the Recycle Bin when it is on. One restored later comes
/// back with no mark of where it came from: it stays where it waits, counted, never sent.
const SENT_FOR: u128 = 30 * 24 * 60 * 60 * 1000;

/// Where `repo`'s entries wait: `TRASH` in its common git folder (a linked worktree's own git
/// folder goes with the worktree when it is removed, the common one stays); for a working copy
/// a1pa keeps in its data folder, `TRASH` beside its copies (the repository may sit on another
/// volume, where a rename cannot go), under the copy's own place. The same path whichever
/// worktree or folder of the repository asks: it keys the lock of a send (`alpaa_engine::heavy`).
fn trash_of(repo: &Repo) -> PathBuf {
    if let Some(copies) = deep_root(&repo.root)
        && let (Some(data), Ok(rel)) = (copies.parent(), repo.root.strip_prefix(&copies))
    {
        // Owned: the folder, from the copy's place.
        return data.join(TRASH).join(rel);
    }
    // A linked worktree's git folder names the common one in its `commondir` file, as git reads
    // it (from that folder, or whole); the main worktree's git folder is the common one. A file
    // read, no process.
    let named = std::fs::read_to_string(repo.git_dir.join("commondir")).ok();
    let at = match named.as_deref().map(str::trim) {
        // Owned: the folder, past the file's words.
        Some(rel) if !rel.is_empty() => repo.git_dir.join(rel),
        // Owned: as above.
        _ => repo.git_dir.clone(),
    };
    // Its `..` taken off, a part at a time: one path for every worktree.
    let mut common = PathBuf::new();
    for part in at.components() {
        match part {
            std::path::Component::ParentDir => {
                common.pop();
            }
            std::path::Component::CurDir => {}
            part => common.push(part),
        }
    }
    common.join(TRASH)
}

/// The entry's path from the repository's root without its folder's `/`, unless it leaves the
/// repository or names its git folder.
fn relative(path: &str) -> Result<&str, GitError> {
    let rel = path.trim_end_matches('/');
    let outside = rel.is_empty()
        || Path::new(rel).is_absolute()
        || rel
            .split(['/', '\\'])
            .any(|p| p.is_empty() || p == "." || p == ".." || p.eq_ignore_ascii_case(".git"));
    match outside {
        false => Ok(rel),
        // Owned: the error says the caller's path.
        true => Err(GitError::NotAnEntry(path.to_string())),
    }
}

/// Where entry `path` (from the repository's root) waits once put aside with `stamp` in `trash`,
/// and where it was.
fn places(
    repo: &Repo,
    trash: &Path,
    path: &str,
    stamp: u64,
) -> Result<(PathBuf, PathBuf), GitError> {
    let from = repo.root.join(relative(path)?);
    match from.file_name() {
        Some(name) => {
            // Allocated: the stamp's folder name, once per entry put aside or brought back.
            let kept = trash.join(stamp.to_string()).join(name);
            Ok((from, kept))
        }
        // Owned: as above.
        None => Err(GitError::NotAnEntry(path.to_string())),
    }
}

/// Puts entry `path` aside at once, into `<stamp>/` where the repository's entries wait, and
/// marks where it came from. An entry git follows is refused (a rename would show as its
/// deletion), as is a link and a path out of the repository.
pub(crate) async fn set_aside(repo: &Repo, path: &str, stamp: u64) -> Result<(), GitError> {
    let (from, kept) = places(repo, &trash_of(repo), path, stamp)?;
    let rel = relative(path)?;
    if std::fs::symlink_metadata(&from).is_ok_and(|m| m.file_type().is_symlink()) {
        // Owned: the error says the caller's path.
        return Err(GitError::NotAnEntry(path.to_string()));
    }
    // Literal: a name with `*`, `[` or a leading `:` is that name, never a pattern.
    let tracked = git(
        &repo.root,
        &["--literal-pathspecs", "ls-files", "-z", "--", rel],
        LOCAL,
    )
    .await?;
    if !tracked.is_empty() {
        // Owned: as above.
        return Err(GitError::Tracked(path.to_string()));
    }
    // A folder that is or holds a worktree git knows (a row read before it was made): git follows
    // it, it stays. Git's list not read: a folder that is a worktree of its own (its `.git` a
    // file) stays.
    if std::fs::symlink_metadata(&from).is_ok_and(|m| m.is_dir()) {
        let live = match git(&repo.root, &["worktree", "list", "--porcelain"], LOCAL).await {
            Ok(out) => crate::heavy::worktrees(&out)
                .iter()
                .any(|w| crate::heavy::holds(&from, w)),
            // Allocated: the marker's path, once.
            Err(_) => from.join(".git").is_file(),
        };
        if live {
            // Owned: as above.
            return Err(GitError::Tracked(path.to_string()));
        }
    }
    let Some(dir) = kept.parent() else {
        // Owned: as above.
        return Err(GitError::NotAnEntry(path.to_string()));
    };
    // Where it came from, whole: the folder where entries wait is the same for every worktree of
    // the repository, each with its own root.
    let moved = std::fs::create_dir_all(dir)
        .and_then(|()| std::fs::write(mark(dir, Mark::From), from.to_string_lossy().as_bytes()))
        .and_then(|()| move_new(&from, &kept));
    moved.map_err(|e| {
        // Nothing half done: the folder and the mark made for it go.
        forget(dir);
        // Owned: the system's words, once per failure.
        GitError::System(e.to_string())
    })
}

/// Puts entry `path` set aside with `stamp` back where it was (Undo), unless something took its
/// place meanwhile, or it went on to the system's trash.
pub(crate) async fn bring_back(repo: &Repo, path: &str, stamp: u64) -> Result<(), GitError> {
    let (from, kept) = places(repo, &trash_of(repo), path, stamp)?;
    if std::fs::symlink_metadata(&from).is_ok() {
        return Err(GitError::PlaceTaken);
    }
    // Gone on to the system's trash: it is restored from there.
    if std::fs::symlink_metadata(&kept).is_err() {
        return Err(GitError::Trashed);
    }
    // Owned: the system's words, once per failure (a place taken meanwhile: `PlaceTaken`).
    move_new(&kept, &from).map_err(|e| match e.kind() {
        std::io::ErrorKind::AlreadyExists => GitError::PlaceTaken,
        _ => GitError::System(e.to_string()),
    })?;
    if let Some(dir) = kept.parent() {
        forget(dir);
    }
    Ok(())
}

/// Where entry `path` of `folder`'s repository waits, put aside with `stamp` (to send it on to
/// the system's trash); None when it is not there.
pub async fn aside_at(folder: &Path, path: &str, stamp: u64) -> Option<PathBuf> {
    let repo = find(folder).await.ok()?;
    let (_, kept) = places(&repo, &trash_of(&repo), path, stamp).ok()?;
    std::fs::symlink_metadata(&kept).is_ok().then_some(kept)
}

/// An entry waiting where its repository's entries wait: its stamp, where it is, where it came
/// from (when its mark says), and what its marks say.
#[derive(Debug, PartialEq, Eq)]
pub struct Aside {
    pub stamp: u64,
    pub path: PathBuf,
    pub from: Option<PathBuf>,
    /// The system's trash would not take it (`keep_aside`): it stays, never sent again.
    pub kept: bool,
    /// What it weighs, once weighed while kept (`keep_aside`): never weighed again.
    pub weight: Option<u64>,
    /// It went on to the system's trash (`mark_aside`), and is here again: the user restored it
    /// from there, to where it waited.
    pub sent: bool,
    /// A demo's or a capture's run put it aside: a run of the user's own puts it back.
    pub played: bool,
}

/// What waits where the repository's entries wait (a1pa quit before it went on to the system's
/// trash, the system's trash would not take it, or the user restored it from there). With
/// `tidy` (the caller holds the lock of a send), an empty stamp's folder a while old
/// (`EMPTY_FOR`) goes, with its marks unless it was sent from here, and those go after
/// `SENT_FOR`.
pub async fn left_aside(folder: &Path, tidy: bool) -> Vec<Aside> {
    let Ok(repo) = find(folder).await else {
        return Vec::new();
    };
    let trash = trash_of(&repo);
    // Owned: a few paths, read from the disk.
    let mut found = Vec::new();
    for stamp in std::fs::read_dir(&trash).into_iter().flatten().flatten() {
        let name = stamp.file_name();
        let Some(name) = name.to_str() else {
            continue;
        };
        // The marks of a stamp whose folder went: `SENT_FOR` after the send (when `.sent` was
        // written), they go too.
        if let Some(n) = name.strip_suffix(".sent")
            && n.parse::<u64>().is_ok()
        {
            // Allocated: the stamp's folder, once per mark of an entry sent.
            let dir = trash.join(n);
            let sent_at = stamp
                .metadata()
                .and_then(|m| m.modified())
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok());
            let gone = sent_at.is_some_and(|t| older_ms(t.as_millis(), SENT_FOR));
            if tidy
                && gone
                && std::fs::symlink_metadata(&dir)
                    .is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound)
            {
                forget_marks(&dir);
            }
            continue;
        }
        let Ok(n) = name.parse::<u64>() else {
            continue;
        };
        let dir = stamp.path();
        // Owned: where it came from, as its mark says (whole; from the root as first written).
        let from = std::fs::read_to_string(mark(&dir, Mark::From))
            .ok()
            .and_then(|at| match Path::new(&at).is_absolute() {
                true => Some(PathBuf::from(at)),
                false => relative(&at).ok().map(|rel| repo.root.join(rel)),
            });
        // Read once per stamp: whether it is kept, and its weight when written.
        let weighed = std::fs::read_to_string(mark(&dir, Mark::Kept)).ok();
        let (sent, played) = (
            mark(&dir, Mark::Sent).exists(),
            mark(&dir, Mark::Played).exists(),
        );
        let kept = weighed.is_some();
        let weight = weighed.and_then(|w| w.trim().parse().ok());
        let before = found.len();
        for e in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            found.push(Aside {
                stamp: n,
                path: e.path(),
                // Cloned: one entry per stamp, most often.
                from: from.clone(),
                kept,
                weight,
                sent,
                played,
            });
        }
        match (tidy && found.len() == before && older(n, EMPTY_FOR), sent) {
            (true, false) => forget(&dir),
            (true, true) => {
                let _ = std::fs::remove_dir(&dir);
            }
            (false, _) => {}
        }
    }
    found
}

/// Whether `stamp` (milliseconds since the Unix epoch) is more than `age` old.
fn older(stamp: u64, age: u128) -> bool {
    older_ms(u128::from(stamp), age)
}

/// As `older`, from milliseconds as a clock gives them.
fn older_ms(at: u128, age: u128) -> bool {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .is_ok_and(|now| now.as_millis() > at + age)
}

/// Where the entries of `folder`'s repository wait once put aside (`TRASH`), whether or not any
/// does; None outside a repository.
pub async fn trash_dir(folder: &Path) -> Option<PathBuf> {
    Some(trash_of(&find(folder).await.ok()?))
}

/// A mark beside a stamp's folder.
// Copy: a tag.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mark {
    /// Where its entry came from, from the repository's root.
    From,
    /// The system's trash would not take its entry: it stays, never sent again.
    Kept,
    /// Its entry went on to the system's trash from where it waited, where that trash would put
    /// it back.
    Sent,
    /// A demo's or a capture's run put it aside.
    Played,
}

/// The mark `m` set (`on`) or taken off the stamp of the entry waiting at `kept` (its stamp's
/// folder is its parent). The marks are a1pa's own, a few bytes; a failure leaves the entry as
/// it was.
pub fn mark_aside(kept: &Path, m: Mark, on: bool) {
    let Some(dir) = kept.parent() else {
        return;
    };
    let _ = match on {
        true => std::fs::write(mark(dir, m), b""),
        false => std::fs::remove_file(mark(dir, m)),
    };
}

/// The system's trash would not take the entry at `kept` (too large for it, a drive without one):
/// it stays where it is, marked, and is never sent again; `weight`, once weighed, is written in
/// its mark, never weighed again.
pub fn keep_aside(kept: &Path, weight: Option<u64>) {
    let Some(dir) = kept.parent() else {
        return;
    };
    // Allocated: a number's few digits, once per entry kept.
    let _ = std::fs::write(
        mark(dir, Mark::Kept),
        weight.map_or(String::new(), |w| w.to_string()),
    );
}

/// The entry at `kept` back at `from`, where it came from, if nothing took that place and that
/// place is still in a worktree (the nearest folder of it that is there holds a `.git`, or lies
/// in one that does: a repository moved, or a linked worktree removed, is never made again): a
/// demo's put aside, or an entry the user restored from the system's trash to where it waited.
/// False: it stays.
pub fn return_to(kept: &Path, from: &Path) -> bool {
    if std::fs::symlink_metadata(from).is_ok() {
        return false;
    }
    let there = from.ancestors().skip(1).find(|p| p.is_dir());
    // Allocated: a marker's path per folder above, a handful, once per entry put back.
    if !there.is_some_and(|p| p.ancestors().any(|a| a.join(".git").exists())) {
        return false;
    }
    let back = from
        .parent()
        .map_or(Ok(()), std::fs::create_dir_all)
        .and_then(|()| move_new(kept, from));
    match (back, kept.parent()) {
        (Ok(()), Some(dir)) => {
            forget(dir);
            true
        }
        _ => false,
    }
}

/// `from` renamed to `to` only if nothing is at `to`, never over an entry that came there
/// meanwhile: on Windows the rename itself refuses (`MoveFileExW` without
/// `MOVEFILE_REPLACE_EXISTING`); elsewhere a file is linked at `to` first (a link never replaces),
/// then unlinked from `from`, and a folder is renamed once its place is seen free (a rename never
/// replaces a folder that holds anything). On a volume that cannot link, a file is renamed once
/// its place is seen free.
pub fn move_new(from: &Path, to: &Path) -> std::io::Result<()> {
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn MoveFileExW(from: *const u16, to: *const u16, flags: u32) -> i32;
        }
        // Each path whole as Windows reads it past `MAX_PATH` (`\\?\`, each `/` a `\`; a share's
        // `\\?\UNC\`), ended by a NUL: built once per move. A relative path stays as it is.
        let wide = |p: &Path| -> Vec<u16> {
            let slash = u16::from(b'/');
            let path: Vec<u16> = p
                .as_os_str()
                .encode_wide()
                .map(|c| if c == slash { u16::from(b'\\') } else { c })
                .collect();
            let starts = |with: &str| {
                path.len() >= with.len() && with.encode_utf16().zip(&path).all(|(a, b)| a == *b)
            };
            let head: &str = match () {
                _ if !p.is_absolute() || starts(r"\\?\") => "",
                _ if starts(r"\\") => r"\\?\UNC",
                _ => r"\\?\",
            };
            let skip = usize::from(head.ends_with("UNC"));
            head.encode_utf16()
                .chain(path.into_iter().skip(skip))
                .chain(Some(0))
                .collect()
        };
        let (from, to) = (wide(from), wide(to));
        // SAFETY: both paths end with a NUL and outlive the call; no flag asks anything more.
        match unsafe { MoveFileExW(from.as_ptr(), to.as_ptr(), 0) } {
            0 => Err(std::io::Error::last_os_error()),
            _ => Ok(()),
        }
    }
    #[cfg(not(windows))]
    {
        let taken = || {
            std::fs::symlink_metadata(to).is_ok().then(|| {
                std::io::Error::new(std::io::ErrorKind::AlreadyExists, "its place is taken")
            })
        };
        if !std::fs::symlink_metadata(from)?.is_dir() {
            match std::fs::hard_link(from, to) {
                // The link undone when the old name cannot go: never in two places.
                Ok(()) => {
                    return std::fs::remove_file(from).inspect_err(|_| {
                        let _ = std::fs::remove_file(to);
                    });
                }
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => return Err(e),
                Err(_) => {}
            }
        }
        match taken() {
            Some(e) => Err(e),
            None => std::fs::rename(from, to),
        }
    }
}

/// A stamp's folder, empty, gone with its marks.
fn forget(dir: &Path) {
    if std::fs::remove_dir(dir).is_ok() {
        forget_marks(dir);
    }
}

/// The marks beside a stamp's folder, gone.
fn forget_marks(dir: &Path) {
    for m in [Mark::From, Mark::Kept, Mark::Sent, Mark::Played] {
        let _ = std::fs::remove_file(mark(dir, m));
    }
}

/// The file of mark `m` beside a stamp's folder (`<stamp>.kept`…).
fn mark(stamp: &Path, m: Mark) -> PathBuf {
    // Allocated: the mark's name, once per look at a stamp.
    let mut name = stamp.as_os_str().to_os_string();
    name.push(match m {
        Mark::From => ".from",
        Mark::Kept => ".kept",
        Mark::Sent => ".sent",
        Mark::Played => ".played",
    });
    PathBuf::from(name)
}
