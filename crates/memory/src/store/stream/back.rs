//! A log read from its end, read only (`read_back`): for an answer given with no engine running
//! (the command line's `logs`). No file is written, created, renamed, removed or locked, and
//! nothing is repaired: what a crash or damage left is skipped as a scan skips it (a torn last
//! record, a damaged span or frame), and a sealed file that does not read gives way to its raw
//! segment when one remains. The next open by the engine repairs as it always does.

use std::collections::BTreeSet;
use std::fs::{self, File};
use std::io;
use std::path::Path;

use super::seg_path;
use crate::store::io::read_full_at;
use crate::store::segment::{
    HEAD, Piece, ZST_MAGIC, decompress, pieces, read_head, read_table, walk,
};

/// Each readable record of the log in `dir`, the last first, until `each` has enough (false).
pub fn read_back(dir: &Path, mut each: impl FnMut(&[u8]) -> bool) -> io::Result<()> {
    for &no in segments(dir)?.iter().rev() {
        let records = sealed(dir, no).or_else(|| raw(dir, no)).unwrap_or_default();
        for payload in records.iter().rev() {
            if !each(payload) {
                return Ok(());
            }
        }
    }
    Ok(())
}

/// The numbers of the log's segments, sealed or raw, in order.
pub(super) fn segments(dir: &Path) -> io::Result<BTreeSet<u32>> {
    // Allocated: the segments' numbers, a few per log, once per read.
    let mut nos = BTreeSet::new();
    for entry in fs::read_dir(dir)? {
        let name = entry?.file_name();
        let name = name.to_string_lossy();
        if let Some((stem, "seg" | "zst")) = name.split_once('.')
            && let Ok(no) = stem.parse::<u32>()
        {
            nos.insert(no);
        }
    }
    Ok(nos)
}

/// A sealed segment's records, in order; None: there is none, or it does not read.
fn sealed(dir: &Path, no: u32) -> Option<Vec<Vec<u8>>> {
    let f = File::open(seg_path(dir, no, "zst")).ok()?;
    let mut head = [0u8; HEAD as usize];
    read_full_at(&f, &mut head, 0).ok()?;
    if !read_head(&head, ZST_MAGIC).magic_ok {
        return None;
    }
    let (frames, _) = read_table(&f).ok()?;
    // Allocated: one segment's records at a time (1 MiB of raw records at most), copied out of
    // their frames, which go once read.
    let mut out = Vec::new();
    for frame in &frames {
        // A damaged frame is skipped, as a scan skips it.
        if let Ok(plain) = decompress(&f, frame) {
            walk(&plain, frame.raw_start, |_, payload| {
                out.push(payload.to_vec())
            });
        }
    }
    Some(out)
}

/// A raw segment's whole records, in order (a torn last one is none).
fn raw(dir: &Path, no: u32) -> Option<Vec<Vec<u8>>> {
    let f = File::open(seg_path(dir, no, "seg")).ok()?;
    let len = f.metadata().ok()?.len();
    // Allocated: the segment's body, read once (1 MiB at most before the next one starts).
    let mut body = vec![0u8; len.saturating_sub(HEAD) as usize];
    let got = read_full_at(&f, &mut body, HEAD).ok()?;
    body.truncate(got);
    let records = pieces(&body)
        .into_iter()
        .filter_map(|p| match p {
            // Copied: the records outlive the body they were read from.
            Piece::Record { payload, .. } => Some(payload.to_vec()),
            Piece::Damaged { .. } => None,
        })
        .collect();
    Some(records)
}
