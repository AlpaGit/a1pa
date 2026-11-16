//! The disk under the saver: a file read (tried again when a read fails for a moment), written
//! atomically, put to the disk itself for the rare write a machine that stops must find, and
//! kept aside when it does not read as one.

use std::path::{Path, PathBuf};
use std::time::Duration;

/// How many times a shared file is read before it is taken as unreadable, and the pause between
/// two tries: a read that fails for a moment (another program holding the file, another
/// process moving its copy in place) must neither leave the engine on defaults at the start
/// nor hold a write back.
const READ_TRIES: u32 = 3;
const READ_PAUSE: Duration = Duration::from_millis(20);

/// A shared file's bytes, the read tried again a few times when it fails for another reason
/// than the file's absence (the caller logs the last failure): at the start, and before
/// a write that merges.
pub(crate) fn read_tried(path: &Path) -> std::io::Result<Vec<u8>> {
    let mut tries = 1;
    loop {
        match std::fs::read(path) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound && tries < READ_TRIES => {
                tracing::debug!("{} not read ({e}): tried again", path.display());
                tries += 1;
                // No pause in a test: no other program holds its files.
                if !tested() {
                    std::thread::sleep(READ_PAUSE);
                }
            }
            read => return read,
        }
    }
}

/// `bytes` as `path`'s content: written beside it, then moved in place; the copy beside goes when
/// either fails. The name beside it is this process's own: another process writing the same file
/// never moves a half-written copy. Nothing is flushed to the disk itself here: the few writes a
/// machine that stops must find do it after (`sync`). The folder is made only when the copy finds
/// none: asked at each write, it cost a fifth of a small file's write on Windows.
pub(crate) fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    // Allocated: the copy's name beside the file, once per write.
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(format!(".{}.new", std::process::id()));
    let tmp = PathBuf::from(tmp);
    let copied = match std::fs::write(&tmp, bytes) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => match path.parent() {
            Some(dir) => {
                std::fs::create_dir_all(dir)?;
                std::fs::write(&tmp, bytes)
            }
            None => Err(e),
        },
        copied => copied,
    };
    let written = copied.and_then(|()| std::fs::rename(&tmp, path));
    if written.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    written
}

/// Set by tests: `sync` returns at once. What it guards against (a machine that stops) can't
/// happen in a test, and each flush costs milliseconds on Windows, on every message sent.
static NO_SYNC: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Tests only: this process's writes skip the flush to the disk itself (`sync`), the
/// memories' journals and the search index too, and the process is a test's (`tested`).
#[doc(hidden)]
pub fn tests_without_disk_flush() {
    NO_SYNC.store(true, std::sync::atomic::Ordering::Relaxed);
    alpaa_memory::store::tests_without_disk_flush();
}

/// `path`'s content on disk for good, not only in the system's cache: for the rare write a
/// machine that stops must still find (a message on its way, `chat::send`). Windows flushes
/// through a handle that may write; elsewhere the folder holds the move in place, flushed too.
pub(crate) fn sync(path: &Path) -> std::io::Result<()> {
    if !flushes() {
        return Ok(());
    }
    std::fs::OpenOptions::new()
        .write(true)
        .open(path)?
        .sync_all()?;
    #[cfg(unix)]
    if let Some(dir) = path.parent() {
        std::fs::File::open(dir)?.sync_all()?;
    }
    Ok(())
}

/// Whether this process's writes are flushed to the disk itself: never in a test.
pub(crate) fn flushes() -> bool {
    !tested()
}

/// Whether this process runs tests: the engine's own, or those that set
/// `tests_without_disk_flush` (the integration tests, the terminal's dictation); never a1pa
/// itself. A test's search index closes at once, on the caller's thread (`Search::close`), its
/// setup steps end sooner (`copies::setup`), a dictation of its own ends its tasks when dropped
/// (`Dictation`): its temporary folder goes whole, and a stalled step never holds it; and the
/// limits' clock follows its runtime's when that one is paused (`limits::now_ms`).
pub(crate) fn tested() -> bool {
    cfg!(test) || NO_SYNC.load(std::sync::atomic::Ordering::Relaxed)
}

/// Keeps an unreadable file aside (`<name>.bad`, else `<name>.bad.2`…) before anything is
/// written over it: whatever it holds stays for the user, and for a later repair.
pub(crate) fn keep_aside(path: &Path) -> bool {
    let Some(free) = aside(path) else {
        return false;
    };
    match std::fs::copy(path, &free) {
        Ok(_) => {
            tracing::warn!(
                "{} could not be read: kept as {}",
                path.display(),
                free.display()
            );
            true
        }
        Err(e) => {
            tracing::error!("{} could not be read nor kept aside: {e}", path.display());
            false
        }
    }
}

/// A free name beside `path` to keep it aside under (`<name>.bad`, else `<name>.bad.2`...).
fn aside(path: &Path) -> Option<PathBuf> {
    let name = |k: u32| {
        // Allocated: a name to try, a few at most.
        let mut s = path.as_os_str().to_owned();
        s.push(if k == 1 {
            ".bad".to_string()
        } else {
            format!(".bad.{k}")
        });
        PathBuf::from(s)
    };
    let free = (1..1000).map(name).find(|p| !p.exists());
    if free.is_none() {
        tracing::error!("{}: no free name to keep it aside", path.display());
    }
    free
}
