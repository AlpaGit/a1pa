//! What each instruction file weighed once its optimization ended: the action offers itself again
//! for an optimized file only when it has grown by a fifth since, never because it is large (the
//! user's choice, 2026-11-12). Each call of the work that ends weighs the files it worked on, in
//! its own folders (only one work writes there at a time): a call that failed before the agent
//! wrote leaves the size its retry makes. Putting the files back counts as an end too: what the
//! user chose to keep is not offered again until it grows.
//!
//! A file goes by its place in its repository (`place`): a file of a working copy of a1pa's is
//! its repository's, so an optimization holds in every copy made since; its path is read part
//! by part, without case on Windows, whose names ignore it.
//!
//! On disk (docs/STORAGE.md): `<data>/optimize/since.bin`, 12 bytes per file ever optimized
//! (never taken out): the first 8 bytes of the SHA-256 of its place, then its size (`u32`,
//! little-endian; `PENDING` from the work's start to the end of its first call, or, if none
//! ends, to the first look while no work writes there), the whole file written again on each
//! change; absent while no file was optimized. A file unreadable or of another length reads as
//! empty: the action then offers itself as for a file never optimized.

use std::path::{Path, PathBuf};

use parking_lot::Mutex;
use sha2::Digest as _;

use super::Found;

/// The record's name in `<data>/optimize/`, beside the copies' folders.
const NAME: &str = "since.bin";
/// A size not measured yet: the work may still write.
const PENDING: u32 = u32::MAX;
/// The bytes of one file's entry.
const ENTRY: usize = 12;

/// One file's entry: its path's key and its size once settled.
type Entry = ([u8; 8], u32);

pub(crate) struct Since {
    path: PathBuf,
    /// The entries, read at the first use (None before).
    entries: Mutex<Option<Vec<Entry>>>,
}

impl Since {
    pub(crate) fn new(data: &Path) -> Since {
        Since {
            path: data.join("optimize").join(NAME),
            entries: Mutex::new(None),
        }
    }

    /// The files at `places` optimized from now on (a work started): their sizes wait for the
    /// end of its first call. Writes the disk: on the blocking pool.
    pub(crate) fn mark(&self, places: &[PathBuf]) {
        // Allocated: each place's key and its size, a few.
        let sized: Vec<Entry> = places.iter().map(|p| (key(p), PENDING)).collect();
        self.set(&sized, true);
    }

    /// The files' sizes (each its place and its bytes) as they are now that their work ended a
    /// call, or that they were put back (`add`: those not known yet too, else only those
    /// optimized before). Writes the disk: on the blocking pool.
    pub(crate) fn settle(&self, sized: &[(PathBuf, u64)], add: bool) {
        // Allocated: as above.
        let sized: Vec<Entry> = sized.iter().map(|(p, b)| (key(p), size(*b))).collect();
        self.set(&sized, add);
    }

    fn set(&self, sized: &[Entry], add: bool) {
        let mut entries = self.entries.lock();
        let list = entries.get_or_insert_with(|| read(&self.path));
        let mut changed = false;
        for &(k, bytes) in sized {
            match list.iter_mut().find(|(e, _)| *e == k) {
                Some(entry) => {
                    changed |= entry.1 != bytes;
                    entry.1 = bytes;
                }
                None if add => {
                    list.push((k, bytes));
                    changed = true;
                }
                None => {}
            }
        }
        if changed {
            self.write(list);
        }
    }

    /// Of `files`, those optimized before (by their places, `place`), and the largest of them
    /// that grew by a fifth since its size settled. While a work writes there (`writing`), none
    /// grew; otherwise a size still pending (a work whose call never ended) settles now. Reads
    /// and writes the disk: on the blocking pool.
    pub(crate) fn check(
        &self,
        files: &[Found],
        writing: bool,
        place: impl Fn(&Path) -> PathBuf,
    ) -> (Vec<PathBuf>, Option<Found>) {
        // Weighed before the entries' lock: a place reads the conversations' list. Allocated: a
        // key per file, a few.
        let keys: Vec<[u8; 8]> = files.iter().map(|f| key(&place(&f.path()))).collect();
        let mut entries = self.entries.lock();
        let list = entries.get_or_insert_with(|| read(&self.path));
        // Allocated: the paths of the files optimized, a few, for the interfaces.
        let mut settled = Vec::new();
        let mut grown: Option<&Found> = None;
        let mut changed = false;
        for (f, k) in files.iter().zip(&keys) {
            let Some(entry) = list.iter_mut().find(|(e, _)| e == k) else {
                continue;
            };
            settled.push(f.path());
            if writing {
                continue;
            }
            if entry.1 == PENDING {
                entry.1 = size(f.bytes);
                changed = true;
                continue;
            }
            let base = u64::from(entry.1);
            if f.bytes >= base + base.div_ceil(5).max(1) && grown.is_none_or(|g| f.bytes > g.bytes)
            {
                grown = Some(f);
            }
        }
        if changed {
            self.write(list);
        }
        // Copied: the answer outlives the entries' lock (a path and a size).
        (settled, grown.cloned())
    }

    /// The entries written whole; a failure is said in the log, the entries stay in memory.
    fn write(&self, list: &[Entry]) {
        // Allocated: the file's bytes, once per change.
        let mut bytes = Vec::with_capacity(list.len() * ENTRY);
        for (k, size) in list {
            bytes.extend_from_slice(k);
            bytes.extend_from_slice(&size.to_le_bytes());
        }
        let done = self
            .path
            .parent()
            .map_or(Ok(()), std::fs::create_dir_all)
            .and_then(|()| crate::saver::write_atomic(&self.path, &bytes));
        if let Err(e) = done {
            tracing::warn!("optimize: the sizes since an optimization were not written: {e}");
        }
    }
}

/// A file's size as the record keeps it: one past 4 GiB as the largest it holds, never pending.
fn size(bytes: u64) -> u32 {
    u32::try_from(bytes).unwrap_or(PENDING - 1)
}

/// A place's key: the first 8 bytes of the SHA-256 of its parts, each ended by a `/` (`docs/A.md`
/// and `docs\A.md` are one), in lower case on Windows.
fn key(path: &Path) -> [u8; 8] {
    let mut hash = sha2::Sha256::new();
    for part in path.components() {
        let part = part.as_os_str().as_encoded_bytes();
        match cfg!(windows) {
            // Byte by byte: the hash buffers them, and no part is copied to lower it.
            true => part
                .iter()
                .for_each(|c| hash.update([c.to_ascii_lowercase()])),
            false => hash.update(part),
        }
        hash.update(b"/");
    }
    let digest = hash.finalize();
    let mut k = [0; 8];
    k.copy_from_slice(&digest[..8]);
    k
}

/// The entries in file `path`; none when it is missing, unreadable or of another length.
fn read(path: &Path) -> Vec<Entry> {
    let Ok(bytes) = std::fs::read(path) else {
        return Vec::new();
    };
    if bytes.len() % ENTRY != 0 {
        tracing::warn!(
            "optimize: {} is not as written, read as empty",
            path.display()
        );
        return Vec::new();
    }
    // Allocated: the entries, once per run (12 bytes each, a few).
    bytes
        .chunks_exact(ENTRY)
        .map(|c| {
            let mut k = [0; 8];
            k.copy_from_slice(&c[..8]);
            let mut size = [0; 4];
            size.copy_from_slice(&c[8..]);
            (k, u32::from_le_bytes(size))
        })
        .collect()
}
