//! The tally's files: the days of a month a year's file holds, and days appended to it once.

use std::io::{Seek, Write};
use std::path::Path;

use super::codec::{self, Day, MAGIC};
use super::days::year_path;
use super::{DayNo, month_of};

/// The days of `now`'s month that its year's file holds.
pub(super) fn month_days(dir: &Path, now: DayNo) -> Vec<Day> {
    let month = month_of(now);
    match std::fs::read(year_path(dir, now)) {
        Ok(bytes) => codec::read(&bytes)
            .days
            .into_iter()
            .filter(|d| month_of(d.day) == month)
            .collect(),
        Err(_) => Vec::new(),
    }
}

/// Appends days' blocks to their year's file (`days`: one year's, oldest first), flushed to the
/// disk: once a day, the file read once. A day the file holds already (written before a crash,
/// its `day.bin` not replaced yet) is not written twice; a torn tail a crash left is cut first.
pub(super) fn append(dir: &Path, days: &[(DayNo, Vec<u8>)]) -> std::io::Result<()> {
    let Some((first, _)) = days.first() else {
        return Ok(());
    };
    std::fs::create_dir_all(dir)?;
    let path = year_path(dir, *first);
    let (whole, held) = match std::fs::read(&path) {
        Ok(bytes) => {
            let read = codec::read(&bytes);
            if read.whole == 0 && !bytes.is_empty() {
                // Not a tally file of ours (another version, or bytes gone bad from the start):
                // kept aside whole, for a later version or a repair; a new one starts. Never
                // written over when it could not be kept.
                if !crate::saver::keep_aside(&path) {
                    return Err(std::io::Error::other(
                        "the year's file could not be kept aside",
                    ));
                }
                (0, Vec::new())
            } else {
                // The days it holds: a year's numbers at most.
                (read.whole, read.days.iter().map(|d| d.day).collect())
            }
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => (0, Vec::new()),
        Err(e) => return Err(e),
    };
    let new: Vec<&[u8]> = days
        .iter()
        .filter(|(d, _)| !held.contains(d))
        .map(|(_, b)| b.as_slice())
        .collect();
    if new.is_empty() {
        return Ok(());
    }
    // Read and write, not append: a file opened to append cannot be cut on Windows.
    let mut f = std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(&path)?;
    let len = f.metadata()?.len();
    if whole < len {
        // A torn tail (a crash while adding): cut before the next block.
        f.set_len(whole)?;
    }
    f.seek(std::io::SeekFrom::Start(whole))?;
    if whole == 0 {
        f.write_all(MAGIC)?;
    }
    for block in new {
        f.write_all(block)?;
    }
    if crate::saver::flushes() {
        f.sync_all()?;
    }
    Ok(())
}
