//! The tests' temporary folders (AGENTS.md §9). Every crate whose tests make one takes this crate
//! as its `tempfile`: `tempfile::tempdir()` is one test's folder, gone with its `TempDir` as
//! before, and `tempfile::named` a path a test makes and names itself. Each is named for the
//! process that made it, `a1pa-test-<pid>-<id>-...` in the system's temporary folder, and the first
//! one a process asks for removes, once and beside the tests, what processes that ended left
//! there: a pass killed halfway (a machine under load, a test that hangs) never fills the disk.
//!
//! A process holds a file of its own, `a1pa-test-<pid>-<id>.lock`, as long as it runs: shut to
//! every other opener and gone with its last handle under Windows (its end, however it ends),
//! locked under Unix, where the empty file stays until a later process sweeps it. `<id>` is
//! drawn at random, so a process number another process takes again never stands for the first
//! one, and the file says whether that process still runs: what a process made goes only once
//! its file is gone, or free and made more than a moment ago. a1pa's own folders
//! (`a1pa-<kind>-chat`, its calls' folders), an older test's and any other program's never match
//! these names.

use std::collections::HashMap;
use std::fs::{File, OpenOptions};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::Duration;

pub use heavy::{Heavy, heavy};
pub use tempfile::TempDir;
pub use tree::Tree;

mod heavy;
mod long;
mod tree;

/// What every name starts with, before the process's number and its `<id>`.
const HEAD: &str = "a1pa-test-";
/// The end of a process's own file, after its `<id>`.
const LOCK: &str = ".lock";
/// The `<id>`'s length: letters and digits drawn at random.
const ID: usize = 6;
/// How old a free file must be before its process is taken for ended: under Unix a process makes
/// its file, then locks it, and a sweep in that moment must not take it.
const FRESH: Duration = Duration::from_secs(60);

/// This process: the start of its names (`a1pa-test-<pid>-<id>-`), and its file, held open.
struct Own {
    prefix: String,
    _held: File,
}

/// Made at the first name asked, once per process; an error says why none can be made.
static OWN: OnceLock<io::Result<Own>> = OnceLock::new();

/// A folder of its own for one test, gone with its `TempDir`.
pub fn tempdir() -> io::Result<TempDir> {
    tempfile::Builder::new()
        .prefix(&own()?.prefix)
        .tempdir_in(long::temp())
}

/// A path a test makes and names itself (a CLI's account, a file a child process writes):
/// `a1pa-test-<pid>-<id>-<name>`, removed with this process's other names once it ends, when the
/// test leaves it. An empty name is refused: the sweep would never know the path.
pub fn named(name: &str) -> io::Result<PathBuf> {
    if name.is_empty() {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    // Allocated: the path, once per test.
    Ok(long::temp().join(format!("{}{name}", own()?.prefix)))
}

/// Line endings as a test writes them in the git repository at `repo` (made already), whatever
/// the machine's git says: Git for Windows sets `core.autocrlf = true` for the whole system, and a
/// file git checks out (a merge, a working copy) would read back with CRLF on one machine and LF
/// on another. Written in the repository's own configuration, which wins over the system's and
/// the user's, in one append: no git process more.
pub fn keep_line_endings(repo: &Path) -> io::Result<()> {
    use std::io::Write;
    OpenOptions::new()
        .append(true)
        .open(repo.join(".git").join("config"))?
        .write_all(b"[core]\n\tautocrlf = false\n")
}

/// Removes what this process made under its names, for a process that ends on its own (a bench
/// with a `main` of its own, at its end); nothing before its first name.
pub fn leave() {
    let Some(Ok(own)) = OWN.get() else {
        return;
    };
    for entry in std::fs::read_dir(long::temp())
        .into_iter()
        .flatten()
        .flatten()
    {
        // Allocated by the listing: each name, and the path of each of this process's, once at
        // the bench's end.
        let name = entry.file_name();
        if name.to_str().is_some_and(|n| n.starts_with(&own.prefix)) {
            remove(&entry.path());
        }
    }
}

fn own() -> io::Result<&'static Own> {
    match OWN.get_or_init(start) {
        Ok(own) => Ok(own),
        // Made anew: the error stays for the next name asked, which fails the same way.
        Err(e) => Err(io::Error::new(e.kind(), e.to_string())),
    }
}

/// Holds this process's file, then sweeps what processes that ended left, on a thread of its
/// own: the tests never wait on it.
fn start() -> io::Result<Own> {
    // Owned: the sweep's thread keeps it.
    let temp = long::temp().clone();
    // Allocated: once per process, as every allocation below.
    let head = format!("{HEAD}{}-", std::process::id());
    let (held, path) = tempfile::Builder::new()
        .prefix(&head)
        .suffix(LOCK)
        .rand_bytes(ID)
        .make_in(&temp, hold)?
        .keep()?;
    let id = path
        .file_name()
        .and_then(|n| n.to_str())
        .and_then(|n| n.strip_prefix(head.as_str()))
        .and_then(|n| n.strip_suffix(LOCK))
        // Allocated: an error that never comes (tempfile names the file from these parts).
        .ok_or_else(|| io::Error::other("the process's file is not named as it was made"))?;
    let prefix = format!("{head}{id}-");
    // Owned: the sweep's thread outlives this call.
    let mine = prefix[HEAD.len()..prefix.len() - 1].to_string();
    // A sweep that cannot start leaves the names to the next process: the tests run the same.
    let _ = std::thread::Builder::new()
        .name("a1pa-test-sweep".into())
        .spawn(move || sweep(&temp, &mine));
    Ok(Own {
        prefix,
        _held: held,
    })
}

/// Opens a new file as this process's own: shut to every other opener and gone with its last
/// handle under Windows, locked under Unix.
fn hold(path: &Path) -> io::Result<File> {
    let mut open = OpenOptions::new();
    open.read(true).write(true).create_new(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        /// `FILE_FLAG_DELETE_ON_CLOSE`.
        const DELETE_ON_CLOSE: u32 = 0x0400_0000;
        open.share_mode(0).custom_flags(DELETE_ON_CLOSE);
    }
    let file = open.open(path)?;
    // Waits out a sweep that tried it in the moment between (Unix): it lets go at once.
    file.lock()?;
    Ok(file)
}

/// Removes from `temp` what processes that ended left under these names, but those of `own`
/// (this process's `<pid>-<id>`): what each made, then its file. How many entries went.
fn sweep(temp: &Path, own: &str) -> usize {
    // What each process made, by its `<pid>-<id>` (a few processes, a few entries each).
    let mut made: HashMap<String, Vec<PathBuf>> = HashMap::new();
    for entry in std::fs::read_dir(temp).into_iter().flatten().flatten() {
        // Allocated by the listing: each name once, on the sweep's own thread.
        let name = entry.file_name();
        let Some((owner, its_file)) = name.to_str().and_then(owner_of) else {
            continue;
        };
        if owner == own {
            continue;
        }
        // Owned: the process's key (once per process) and its entries' paths outlive the
        // listing.
        if !made.contains_key(owner) {
            made.insert(owner.to_owned(), Vec::new());
        }
        if !its_file && let Some(list) = made.get_mut(owner) {
            list.push(entry.path());
        }
    }
    let mut gone = 0;
    for (owner, paths) in made {
        // Allocated: one path per process.
        let lock = temp.join(format!("{HEAD}{owner}{LOCK}"));
        if !ended(&lock) {
            continue;
        }
        gone += paths.iter().filter(|p| remove(p)).count();
        // Its file last: a sweep cut short finds what is left again.
        if std::fs::remove_file(&lock).is_ok() {
            gone += 1;
        }
    }
    gone
}

/// The process (`<pid>-<id>`) a name is under, and whether the name is that process's file;
/// None: not one of these names.
fn owner_of(name: &str) -> Option<(&str, bool)> {
    let rest = name.strip_prefix(HEAD)?;
    let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
    let id = rest.get(digits..)?.strip_prefix('-')?.get(..ID)?;
    if digits == 0 || !id.bytes().all(|b| b.is_ascii_alphanumeric()) {
        return None;
    }
    let (owner, tail) = rest.split_at_checked(digits + 1 + ID)?;
    match tail {
        LOCK => Some((owner, true)),
        _ if tail.len() > 1 && tail.starts_with('-') => Some((owner, false)),
        _ => None,
    }
}

/// Whether the process of file `lock` ended: the file gone (with its last handle, or by a sweep
/// cut short), or free and older than a moment.
fn ended(lock: &Path) -> bool {
    let mut open = OpenOptions::new();
    open.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        open.share_mode(0);
    }
    match open.open(lock) {
        // Shut by the process that holds it, or not this one's to read: kept.
        Err(e) => e.kind() == io::ErrorKind::NotFound,
        Ok(file) => {
            let old = file
                .metadata()
                .and_then(|m| m.modified())
                .is_ok_and(|at| at.elapsed().is_ok_and(|age| age >= FRESH));
            old && file.try_lock().is_ok()
        }
    }
}

/// Removes an entry: a folder with all it holds, a link but never what it points to. Whether it
/// went.
fn remove(path: &Path) -> bool {
    match std::fs::symlink_metadata(path) {
        Ok(m) if m.is_dir() => std::fs::remove_dir_all(path).is_ok(),
        // A file or a link (a link to a folder goes as a folder under Windows).
        Ok(_) => std::fs::remove_file(path)
            .or_else(|_| std::fs::remove_dir(path))
            .is_ok(),
        Err(_) => false,
    }
}

#[cfg(test)]
mod tests;
