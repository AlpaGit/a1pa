//! The usage file: read at start (a file that does not parse is kept aside before it is written
//! over), and its content as the saver writes it.

use std::collections::BTreeMap;
use std::path::Path;

use super::UsageBook;

impl UsageBook {
    /// The book at start, alone (the engine's tells the saver, `load_known`).
    #[cfg(test)]
    pub(crate) fn load(path: &Path) -> UsageBook {
        UsageBook::load_read(path).0
    }

    /// `load`, the saver told the very bytes it read (`Saver::knew`): the first write merges
    /// from them, so what another process counts from then on is counted once. A file that
    /// could not be read, even tried again, is known as nothing: the first write adds this
    /// process's count to what it holds by then, and none goes while it still can't be read
    /// (`Saver::write`), so an empty book never takes the place of the user's.
    pub(crate) fn load_known(path: &Path, saver: &crate::saver::Saver) -> UsageBook {
        let (book, read) = UsageBook::load_read(path);
        if let Some(bytes) = read {
            let _writes = saver.hold();
            // Owned: the saver's book keeps the path of each file it knows.
            saver.knew(path.to_path_buf(), bytes);
        }
        book
    }

    /// `load`, and the bytes read (None: no file, or none that could be read).
    fn load_read(path: &Path) -> (UsageBook, Option<Vec<u8>>) {
        let (by, read) = match crate::saver::read_tried(path) {
            Ok(bytes) => match serde_json::from_slice(&bytes) {
                Ok(by) => (by, Some(bytes)),
                Err(e) => {
                    tracing::warn!("usage {}: {e}", path.display());
                    crate::saver::keep_aside(path);
                    (BTreeMap::new(), Some(bytes))
                }
            },
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => (BTreeMap::new(), None),
            // Not copied aside: a file that can't be read can't be copied either, and none is
            // written over unread (`Saver::write`).
            Err(e) => {
                tracing::error!("usage {}: {e}", path.display());
                (BTreeMap::new(), None)
            }
        };
        let book = UsageBook {
            // Owned: the book writes its file there.
            path: path.to_path_buf(),
            by,
            offers: BTreeMap::new(),
            restored: BTreeMap::new(),
            removed: BTreeMap::new(),
        };
        (book, read)
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The file's content (serialized under the caller's lock, written outside it).
    pub fn to_bytes(&self) -> Option<Vec<u8>> {
        match serde_json::to_vec(&self.by) {
            Ok(bytes) => Some(bytes),
            Err(e) => {
                tracing::error!("serializing usage: {e}");
                None
            }
        }
    }
}
