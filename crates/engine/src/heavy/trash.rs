//! The system's trash, where an entry put aside goes once its Undo has had its time: Windows'
//! Recycle Bin (`recycle`), the user's trash on macOS (`~/.Trash`) and on Linux (the
//! freedesktop.org trash, with where the entry came from, so the file manager can put it back).
//! On Windows an entry goes from where it waits (never back in the working tree, even an
//! instant, where a commit or an agent's shell could take it), marked sent: restored by the Recycle Bin to where
//! it waited, a look puts it back where it came from. Only when the Recycle Bin of its drive
//! will take it (turned on, by its settings and by no policy, the entry within its size, no
//! path in it too long for the file operation): Windows never has to ask about deleting it for
//! good. Nothing is ever deleted for good: an entry the system's trash refuses stays where it
//! waits, marked (`alpaa_git::keep_aside`), said in the log once and never sent again; the git
//! panel says it. Any other failure (a file held an instant by another program) is tried again
//! at a later look. One send or one look's moves at a time where a repository's entries wait,
//! whichever of its folders looks (a lock keyed by that folder); an action of a1pa's never waits
//! on a send. A demo's or a capture's run never reaches the user's trash.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use alpaa_git::Mark;

use super::UNDO_FOR;

/// The lock of where a repository's entries wait (`git::GitLocks`, keyed by that folder), held
/// for a whole send and for a look's moves: no look of another of its folders moves an entry
/// meanwhile, nor sends it twice.
pub(crate) type Lock = Arc<tokio::sync::Mutex<()>>;

/// Past its Undo, this long more (seconds) before a look sends an entry on: the wait of the run
/// that put it aside sends it first (`Inner::trash_later`), a look only takes what a run left.
const LATE: i64 = 300;

/// A demo's or a capture's run (a scenario, a script played, a window captured): what it puts
/// aside never reaches the user's trash. It is marked, and a run of the user's own puts it back
/// where it came from.
pub(crate) fn played() -> bool {
    ["A1PA_SCENARIO", "A1PA_SCRIPT", "A1PA_CAPTURE"]
        .iter()
        .any(|v| std::env::var_os(v).is_some_and(|s| !s.is_empty()))
}

/// Entry `path` of `folder`'s repository, put aside with `stamp`, to the system's trash.
pub(super) async fn send_on(folder: &Path, path: &str, stamp: u64, waiting: Lock) {
    let _sending = waiting.lock().await;
    let Some(kept) = alpaa_git::aside_at(folder, path, stamp).await else {
        return;
    };
    let Some(root) = alpaa_git::top_of(folder).await else {
        return;
    };
    // Owned: where it came from, into the blocking send.
    let from = root.join(path.trim_end_matches('/'));
    if let Err(e) = tokio::task::spawn_blocking(move || to_trash(&kept, &from)).await {
        tracing::warn!("heavy: a send stopped: {e}");
    }
}

/// An entry that stays where it waits, as the panel's line counts it: where it is, what it
/// weighs when its mark says, and whether it is kept for good (its weight written once).
struct Stays {
    path: PathBuf,
    weight: Option<u64>,
    kept: bool,
}

impl Stays {
    fn of(a: alpaa_git::Aside) -> Stays {
        Stays {
            path: a.path,
            weight: a.weight,
            kept: a.kept,
        }
    }
}

/// What waits aside in `folder`'s repository (`now`, in seconds since the Unix epoch): what a
/// played run left, and what the user restored from the system's trash to where it waited, go
/// back where they came from; what a1pa left and did not send on (it quit meanwhile) is sent
/// now, once its Undo's time has passed. An entry with no mark of where it came from is never
/// sent: it stays, kept, counted. A look never waits: while a send holds where the entries
/// wait, it only counts, and tidies nothing. Answers what stays: what the trash would not take, what could not go back, and
/// what is late and not gone yet (how many entries, what they weigh).
pub(super) async fn sweep(folder: &Path, now: i64, waiting: Lock) -> (usize, u64) {
    let held = waiting.try_lock().ok();
    let left = alpaa_git::left_aside(folder, held.is_some()).await;
    let playing = played();
    // The entries that stay, those to put back and those to send, a few each.
    let (mut stay, mut back, mut due) = (Vec::new(), Vec::new(), Vec::new());
    for a in left {
        let at = i64::try_from(a.stamp / 1000).unwrap_or(i64::MAX);
        let late = at.saturating_add(UNDO_FOR.as_secs() as i64 + LATE) < now;
        match () {
            _ if a.kept => stay.push(Stays::of(a)),
            // Marked kept once (its weight then written once), under the lock.
            _ if a.from.is_none() => {
                if held.is_some() {
                    alpaa_git::keep_aside(&a.path, None);
                }
                stay.push(Stays {
                    kept: held.is_some(),
                    ..Stays::of(a)
                })
            }
            // Nothing moves while a played run plays: what it put aside waits for the user's.
            _ if playing => {}
            _ if a.played || a.sent => back.push(a),
            _ if late => due.push(a),
            _ => {}
        }
    }
    let work = !back.is_empty() || !due.is_empty();
    if held.is_some() && work {
        let moved = tokio::task::spawn_blocking(move || {
            // Owned: what stays after the moves, a few.
            let mut left = Vec::new();
            for a in back {
                if !a
                    .from
                    .as_deref()
                    .is_some_and(|f| alpaa_git::return_to(&a.path, f))
                {
                    // Its place taken: it stays, said, never sent again.
                    alpaa_git::mark_aside(&a.path, Mark::Sent, false);
                    alpaa_git::keep_aside(&a.path, None);
                    left.push(Stays {
                        kept: true,
                        ..Stays::of(a)
                    });
                }
            }
            for a in due {
                let went = a.from.as_deref().is_some_and(|f| to_trash(&a.path, f));
                if !went {
                    left.push(Stays::of(a));
                }
            }
            left
        })
        .await;
        match moved {
            Ok(left) => stay.extend(left),
            Err(e) => tracing::warn!("heavy: a look's moves stopped: {e}"),
        }
    } else {
        // Not moved this look: what is late, and what goes back, stays meanwhile.
        stay.extend(due.into_iter().chain(back).map(Stays::of));
    }
    drop(held);
    // Weighed off the runtime's workers: what stays aside, for the panel's line. An entry kept
    // for good is weighed once, its weight written in its mark.
    let weighed = tokio::task::spawn_blocking(move || {
        let bytes = stay
            .iter()
            .map(|s| {
                s.weight.unwrap_or_else(|| {
                    let w = measure(&s.path).0;
                    if s.kept {
                        alpaa_git::keep_aside(&s.path, Some(w));
                    }
                    w
                })
            })
            .sum();
        (stay.len(), bytes)
    })
    .await;
    weighed.unwrap_or_else(|e| {
        tracing::warn!("heavy: a weighing stopped: {e}");
        (0, 0)
    })
}

/// What `path` weighs, a folder whole (never through a link), and the longest path in it, itself
/// included (in the units Windows counts a path in).
fn measure(path: &Path) -> (u64, usize) {
    let Ok(meta) = std::fs::symlink_metadata(path) else {
        return (0, 0);
    };
    let mut longest = units(path.as_os_str());
    if !meta.is_dir() {
        return (meta.len(), longest);
    }
    // The folders still to read with their lengths; a stack, reused through the walk.
    let mut todo = vec![(path.to_path_buf(), longest)];
    let mut bytes = 0;
    while let Some((dir, at)) = todo.pop() {
        for e in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            // Its folder's length, a separator and its name: no path made for a file.
            let n = at + 1 + units(&e.file_name());
            longest = longest.max(n);
            match e.file_type() {
                Ok(t) if t.is_dir() => todo.push((e.path(), n)),
                Ok(t) if t.is_file() => bytes += e.metadata().map_or(0, |m| m.len()),
                _ => {}
            }
        }
    }
    (bytes, longest)
}

/// A path's length as Windows counts it (UTF-16 units); elsewhere, its bytes (never read there).
fn units(s: &std::ffi::OsStr) -> usize {
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        s.encode_wide().count()
    }
    #[cfg(not(windows))]
    {
        s.len()
    }
}

/// Sends `kept` to the system's trash; `from`: where it was before it was put aside, recorded
/// where the system keeps it. Blocking. Sent from where it waited (where the system's trash
/// would restore it), it is marked sent once gone: restored there, it is told. A refusal
/// (`Unsupported`, or another volume than the trash's: `EXDEV`) leaves it where it is, marked so
/// it is never sent again, and said in the log; anything else leaves it to a later look. True:
/// it went.
fn to_trash(kept: &Path, from: &Path) -> bool {
    /// `EXDEV`, the same on Linux and macOS: a rename across volumes.
    const ACROSS: i32 = 18;
    match system(kept, from) {
        Ok(here) => {
            if here {
                alpaa_git::mark_aside(kept, Mark::Sent, true);
            }
            return true;
        }
        Err(e)
            if e.kind() == std::io::ErrorKind::Unsupported
                || (cfg!(unix) && e.raw_os_error() == Some(ACROSS)) =>
        {
            alpaa_git::keep_aside(kept, None);
            tracing::warn!("heavy: kept aside: {e}");
        }
        Err(e) => tracing::debug!("heavy: sent again later: {e}"),
    }
    false
}

/// Tests never reach the user's trash: an entry sent there is removed, as sent from where it
/// waited.
#[cfg(test)]
fn system(kept: &Path, _from: &Path) -> std::io::Result<bool> {
    match std::fs::symlink_metadata(kept)?.is_dir() {
        true => std::fs::remove_dir_all(kept)?,
        false => std::fs::remove_file(kept)?,
    }
    Ok(true)
}

/// Never in a played run, whoever calls it: a run of the user's own puts it back.
#[cfg(not(test))]
fn demo() -> std::io::Result<()> {
    match played() {
        true => Err(std::io::Error::other("a played run keeps it aside")),
        false => Ok(()),
    }
}

/// True: sent from where it waited (see the module).
#[cfg(all(windows, not(test)))]
fn system(kept: &Path, _from: &Path) -> std::io::Result<bool> {
    use super::recycle;
    demo()?;
    let (bytes, longest) = measure(kept);
    recycle::takes(kept, bytes)?;
    // A path past what Windows' file operation reads (`MAX_PATH`, its NUL included): it would
    // ask rather than recycle it.
    if longest >= recycle::MAX_PATH {
        return Err(recycle::refused("a path too long for it"));
    }
    recycle::recycle(kept).map(|()| true)
}

/// False: the system's trash keeps where it came from, or cannot put it back.
#[cfg(all(target_os = "macos", not(test)))]
fn system(kept: &Path, _from: &Path) -> std::io::Result<bool> {
    demo()?;
    let home = std::env::var_os("HOME")
        // Owned: the home folder, once per entry.
        .map(PathBuf::from)
        .ok_or_else(|| std::io::Error::other("no home folder"))?;
    // Allocated: the trash's path, once per entry.
    let trash = home.join(".Trash");
    let name = kept
        .file_name()
        .ok_or_else(|| std::io::Error::other("no name"))?;
    for k in 1..1000u32 {
        // Allocated: a name tried, once per try.
        let to = trash.join(numbered(name, k));
        if std::fs::symlink_metadata(&to).is_err() {
            return std::fs::rename(kept, to).map(|()| false);
        }
    }
    Err(std::io::Error::other("no free name in the trash"))
}

/// False: the freedesktop.org trash puts it back where it came from.
#[cfg(all(unix, not(target_os = "macos"), not(test)))]
fn system(kept: &Path, from: &Path) -> std::io::Result<bool> {
    demo()?;
    let data = std::env::var_os("XDG_DATA_HOME")
        // Owned: the data folder, once per entry.
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        // Allocated: as above, from the home folder.
        .or_else(|| std::env::var_os("HOME").map(|h| Path::new(&h).join(".local/share")))
        .ok_or_else(|| std::io::Error::other("no home folder"))?;
    // Allocated: the date as the specification writes it, once per entry.
    let when = chrono::Local::now().format("%Y-%m-%dT%H:%M:%S").to_string();
    // Allocated: the trash's path, once per entry.
    freedesktop(&data.join("Trash"), kept, from, &when).map(|()| false)
}

/// `name`, or `name k` from the second on: a free name in a trash.
#[cfg(any(
    all(target_os = "macos", not(test)),
    all(unix, not(target_os = "macos"))
))]
fn numbered(name: &std::ffi::OsStr, k: u32) -> std::ffi::OsString {
    // Owned: the name tried, once per try.
    let mut n = name.to_os_string();
    if k > 1 {
        n.push(format!(" {k}"));
    }
    n
}

/// The freedesktop.org trash in `trash`: a free name reserved by its `info` file (made only if
/// new), which says where the entry came from and when, then the entry moved into `files`.
#[cfg(all(unix, not(target_os = "macos")))]
fn freedesktop(trash: &Path, kept: &Path, from: &Path, when: &str) -> std::io::Result<()> {
    use std::fmt::Write as _;
    use std::io::Write;
    use std::os::unix::ffi::OsStrExt;
    let (files, info) = (trash.join("files"), trash.join("info"));
    std::fs::create_dir_all(&files)?;
    std::fs::create_dir_all(&info)?;
    let name = kept
        .file_name()
        .ok_or_else(|| std::io::Error::other("no name"))?;
    // The path as the specification wants it, each byte past the plain ones escaped: built once
    // per entry.
    let mut path = String::new();
    for &b in from.as_os_str().as_bytes() {
        match b {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'/' | b'-' | b'_' | b'.' | b'~' => {
                path.push(char::from(b))
            }
            _ => {
                let _ = write!(path, "%{b:02X}");
            }
        }
    }
    for k in 1..1000u32 {
        let n = numbered(name, k);
        // Owned: the info file's name, once per try.
        let mut info_name = n.clone();
        info_name.push(".trashinfo");
        let info_path = info.join(&info_name);
        match std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&info_path)
        {
            Ok(mut f) => {
                let wrote = write!(f, "[Trash Info]\nPath={path}\nDeletionDate={when}\n")
                    .and_then(|()| std::fs::rename(kept, files.join(&n)));
                if wrote.is_err() {
                    let _ = std::fs::remove_file(&info_path);
                }
                return wrote;
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e),
        }
    }
    Err(std::io::Error::other("no free name in the trash"))
}

#[cfg(all(test, unix, not(target_os = "macos")))]
mod tests {
    use super::*;

    /// An entry goes into the freedesktop.org trash with where it came from; a second of the same
    /// name takes the next free one.
    #[test]
    fn an_entry_goes_to_the_freedesktop_trash_with_its_place() {
        let dir = tempfile::tempdir().unwrap();
        let trash = dir.path().join("Trash");
        for k in 0..2 {
            let kept = dir.path().join(format!("aside{k}")).join("dump 1.sql");
            std::fs::create_dir_all(kept.parent().unwrap()).unwrap();
            std::fs::write(&kept, "x").unwrap();
            let from = Path::new("/w/shop/dump 1.sql");
            freedesktop(&trash, &kept, from, "2026-11-13T02:00:00").unwrap();
            assert!(!kept.exists());
        }
        let info = std::fs::read_to_string(trash.join("info/dump 1.sql 2.trashinfo")).unwrap();
        assert_eq!(
            info,
            "[Trash Info]\nPath=/w/shop/dump%201.sql\nDeletionDate=2026-11-13T02:00:00\n"
        );
        assert!(trash.join("files/dump 1.sql").exists());
    }
}
