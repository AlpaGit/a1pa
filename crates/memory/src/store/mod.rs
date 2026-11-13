//! A conversation on disk (docs/STORAGE.md): two logs (messages, nodes), their indexes, the
//! views' state, a lock. Opening repairs what a crash or damage left; it never refuses, but for a
//! live owner's lock.

pub mod agents;
mod flush;
mod index;
mod io;
pub mod record;
mod seal;
mod segment;
mod stream;
mod view;

use std::fs::{self, File, OpenOptions};
use std::path::{Path, PathBuf};

use alpaa_core::Part;

pub use flush::{BATCH, flusher, tests_without_disk_flush};
pub use record::{ImageId, MsgRecord, NodeRecord};
pub use seal::seal_file;
pub use segment::{FRAME, LEVEL};
pub use stream::{FDS, Repairs, SEGMENT};
pub use view::{KeptView, Saved};

use index::Index;
use record::Key;
use stream::Stream;

#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error("another a1pa process has this conversation open")]
    Locked,
    #[error("the memory runs on a tokio runtime, and none is running here")]
    NoRuntime,
    #[error("this conversation is closed")]
    Closed,
    #[error(transparent)]
    Io(#[from] std::io::Error),
}

/// Which log.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Log {
    Main,
    Tree,
}

/// What opening found and fixed.
#[derive(Debug, Default, Clone)]
pub struct Opening {
    pub main: Repairs,
    pub tree: Repairs,
    /// The indexes were rebuilt from the logs (missing, damaged or behind).
    pub reindexed: bool,
    /// `view.bin` was missing or damaged.
    pub no_view: bool,
}

/// Bytes on disk, by part (docs/STORAGE.md §6).
#[derive(Debug, Default, Clone, Copy)]
pub struct DiskBytes {
    pub main_raw: u64,
    pub main_sealed: u64,
    pub tree_raw: u64,
    pub tree_sealed: u64,
    pub main_index: u64,
    pub tree_index: u64,
    pub view: u64,
}

impl DiskBytes {
    pub fn total(&self) -> u64 {
        self.main_raw
            + self.main_sealed
            + self.tree_raw
            + self.tree_sealed
            + self.main_index
            + self.tree_index
            + self.view
    }
}

/// The open files; dropped at close, which frees the conversation for another owner at once.
struct Live {
    lock: File,
    main: Stream,
    tree: Stream,
    main_idx: Index,
    tree_idx: Index,
}

pub struct Store {
    dir: PathBuf,
    live: Option<Live>,
    /// Message records logged (every page, `more` ones too): the last id plus one.
    logged: u64,
    /// The last node record's offset, and the tree index's entries at least.
    tree_last: Option<u64>,
    tree_slots: u64,
    /// An index write failed: the next open rebuilds them.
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
            // A base record, a node's, or a message given already.
            _ => true,
        }
    })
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
        Store::open_held(dir, lock)
    }

    /// `open` with the folder's lock already held (`into_lock`), or taken here.
    pub(crate) fn open_holding(
        dir: &Path,
        held: Option<File>,
    ) -> Result<(Store, Option<Saved>, Opening), StoreError> {
        match held {
            Some(lock) => Store::open_held(dir, lock),
            None => Store::open(dir),
        }
    }

    fn open_held(dir: &Path, lock: File) -> Result<(Store, Option<Saved>, Opening), StoreError> {
        let (main, main_rep) = Stream::open(&dir.join("main"))?;
        let (tree, tree_rep) = Stream::open(&dir.join("tree"))?;
        let saved = Saved::read(dir);
        let mut opening = Opening {
            main: main_rep,
            tree: tree_rep,
            no_view: saved.is_none(),
            ..Default::default()
        };

        let main_path = dir.join("main.idx");
        let tree_path = dir.join("tree.idx");
        let moved = opening.main.moved || opening.tree.moved;
        let resume = saved.as_ref().filter(|s| {
            !moved
                && main_path.exists()
                && tree_path.exists()
                && s.main_end <= main.end()
                && s.tree_end <= tree.end()
        });
        let mut store = Store {
            dir: dir.to_path_buf(),
            live: Some(Live {
                lock,
                main,
                tree,
                main_idx: Index::open(&main_path, resume.is_none())?,
                tree_idx: Index::open(&tree_path, resume.is_none())?,
            }),
            logged: 0,
            tree_last: None,
            tree_slots: 0,
            stale: false,
        };
        let resumed = match resume {
            Some(s) if store.indexes_hold(s) => {
                store.logged = s.main_count;
                store.tree_last = s.tree_last.checked_sub(1);
                store.tree_slots = s.tree_slots;
                store.index_from(s.main_end, s.tree_end)?;
                true
            }
            _ => false,
        };
        if !resumed {
            if let Some(live) = store.live.as_mut() {
                live.main_idx = Index::open(&main_path, true)?;
                live.tree_idx = Index::open(&tree_path, true)?;
            }
            (store.logged, store.tree_last, store.tree_slots) = (0, None, 0);
            store.index_from(0, 0)?;
            opening.reindexed = saved.is_some();
        }
        Ok((store, saved, opening))
    }

    fn live(&self) -> std::io::Result<&Live> {
        self.live.as_ref().ok_or_else(closed)
    }

    fn live_mut(&mut self) -> std::io::Result<&mut Live> {
        self.live.as_mut().ok_or_else(closed)
    }

    /// Whether both indexes still say what the saved state claims: long enough, and pointing at
    /// the last message and the last node.
    fn indexes_hold(&self, s: &Saved) -> bool {
        let Some(live) = &self.live else { return false };
        let long = |idx: &Index, n: u64| idx.entries().is_ok_and(|e| e >= n);
        if !long(&live.main_idx, s.main_count) || !long(&live.tree_idx, s.tree_slots) {
            return false;
        }
        if let Some(last) = s.main_count.checked_sub(1) {
            let Ok(Some(off)) = live.main_idx.get(last) else {
                return false;
            };
            // A damaged record says nothing about the index; a readable one must be that message.
            if let Ok(p) = live.main.read(off)
                && record::key(&p) != Some(Key::Msg(last))
            {
                return false;
            }
        }
        if let Some(off) = s.tree_last.checked_sub(1) {
            // A damaged record (None) says nothing about the index.
            match live.tree.read(off).ok().and_then(|p| record::key(&p)) {
                Some(Key::Node(part))
                    if live.tree_idx.get(part.slot()).ok().flatten() == Some(off) => {}
                Some(_) => return false,
                None => {}
            }
        }
        true
    }

    /// Indexes the records past these logical ends, by the ids they carry.
    fn index_from(&mut self, main_end: u64, tree_end: u64) -> std::io::Result<()> {
        let live = self.live.as_ref().ok_or_else(closed)?;
        let mut msgs = Vec::new();
        let lost = live.main.scan(main_end, |off, payload| {
            if let Some(Key::Msg(i)) = record::key(payload) {
                msgs.push((i, off));
            }
        })?;
        let mut nodes = Vec::new();
        let lost_nodes = live.tree.scan(tree_end, |off, payload| {
            if let Some(Key::Node(p)) = record::key(payload) {
                nodes.push((p.slot(), off));
            }
        })?;
        if lost + lost_nodes > 0 {
            tracing::warn!(
                "{}: {lost} damaged spans in the messages, {lost_nodes} in the tree, skipped",
                self.dir.display()
            );
        }
        // Consecutive ids (the usual case) go in one write.
        let mut k = 0;
        while k < msgs.len() {
            let mut j = k + 1;
            while j < msgs.len() && msgs[j].0 == msgs[j - 1].0 + 1 {
                j += 1;
            }
            let offs: Vec<u64> = msgs[k..j].iter().map(|m| m.1).collect();
            live.main_idx.set_run(msgs[k].0, &offs)?;
            k = j;
        }
        for &(slot, off) in &nodes {
            live.tree_idx.set(slot, off)?;
        }
        if let Some(&(i, _)) = msgs.iter().max_by_key(|m| m.0) {
            self.logged = self.logged.max(i + 1);
        }
        if let Some(&(slot, off)) = nodes.last() {
            self.tree_last = Some(off);
            self.tree_slots = self
                .tree_slots
                .max(nodes.iter().map(|n| n.0).max().unwrap_or(slot) + 1);
        }
        Ok(())
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// Message records logged, every page included.
    pub fn logged(&self) -> u64 {
        self.logged
    }

    /// Logs records as the next messages. Nothing is logged if it fails.
    pub fn append_messages(&mut self, recs: &[MsgRecord]) -> std::io::Result<()> {
        let first = self.logged;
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

    /// Logs nodes. Nothing is logged if it fails.
    pub fn append_nodes(&mut self, nodes: &[NodeRecord]) -> std::io::Result<()> {
        let payloads: Vec<Vec<u8>> = nodes.iter().map(NodeRecord::encode).collect();
        let live = self.live_mut()?;
        let offs = live.tree.append(&payloads)?;
        let mut failed = false;
        for (n, &off) in nodes.iter().zip(&offs) {
            failed |= live
                .tree_idx
                .set(Part::new(n.l, n.i).slot(), off)
                .inspect_err(|e| tracing::error!("writing the tree index: {e}"))
                .is_err();
        }
        self.stale |= failed;
        if let Some(&off) = offs.last() {
            self.tree_last = Some(off);
        }
        let top = nodes
            .iter()
            .map(|n| Part::new(n.l, n.i).slot() + 1)
            .max()
            .unwrap_or(0);
        self.tree_slots = self.tree_slots.max(top);
        Ok(())
    }

    /// Node `part`'s text; None: not built; `InvalidData` if its record is damaged.
    pub fn node(&self, part: Part) -> std::io::Result<Option<String>> {
        let live = self.live()?;
        let Some(off) = live.tree_idx.get(part.slot())? else {
            return Ok(None);
        };
        let payload = live.tree.read(off)?;
        let rec = NodeRecord::decode(&payload).map_err(damaged)?;
        if rec.l != part.l || rec.i != part.i {
            return Err(damaged("the tree index points at another node"));
        }
        Ok(Some(rec.text))
    }

    /// Saves the views and the conversation's state, with how far the indexes go.
    pub fn save(&self, view: KeptView, seen: KeptView, state: Vec<u8>) -> std::io::Result<()> {
        let live = self.live()?;
        let saved = if self.stale {
            // An index write failed: the next open rebuilds both from the start.
            Saved {
                view,
                seen,
                state,
                ..Default::default()
            }
        } else {
            Saved {
                view,
                seen,
                main_end: live.main.end(),
                main_count: self.logged,
                tree_end: live.tree.end(),
                tree_last: self.tree_last.map_or(0, |o| o + 1),
                tree_slots: self.tree_slots,
                state,
            }
        };
        saved.write(&self.dir)
    }

    /// Raw segments waiting to be sealed (maintenance; docs/STORAGE.md §5).
    pub fn unsealed(&self) -> Vec<(Log, PathBuf)> {
        let Some(live) = &self.live else {
            return Vec::new();
        };
        let mut out: Vec<(Log, PathBuf)> = live
            .main
            .unsealed()
            .into_iter()
            .map(|p| (Log::Main, p))
            .collect();
        out.extend(live.tree.unsealed().into_iter().map(|p| (Log::Tree, p)));
        out
    }

    /// Closes the active segments that hold at least `bytes`, so that they can be sealed.
    pub fn roll(&mut self, bytes: u64) -> std::io::Result<()> {
        let live = self.live_mut()?;
        live.main.roll_if_at_least(bytes)?;
        live.tree.roll_if_at_least(bytes)?;
        Ok(())
    }

    /// Puts a sealed segment (`seal_file`'s output) in place of its raw one.
    pub fn install_sealed(&mut self, log: Log, sealed: &Path) -> std::io::Result<bool> {
        let live = self.live_mut()?;
        match log {
            Log::Main => live.main.install_sealed(sealed),
            Log::Tree => live.tree.install_sealed(sealed),
        }
    }

    pub fn disk_bytes(&self) -> std::io::Result<DiskBytes> {
        let live = self.live()?;
        let (main_raw, main_sealed) = live.main.disk_bytes()?;
        let (tree_raw, tree_sealed) = live.tree.disk_bytes()?;
        Ok(DiskBytes {
            main_raw,
            main_sealed,
            tree_raw,
            tree_sealed,
            main_index: live.main_idx.disk_bytes()?,
            tree_index: live.tree_idx.disk_bytes()?,
            view: fs::metadata(self.dir.join("view.bin"))
                .map(|m| m.len())
                .unwrap_or(0),
        })
    }

    /// Files open for reads (tests of the `FDS` bound): both logs'.
    pub fn open_files(&self) -> usize {
        self.live
            .as_ref()
            .map_or(0, |l| l.main.open_files() + l.tree.open_files())
    }

    /// Seals every full segment now (blocking: maintenance or tests).
    pub fn seal_all(&mut self) -> std::io::Result<()> {
        for (log, raw) in self.unsealed() {
            let sealed = seal_file(&raw)?;
            self.install_sealed(log, &sealed)?;
        }
        Ok(())
    }

    /// Lets the conversation go: its files closed and its lock freed. Every later call fails.
    pub fn close(&mut self) {
        self.live = None;
    }

    /// Lets the conversation's files go but keeps its lock, for `open_holding`: a lock let go
    /// then taken again can be refused to its own process, since a child process started
    /// meanwhile holds the lock's descriptor until it runs its program (`flock`, on Linux).
    pub(crate) fn into_lock(mut self) -> Result<File, StoreError> {
        self.live.take().map(|l| l.lock).ok_or(StoreError::Closed)
    }
}
