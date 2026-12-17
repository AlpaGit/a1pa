//! A branch reads the pages before its cut in its parent's journal (docs/MEMORY.md §8,
//! docs/STORAGE.md §3.7): its own folder holds the messages written after the cut, and `base`,
//! the cut itself. Nothing of the parent is copied.

use std::io::{self, Read, Write};
use std::path::Path;
use std::sync::Arc;

use super::{Base, Memory};
use crate::store::StoreError;

/// The file of a branch's folder that says where its own pages begin: the cut, 8 bytes, little
/// endian. Its presence says the branch reads its past in its parent's journal.
pub const BASE: &str = "base";

impl Memory {
    /// A branch of this journal cut before page `k`, in `dir`: the pages before the cut stay
    /// this journal's, read here, and the branch writes its own after them. A cut inside a
    /// message rolls back to the start of that message. `dir` holds no journal yet.
    pub fn fork(&self, k: u64, dir: &Path) -> Result<Memory, StoreError> {
        let mut k = k.min(self.count());
        while k > 0 {
            match self.try_message(k - 1) {
                Ok(Some(r)) if r.more => k -= 1,
                Ok(Some(_)) => break,
                Ok(None) => return Err(missing(k - 1)),
                // A damaged page keeps its id: the branch reads it here as the parent does.
                Err(e) if e.kind() == io::ErrorKind::InvalidData => break,
                Err(e) => return Err(e.into()),
            }
        }
        if dir.join("main").exists() {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                "branch journal already populated",
            )
            .into());
        }
        write_base(dir, k)?;
        Self::open_on(dir, self)
    }

    /// The branch journal in `dir`, its past read in `parent`'s (`fork` made it).
    pub fn open_on(dir: &Path, parent: &Memory) -> Result<Memory, StoreError> {
        let Some(cut) = base_of(dir)? else {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "this folder holds no branch of another journal",
            )
            .into());
        };
        // A parent that kept less than the cut (its tail lost to a machine that stopped before
        // the branch's cut was durable): its missing pages read as lost, said here.
        if cut > parent.count() {
            tracing::warn!(
                "{}: the branch's cut {cut} is past its parent's {} pages",
                dir.display(),
                parent.count()
            );
        }
        let mut mem = Self::open_own(dir)?;
        mem.base = Some(Arc::new(Base {
            // Shared: the parent's journal, read by its branches as by itself.
            parent: parent.clone(),
            cut,
        }));
        Ok(mem)
    }
}

/// The cut of the branch journal in `dir`; None: a journal of its own (a conversation, or a
/// branch made before branches read their parent's, which holds a copy of its past).
pub fn base_of(dir: &Path) -> io::Result<Option<u64>> {
    let mut file = match std::fs::File::open(dir.join(BASE)) {
        Ok(f) => f,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e),
    };
    let mut bytes = [0u8; 8];
    file.read_exact(&mut bytes).map_err(|e| {
        io::Error::new(
            io::ErrorKind::InvalidData,
            format!("the branch's cut is unreadable: {e}"),
        )
    })?;
    Ok(Some(u64::from_le_bytes(bytes)))
}

/// Writes the cut whole before any page of the branch: written beside, made durable, then
/// renamed, so a crash leaves either no `base` or the whole one.
fn write_base(dir: &Path, cut: u64) -> io::Result<()> {
    std::fs::create_dir_all(dir)?;
    let beside = dir.join("base.new");
    {
        let mut f = std::fs::File::create(&beside)?;
        f.write_all(&cut.to_le_bytes())?;
        f.sync_all()?;
    }
    std::fs::rename(&beside, dir.join(BASE))?;
    crate::store::sync_dir(dir)
}

fn missing(i: u64) -> StoreError {
    io::Error::new(
        io::ErrorKind::InvalidData,
        format!("message {i} is missing"),
    )
    .into()
}
