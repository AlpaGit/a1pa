//! A held file on another volume returned whole: copying never writes over the destination.

use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use crate::snapshot::Print;

static NEXT: AtomicU64 = AtomicU64::new(0);
const PREFIX: &str = ".a1pa-sync-back-";

/// Copies `from` beside `at`, then publishes it in one move only while `at` is still `before`.
/// The receipt in the held folder names an unfinished copy, cleaned on the next try. A crash
/// between creating its file and writing the receipt can leave an empty file, never user bytes.
pub(super) fn put(from: &Path, at: &Path, before: Print) -> io::Result<()> {
    let parent = at.parent().ok_or_else(|| io::Error::other("no parent"))?;
    // Allocated once per cross-volume restore: a receipt beside the numbered held file.
    let receipt = from.with_extension("copy");
    if let Ok(name) = std::fs::read_to_string(&receipt) {
        let name_path = Path::new(&name);
        if !name.starts_with(PREFIX)
            || name_path.components().count() != 1
            || !matches!(
                name_path.components().next(),
                Some(std::path::Component::Normal(_))
            )
        {
            return Err(io::Error::other("invalid restore copy receipt"));
        }
        let old = parent.join(name_path);
        match remove(&old) {
            Ok(()) => {}
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(e),
        }
    }
    let (name, mut file) = loop {
        // Allocated: an owned temporary name. create_new never touches a pre-existing file,
        // including one left by a different repository or a reused process number.
        let name = format!(
            "{PREFIX}{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        );
        match std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(parent.join(&name))
        {
            Ok(file) => break (name, file),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    };
    // Owned once: cleanup must outlive the copy and its open handles, including on error.
    let temporary = Temporary(parent.join(&name));
    // Allocated once: the receipt itself is published whole, never an incomplete filename.
    let receipt_new = receipt.with_extension("copy.new");
    std::fs::write(&receipt_new, name.as_bytes())?;
    std::fs::rename(receipt_new, &receipt)?;
    let mut source = std::fs::File::open(from)?;
    io::copy(&mut source, &mut file)?;
    file.flush()?;
    // Close both before publishing: Windows may refuse a rename of an open file.
    drop((source, file));
    std::fs::set_permissions(&temporary.0, std::fs::metadata(from)?.permissions())?;
    if super::back::now_print(at) != before {
        return Err(io::Error::other("the destination changed while copying"));
    }
    match before == Print::Absent {
        true => crate::move_new(&temporary.0, at)?,
        false => std::fs::rename(&temporary.0, at)?,
    }
    std::fs::remove_file(receipt)
}

struct Temporary(PathBuf);

impl Drop for Temporary {
    fn drop(&mut self) {
        let _ = remove(&self.0);
    }
}

/// The temporary alone is ours: a copied read-only flag must not prevent its cleanup on
/// Windows. The destination's permissions are never changed to make a restore succeed.
fn remove(path: &Path) -> io::Result<()> {
    #[cfg(windows)]
    if let Ok(meta) = std::fs::metadata(path) {
        let mut permissions = meta.permissions();
        if permissions.readonly() {
            // Windows only: this clears FILE_ATTRIBUTE_READONLY, not Unix mode bits.
            #[allow(clippy::permissions_set_readonly_false)]
            permissions.set_readonly(false);
            std::fs::set_permissions(path, permissions)?;
        }
    }
    std::fs::remove_file(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_copy_publishes_whole_and_never_over_a_later_write() {
        let dir = tempfile::tempdir().expect("folder");
        let (held, at) = (dir.path().join("0"), dir.path().join("a.txt"));
        std::fs::write(&held, b"complete held bytes").expect("held");
        std::fs::write(&at, b"later write").expect("later");
        let partial = ".a1pa-sync-back-interrupted";
        std::fs::write(dir.path().join(partial), b"com").expect("partial");
        std::fs::write(held.with_extension("copy"), partial).expect("receipt");
        assert!(put(&held, &at, Print::of(b"git's version")).is_err());
        assert_eq!(std::fs::read(&at).expect("intact"), b"later write");
        assert!(!dir.path().join(partial).exists());
        put(&held, &at, Print::of(b"later write")).expect("published whole");
        assert_eq!(std::fs::read(&at).expect("whole"), b"complete held bytes");
        assert!(
            held.exists(),
            "retry source stays until the guard is removed"
        );
        assert!(!held.with_extension("copy").exists());
        assert_eq!(std::fs::read_dir(dir.path()).expect("entries").count(), 2);
    }
}
