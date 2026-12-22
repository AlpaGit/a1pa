//! A log read from its start, read only (`read_forth`): for an export of the whole of it while
//! the engine runs. As `back`, it writes, creates, renames, locks and repairs nothing, and skips
//! what a scan skips. One frame, or one raw segment, is in memory at a time, and each record is
//! lent from it, never copied.

use std::fs::File;
use std::io;
use std::path::Path;

use super::back::segments;
use super::seg_path;
use crate::store::io::read_full_at;
use crate::store::segment::{
    HEAD, Piece, ZST_MAGIC, decompress, pieces, read_head, read_table, walk,
};

/// Gives `each` every readable record of the log in `dir`, the first one first. Answers how many
/// segments could not be read at all: their records are missing from what was given.
pub fn read_forth(dir: &Path, mut each: impl FnMut(&[u8])) -> io::Result<u64> {
    let mut unread = 0;
    for no in segments(dir)? {
        // Looked for twice: the engine may seal a segment between the two looks, which puts its
        // `.zst` in place, then removes its `.seg`.
        let read =
            sealed(dir, no, &mut each) || raw(dir, no, &mut each) || sealed(dir, no, &mut each);
        if !read {
            unread += 1;
        }
    }
    Ok(unread)
}

/// Gives a sealed segment's records; false, with none given: there is none, or its table does
/// not read.
fn sealed(dir: &Path, no: u32, each: &mut impl FnMut(&[u8])) -> bool {
    let Ok(f) = File::open(seg_path(dir, no, "zst")) else {
        return false;
    };
    let mut head = [0u8; HEAD as usize];
    if read_full_at(&f, &mut head, 0).is_err() || !read_head(&head, ZST_MAGIC).magic_ok {
        return false;
    }
    let Ok((frames, _)) = read_table(&f) else {
        return false;
    };
    for frame in &frames {
        // A damaged frame is skipped, as a scan skips it: the ids after it show the gap.
        if let Ok(plain) = decompress(&f, frame) {
            walk(&plain, frame.raw_start, |_, payload| each(payload));
        }
    }
    true
}

/// Gives a raw segment's whole records (a torn last one is none); false: it does not read.
fn raw(dir: &Path, no: u32, each: &mut impl FnMut(&[u8])) -> bool {
    let Ok(f) = File::open(seg_path(dir, no, "seg")) else {
        return false;
    };
    let Ok(meta) = f.metadata() else {
        return false;
    };
    // Allocated: the segment's body (1 MiB before the next one starts), as long as it was when
    // opened: what is appended meanwhile is for the next export.
    let mut body = vec![0u8; meta.len().saturating_sub(HEAD) as usize];
    let Ok(got) = read_full_at(&f, &mut body, HEAD) else {
        return false;
    };
    body.truncate(got);
    for piece in pieces(&body) {
        if let Piece::Record { payload, .. } = piece {
            each(payload);
        }
    }
    true
}
