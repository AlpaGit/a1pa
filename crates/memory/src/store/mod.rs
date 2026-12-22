//! The message journal, its derived index and the lock held by the writer (docs/STORAGE.md).

pub mod agents;
mod checkpoint;
mod flush;
mod index;
mod io;
pub mod record;
mod seal;
mod segment;
mod stream;

use std::fs::{self, File, OpenOptions};
use std::path::{Path, PathBuf};

pub use checkpoint::Saved;
pub use flush::{BATCH, flusher, tests_without_disk_flush};
pub(crate) use io::sync_dir;
pub use record::{ImageId, MsgRecord};
pub use seal::seal_file;
pub use segment::{FRAME, LEVEL};
pub use stream::{FDS, Repairs, SEGMENT};

use index::Index;
use record::Key;
use stream::Stream;

#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error("another a1pa process has this conversation open")]
    Locked,
    #[error("this conversation is closed")]
    Closed,
    #[error(transparent)]
    Io(#[from] std::io::Error),
}

/// What opening found and fixed.
#[derive(Debug, Default)]
pub struct Opening {
    pub main: Repairs,
    /// The index needed rebuilding despite an existing checkpoint.
    pub reindexed: bool,
}

/// Bytes on disk, by part (docs/STORAGE.md §6).
#[derive(Debug, Default, Clone, Copy)]
pub struct DiskBytes {
    pub main_raw: u64,
    pub main_sealed: u64,
    pub main_index: u64,
    pub checkpoint: u64,
}

impl DiskBytes {
    pub fn total(&self) -> u64 {
        self.main_raw + self.main_sealed + self.main_index + self.checkpoint
    }
}

/// The open files; dropped at close, which frees the conversation for another owner at once.
struct Live {
    main: Stream,
    main_idx: Index,
    // Drop the lock last, after closing the journal and index.
    _lock: File,
}

pub struct Store {
    dir: PathBuf,
    live: Option<Live>,
    /// Message records logged (every page, `more` ones too): the last id plus one.
    logged: u64,
    /// Index write failed. The next open rebuilds it.
    stale: bool,
}

fn closed() -> std::io::Error {
    std::io::Error::new(
        std::io::ErrorKind::NotConnected,
        "the conversation is closed",
    )
}

fn damaged(e: impl std::fmt::Display) -> std::io::Error {
    std::io::Error::new(std::io::ErrorKind::InvalidData, e.to_string())
}

/// The messages logged in the conversation folder `dir`, the last first, read only (no lock, no
/// repair, nothing written: `stream::read_back`), until `each` has enough (false). A message
/// logged again later (its record written twice) is given once, by its last record, as the index
/// keeps it.
pub fn messages_back(
    dir: &Path,
    mut each: impl FnMut(u64, MsgRecord) -> bool,
) -> std::io::Result<()> {
    // Allocated: the ids given, as many as `each` takes.
    let mut given = std::collections::HashSet::new();
    stream::read_back(&dir.join("main"), |payload| {
        match MsgRecord::decode(payload) {
            Ok((i, rec)) if given.insert(i) => each(i, rec),
            // A base record or a message given already.
            _ => true,
        }
    })
}

/// The messages logged in the conversation folder `dir`, the first first, read only as
/// `messages_back` (no lock, no repair, nothing written), each with its id. A message whose
/// record does not read is skipped: the ids show the gap. One logged twice is given twice.
/// Answers how many segments could not be read at all.
pub fn messages_forth(dir: &Path, mut each: impl FnMut(u64, MsgRecord)) -> std::io::Result<u64> {
    stream::read_forth(&dir.join("main"), |payload| {
        // A base record decodes as none.
        if let Ok((i, rec)) = MsgRecord::decode(payload) {
            each(i, rec);
        }
    })
}

/// How many messages (pages) the journal in `dir` holds: the id after its last one, read only from
/// its last segment. The index alone would not say it: a process that stopped between a message
/// and its entry leaves it short until the next open. It counts all the same where the last
/// messages are damaged. None: no journal there yet, or none that reads.
pub fn count_in(dir: &Path) -> Option<u64> {
    let indexed = fs::metadata(dir.join("main.idx"))
        .ok()
        .map(|m| m.len() / index::ENTRY);
    let mut logged = None;
    // One that does not read leaves the index to answer.
    let _ = messages_back(dir, |i, _| {
        logged = Some(i.saturating_add(1));
        false
    });
    indexed.max(logged)
}

impl Store {
    /// Opens a conversation's folder, creating it if needed.
    pub fn open(dir: &Path) -> Result<(Store, Option<Saved>, Opening), StoreError> {
        fs::create_dir_all(dir)?;
        let lock = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(dir.join("lock"))?;
        // The OS drops the lock with its process: a crashed owner never leaves it held.
        match lock.try_lock() {
            Ok(()) => {}
            Err(std::fs::TryLockError::WouldBlock) => return Err(StoreError::Locked),
            Err(std::fs::TryLockError::Error(e)) => return Err(e.into()),
        }
        // Resolve each path once per open. The live store owns its directory for future saves.
        let (main, repairs) = Stream::open(&dir.join("main"))?;
        let saved = Saved::read(dir);
        let path = dir.join("main.idx");
        let resume = saved
            .as_ref()
            .filter(|s| !repairs.moved && path.exists() && s.main_end <= main.end());
        let mut main_idx = Index::open(&path, resume.is_none())?;
        let valid = resume.filter(|s| index_holds(&main, &main_idx, s));
        if resume.is_some() && valid.is_none() {
            main_idx = Index::open(&path, true)?;
        }
        let opening = Opening {
            main: repairs,
            reindexed: saved.is_some() && valid.is_none(),
        };
        let mut store = Store {
            dir: dir.to_path_buf(),
            live: Some(Live {
                main,
                main_idx,
                _lock: lock,
            }),
            logged: valid.map_or(0, |s| s.main_count),
            stale: false,
        };
        store.index_from(valid.map_or(0, |s| s.main_end))?;
        Ok((store, saved, opening))
    }

    fn live(&self) -> std::io::Result<&Live> {
        self.live.as_ref().ok_or_else(closed)
    }

    fn live_mut(&mut self) -> std::io::Result<&mut Live> {
        self.live.as_mut().ok_or_else(closed)
    }

    /// Rebuild the suffix in bounded runs, including gaps after damaged records.
    fn index_from(&mut self, start: u64) -> std::io::Result<()> {
        let live = self.live.as_ref().ok_or_else(closed)?;
        // Reuse a single batch of offsets across the scan. Empty on an up-to-date index.
        let mut offsets = Vec::new();
        let mut first = 0u64;
        let mut result = Ok(());
        let lost = live.main.scan(start, |off, payload| {
            let Some(Key::Msg(i)) = record::key(payload) else {
                return;
            };
            if result.is_err() {
                return;
            }
            if offsets.len() == 4096 || first.checked_add(offsets.len() as u64) != Some(i) {
                result = live.main_idx.set_run(first, &offsets);
                offsets.clear();
            }
            if offsets.is_empty() {
                first = i;
            }
            offsets.push(off);
            self.logged = self.logged.max(i.saturating_add(1));
        })?;
        result?;
        if lost > 0 {
            tracing::warn!(
                "{}: {lost} damaged spans in the journal, skipped",
                self.dir.display()
            );
        }
        live.main_idx.set_run(first, &offsets)
    }

    /// Message records logged, every page included.
    pub fn logged(&self) -> u64 {
        self.logged
    }

    /// Logs records as the next messages. Nothing is logged if it fails.
    pub fn append_messages(&mut self, recs: &[MsgRecord]) -> std::io::Result<()> {
        let first = self.logged;
        // Encode each record once for the stream's single batched append.
        let payloads: Vec<Vec<u8>> = recs.iter().zip(first..).map(|(r, i)| r.encode(i)).collect();
        let live = self.live_mut()?;
        let offs = live.main.append(&payloads)?;
        if let Err(e) = live.main_idx.set_run(first, &offs) {
            // Logged all the same: the index is derived, the next open rebuilds it.
            tracing::error!("writing the message index: {e}");
            self.stale = true;
        }
        self.logged += recs.len() as u64;
        Ok(())
    }

    /// Message `i`; None past the last one; `InvalidData` if it is lost or damaged on disk.
    pub fn message(&self, i: u64) -> std::io::Result<Option<MsgRecord>> {
        if i >= self.logged {
            return Ok(None);
        }
        let live = self.live()?;
        let Some(off) = live.main_idx.get(i)? else {
            return Err(damaged(format!("message {i} is lost")));
        };
        let payload = live.main.read(off)?;
        let (id, rec) = MsgRecord::decode(&payload).map_err(damaged)?;
        if id != i {
            return Err(damaged(format!(
                "the index points at message {id}, not {i}"
            )));
        }
        Ok(Some(rec))
    }

    /// Persist the position already indexed. An index error forces a full scan on reopen.
    pub fn save(&self, state: &[u8]) -> std::io::Result<()> {
        let live = self.live()?;
        let (end, count) = if self.stale {
            (0, 0)
        } else {
            (live.main.end(), self.logged)
        };
        checkpoint::write(&self.dir, end, count, state)
    }

    /// Raw segments waiting to be sealed (maintenance, docs/STORAGE.md §5).
    pub fn unsealed(&self) -> Vec<PathBuf> {
        self.live
            .as_ref()
            .map_or_else(Vec::new, |live| live.main.unsealed())
    }

    pub fn roll(&mut self, bytes: u64) -> std::io::Result<()> {
        self.live_mut()?.main.roll_if_at_least(bytes)?;
        Ok(())
    }

    pub fn install_sealed(&mut self, sealed: &Path) -> std::io::Result<bool> {
        self.live_mut()?.main.install_sealed(sealed)
    }

    pub fn disk_bytes(&self) -> std::io::Result<DiskBytes> {
        let live = self.live()?;
        let (main_raw, main_sealed) = live.main.disk_bytes()?;
        // This path is needed only for a disk report.
        let checkpoint = match fs::metadata(self.dir.join(checkpoint::NAME)) {
            Ok(m) => m.len(),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => 0,
            Err(e) => return Err(e),
        };
        Ok(DiskBytes {
            main_raw,
            main_sealed,
            main_index: live.main_idx.disk_bytes()?,
            checkpoint,
        })
    }

    /// Seals every full segment now (blocking: maintenance or tests).
    pub fn seal_all(&mut self) -> std::io::Result<()> {
        for raw in self.unsealed() {
            let sealed = seal_file(&raw)?;
            self.install_sealed(&sealed)?;
        }
        Ok(())
    }

    /// Lets the conversation go: its files closed and its lock freed. Every later call fails.
    pub fn close(&mut self) {
        self.live = None;
    }
}

/// A stale or incomplete index must never cause us to skip a readable part of the journal.
fn index_holds(main: &Stream, idx: &Index, saved: &Saved) -> bool {
    let Some(last) = saved.main_count.checked_sub(1) else {
        return saved.main_end == 0;
    };
    if !idx
        .entries()
        .is_ok_and(|entries| entries >= saved.main_count)
    {
        return false;
    }
    let Ok(Some(off)) = idx.get(last) else {
        return false;
    };
    if off >= saved.main_end {
        return false;
    }
    match main.read(off) {
        Ok(payload) => record::key(&payload) == Some(Key::Msg(last)),
        // A damaged final frame cannot invalidate the saved page count. Recounting only
        // readable records would reuse old message ids on the very next append.
        Err(e) => e.kind() == std::io::ErrorKind::InvalidData,
    }
}
