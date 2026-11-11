//! A dense index from a slot to a record's logical offset (docs/STORAGE.md §3.4).
//!
//! 5 bytes per entry (offsets up to 1 TiB per log), storing `offset + 1` so that 0 means
//! "nothing there". Derived data: rebuilt from the logs whenever missing or inconsistent.

use std::fs::{File, OpenOptions};
use std::io;
use std::path::Path;
use std::sync::Arc;

use super::flush::flusher;
use super::io::{read_full_at, write_all_at};

pub const ENTRY: u64 = 5;
const MAX: u64 = (1 << 40) - 2;

pub struct Index {
    file: File,
    /// Flushes go through their own handle, never the one written with.
    sync: Arc<File>,
}

fn entry(off: u64) -> io::Result<[u8; 5]> {
    if off > MAX {
        return Err(io::Error::other("log past 1 TiB"));
    }
    let b = (off + 1).to_le_bytes();
    Ok([b[0], b[1], b[2], b[3], b[4]])
}

impl Index {
    /// Opens it; `fresh`: empty it first (a rebuild).
    pub fn open(path: &Path, fresh: bool) -> io::Result<Index> {
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(fresh)
            .open(path)?;
        let sync = Arc::new(OpenOptions::new().write(true).open(path)?);
        Ok(Index { file, sync })
    }

    pub fn get(&self, slot: u64) -> io::Result<Option<u64>> {
        let Some(at) = slot.checked_mul(ENTRY) else {
            return Ok(None);
        };
        let mut b = [0u8; 8];
        let got = read_full_at(&self.file, &mut b[..ENTRY as usize], at)?;
        if got < ENTRY as usize {
            return Ok(None);
        }
        Ok(u64::from_le_bytes(b).checked_sub(1))
    }

    pub fn set(&self, slot: u64, off: u64) -> io::Result<()> {
        self.set_run(slot, &[off])
    }

    /// Entries for consecutive slots from `first`, in one write.
    pub fn set_run(&self, first: u64, offs: &[u64]) -> io::Result<()> {
        if offs.is_empty() {
            return Ok(());
        }
        let mut buf = Vec::with_capacity(offs.len() * ENTRY as usize);
        for &off in offs {
            buf.extend_from_slice(&entry(off)?);
        }
        let at = first
            .checked_mul(ENTRY)
            .ok_or_else(|| io::Error::other("slot out of range"))?;
        write_all_at(&self.file, &buf, at)?;
        flusher().mark(&self.sync);
        Ok(())
    }

    /// Entries it can hold now (its length).
    pub fn entries(&self) -> io::Result<u64> {
        Ok(self.file.metadata()?.len() / ENTRY)
    }

    pub fn disk_bytes(&self) -> io::Result<u64> {
        Ok(self.file.metadata()?.len())
    }
}
