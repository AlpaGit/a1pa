//! The files of the store nothing names any more go (docs/STORAGE.md §3.6): those of the
//! conversations deleted for good, one taken out of a draft before it was sent, the copy of a text
//! file sent (its words are in the journal).
//!
//! Only a file kept more than `GRACE` ago can go (keeping one again dates it, `files::touch`), so
//! that one on its way into a message, a draft or a queue is never taken. Everything that can
//! name a file is read: every conversation's journal (its images, and the ids its texts hold) and
//! every other file of its folder (its meta: the draft's files, the queue, a message on its way;
//! its side questions; its sub-agents' threads, unpacked), then the data folder's own files (the
//! projects' icons, the drafts put aside, the work lists). Any run of exactly 32 hex digits counts
//! as a name: a word that only looks like one keeps a file, never the other way around.

use std::collections::{HashMap, HashSet};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

/// How long a file stays after it was last kept, named or not.
pub(super) const GRACE: Duration = Duration::from_secs(24 * 60 * 60);
/// The largest file read whole to find names in (a sub-agent's thread unpacked, a meta): what is
/// longer is read up to there.
const READ_CAP: u64 = 256 * 1024 * 1024;

/// What a collection took away.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Swept {
    pub files: usize,
    pub bytes: u64,
}

/// Takes away the files of data folder `data`'s store that nothing names, kept before
/// `now - GRACE`; `ram` names some too (the metas as the engine holds them). A file that can't
/// be read is counted as naming everything it might: the collection stops and nothing goes.
pub(super) fn sweep(data: &Path, now: SystemTime, ram: &[u8]) -> std::io::Result<Swept> {
    let store = data.join("files");
    let Some(before) = now.checked_sub(GRACE) else {
        return Ok(Swept::default());
    };
    let mut old = candidates(&store, before)?;
    if old.is_empty() {
        return Ok(Swept::default());
    }
    let mut mark = |id: &[u8; 32]| {
        old.remove(id);
    };
    names_in(ram, &mut mark);
    names_in_conversations(&data.join("conversations"), &mut mark)?;
    names_in_folder_files(data, &mut mark)?;
    names_in_tree(&data.join("worklists"), &mut mark)?;
    let mut swept = Swept::default();
    for (id, links) in old {
        // Allocated: the id's name, once per file taken away.
        let main = store.join(String::from_utf8_lossy(&id).as_ref());
        // Kept again since it was listed: it stays.
        let len = match main.metadata() {
            Ok(m) if m.modified().is_ok_and(|t| t < before) => m.len(),
            _ => continue,
        };
        // Its links (`files/<id>.<ext>`, the same bytes) first, then itself.
        for link in links {
            let _ = std::fs::remove_file(link);
        }
        if std::fs::remove_file(&main).is_ok() {
            swept.files += 1;
            swept.bytes += len;
        }
    }
    Ok(swept)
}

/// The ids of the store's files kept before `before`, each with its links (`<id>.<ext>`).
fn candidates(
    store: &Path,
    before: SystemTime,
) -> std::io::Result<HashMap<[u8; 32], Vec<PathBuf>>> {
    let entries = match std::fs::read_dir(store) {
        Ok(entries) => entries,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(HashMap::new()),
        Err(e) => return Err(e),
    };
    // Allocated: the store's names once (a few thousand), the old ones' links with them.
    let mut old = HashSet::new();
    let mut links: Vec<([u8; 32], PathBuf)> = Vec::new();
    for e in entries.flatten() {
        let name = e.file_name();
        let bytes = name.as_encoded_bytes();
        if let Some(id) = as_id(bytes) {
            if e.metadata()
                .and_then(|m| m.modified())
                .is_ok_and(|t| t < before)
            {
                old.insert(id);
            }
        } else if bytes.len() > 33
            && bytes[32] == b'.'
            && let Some(id) = as_id(&bytes[..32])
        {
            links.push((id, e.path()));
        }
    }
    let mut out: HashMap<[u8; 32], Vec<PathBuf>> =
        old.into_iter().map(|id| (id, Vec::new())).collect();
    for (id, path) in links {
        if let Some(l) = out.get_mut(&id) {
            l.push(path);
        }
    }
    Ok(out)
}

/// A file of the store's own name: its 32 hex digits, nothing else.
fn as_id(name: &[u8]) -> Option<[u8; 32]> {
    let id: [u8; 32] = name.try_into().ok()?;
    id.iter().all(u8::is_ascii_hexdigit).then_some(id)
}

/// Every run of exactly 32 hex digits in `bytes`, lower-cased.
fn names_in(bytes: &[u8], mark: &mut dyn FnMut(&[u8; 32])) {
    let mut run = 0usize;
    for (k, b) in bytes.iter().enumerate() {
        if b.is_ascii_hexdigit() {
            run += 1;
            continue;
        }
        if run == 32 {
            let mut id = [0u8; 32];
            id.copy_from_slice(&bytes[k - 32..k]);
            id.make_ascii_lowercase();
            mark(&id);
        }
        run = 0;
    }
    if run == 32 {
        let mut id = [0u8; 32];
        id.copy_from_slice(&bytes[bytes.len() - 32..]);
        id.make_ascii_lowercase();
        mark(&id);
    }
}

/// Every conversation folder: its journal's images and texts, and its other files.
fn names_in_conversations(root: &Path, mark: &mut dyn FnMut(&[u8; 32])) -> std::io::Result<()> {
    let entries = match std::fs::read_dir(root) {
        Ok(entries) => entries,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e),
    };
    for e in entries.flatten() {
        let dir = e.path();
        if !dir.is_dir() {
            continue;
        }
        let mut failed = None;
        alpaa_memory::store::messages_back(&dir, |_, rec| {
            for img in &rec.images {
                let hex = crate::files::hex(img);
                let mut id = [0u8; 32];
                id.copy_from_slice(hex.as_bytes());
                mark(&id);
            }
            names_in(rec.text.as_bytes(), mark);
            true
        })
        .or_else(|e| match e.kind() {
            std::io::ErrorKind::NotFound => Ok(()),
            _ => Err(e),
        })
        .unwrap_or_else(|e| failed = Some(e));
        if let Some(e) = failed {
            return Err(refused(&dir, e));
        }
        names_in_tree_but_journal(&dir, mark)?;
    }
    Ok(())
}

/// The files of a conversation's folder but its journal (read above), its index and its lock.
fn names_in_tree_but_journal(dir: &Path, mark: &mut dyn FnMut(&[u8; 32])) -> std::io::Result<()> {
    for e in std::fs::read_dir(dir)?.flatten() {
        let name = e.file_name();
        let skip = matches!(
            name.to_str(),
            Some(
                "main"
                    | "main.idx"
                    | "main.state"
                    | "lock"
                    | "tree"
                    | "tree.idx"
                    | alpaa_memory::BASE
            )
        );
        if skip {
            continue;
        }
        let path = e.path();
        if path.is_dir() {
            names_in_tree(&path, mark)?;
        } else {
            names_in_file(&path, mark)?;
        }
    }
    Ok(())
}

/// Every file below `dir`.
fn names_in_tree(dir: &Path, mark: &mut dyn FnMut(&[u8; 32])) -> std::io::Result<()> {
    let entries = match std::fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e),
    };
    for e in entries.flatten() {
        let path = e.path();
        if path.is_dir() {
            names_in_tree(&path, mark)?;
        } else {
            names_in_file(&path, mark)?;
        }
    }
    Ok(())
}

/// The data folder's own files (not its folders): the projects, the drafts put aside, the rest.
fn names_in_folder_files(data: &Path, mark: &mut dyn FnMut(&[u8; 32])) -> std::io::Result<()> {
    for e in std::fs::read_dir(data)?.flatten() {
        let path = e.path();
        if path.is_file() {
            names_in_file(&path, mark)?;
        }
    }
    Ok(())
}

/// One file's names: unpacked first when it is zstd (a sub-agent's thread). An empty file names
/// nothing and is not read: the data folder's lock files are empty, and a1pa holds them locked
/// (on Windows, a read of a locked file is refused, which would stop every collection).
fn names_in_file(path: &Path, mark: &mut dyn FnMut(&[u8; 32])) -> std::io::Result<()> {
    let file = match std::fs::File::open(path) {
        Ok(f) => f,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(refused(path, e)),
    };
    if file.metadata().map_err(|e| refused(path, e))?.len() == 0 {
        return Ok(());
    }
    // Allocated: one file's bytes at a time, up to the cap.
    let mut bytes = Vec::new();
    file.take(READ_CAP)
        .read_to_end(&mut bytes)
        .map_err(|e| refused(path, e))?;
    if bytes.starts_with(&[0x28, 0xb5, 0x2f, 0xfd]) {
        let mut out = Vec::new();
        if zstd::stream::read::Decoder::new(&bytes[..])
            .and_then(|d| d.take(READ_CAP).read_to_end(&mut out))
            .is_ok()
        {
            names_in(&out, mark);
        }
    }
    names_in(&bytes, mark);
    Ok(())
}

/// Error `e` reading `path`, said with the file's name and its folder's (a conversation's id),
/// never the rest of the path (the user's name is in it).
fn refused(path: &Path, e: std::io::Error) -> std::io::Error {
    let folder = path.parent().and_then(Path::file_name).unwrap_or_default();
    let file = path.file_name().unwrap_or_default();
    // Allocated: the words of an error, once a collection at most.
    std::io::Error::new(
        e.kind(),
        format!("{}/{}: {e}", folder.display(), file.display()),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(text: &str) -> Vec<String> {
        let mut out = Vec::new();
        names_in(text.as_bytes(), &mut |id| {
            out.push(String::from_utf8_lossy(id).into_owned())
        });
        out
    }

    /// A name is a run of exactly 32 hex digits, wherever it stands; a longer run (a commit's
    /// hash) is none.
    #[test]
    fn a_name_is_exactly_thirty_two_hex_digits() {
        let a = "0123456789abcdef0123456789ABCDEF";
        assert_eq!(
            ids(&format!("kept at files/{a}.png and {a}")),
            vec![a.to_lowercase(), a.to_lowercase()]
        );
        assert!(ids(&format!("{a}00")).is_empty());
        assert!(ids("0123456789abcdef").is_empty());
    }

    /// The data folder's lock, held as a running a1pa holds it, stops nothing: a file of the
    /// store nothing names goes. Before, the lock's refused read stopped every collection.
    #[test]
    fn a_lock_held_in_the_data_folder_does_not_stop_the_collection() {
        let dir = tempfile::tempdir().unwrap();
        let data = dir.path();
        std::fs::create_dir_all(data.join("files")).unwrap();
        let unnamed = data.join("files").join("0123456789abcdef0123456789abcdef");
        std::fs::write(&unnamed, b"named by nothing").unwrap();
        let lock = std::fs::File::create(data.join("instance.lock")).unwrap();
        lock.try_lock().unwrap();
        let later = SystemTime::now() + 2 * GRACE;
        let swept = sweep(data, later, b"").unwrap();
        assert_eq!(
            swept,
            Swept {
                files: 1,
                bytes: 16
            }
        );
        assert!(!unnamed.exists());
        lock.unlock().unwrap();
    }
}
