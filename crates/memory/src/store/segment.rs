//! One segment file (docs/STORAGE.md §3.1): its header, the check of its raw records, and the
//! reads of a sealed one's zstd frames (sealing itself: `seal.rs`).
//!
//! Every segment starts with 8 bytes (magic, format version) and a base record: the logical
//! offset where the segment starts, checksummed. A lost or damaged segment therefore never shifts
//! the others. Raw records carry a crc32c; in sealed frames the zstd frame checksum covers them,
//! so they are stored without.

use std::fs::{File, OpenOptions};
use std::io;
use std::path::Path;

use super::io::{read_full_at, write_all_at};
use super::record::{
    Key, TAG_JUNK, base_payload, frame, framed_len, get_varint, key, plausible, raw_len, unframe,
    unframe_plain,
};

pub const RAW_MAGIC: &[u8; 4] = b"ALPS";
pub const ZST_MAGIC: &[u8; 4] = b"ALPZ";
pub const END_MAGIC: &[u8; 8] = b"ALPZEND\0";
const VERSION: u8 = 0;
/// Magic and version, then the 14-byte framed base record.
pub const HEAD: u64 = 22;
pub const ENTRY: usize = 24;
const TRAILER: usize = 24;
/// The zstd frame magic number, little-endian.
pub const ZSTD_FRAME: [u8; 4] = [0x28, 0xb5, 0x2f, 0xfd];

/// Raw bytes per zstd frame: a random read decompresses one.
pub const FRAME: usize = 64 << 10;
/// zstd level for sealing. Measured on a real 232 MB chat: level 9 keeps 22.2 % of the JSONL in
/// 2.2 s, level 19 keeps 21.4 % in 51 s.
pub const LEVEL: i32 = 9;
/// The most bytes one frame decompresses to: frames hold `FRAME` bytes, or one bigger record.
pub const MAX_FRAME: u64 = 64 << 20;

pub fn bad(msg: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, msg.to_string())
}

/// A segment's first `HEAD` bytes.
pub fn header(magic: &[u8; 4], base: u64) -> Vec<u8> {
    let mut h = Vec::with_capacity(HEAD as usize);
    h.extend_from_slice(magic);
    h.extend_from_slice(&[VERSION, 0, 0, 0]);
    frame(&base_payload(base), &mut h);
    h
}

/// A header as read back.
#[derive(Clone, Copy, Debug)]
pub struct Head {
    pub magic_ok: bool,
    /// None: its base record is damaged.
    pub base: Option<u64>,
}

pub fn read_head(bytes: &[u8], magic: &[u8; 4]) -> Head {
    let magic_ok = bytes.len() >= 8 && &bytes[..4] == magic && bytes[4] == VERSION;
    let base = bytes
        .get(8..HEAD as usize)
        .and_then(|b| unframe(b).ok())
        .and_then(|(p, _)| match key(p) {
            Some(Key::Base(base)) => Some(base),
            _ => None,
        });
    Head { magic_ok, base }
}

/// Rewrites a damaged header in place: the rest of the file is untouched.
pub fn repair_head(path: &Path, magic: &[u8; 4], base: u64) -> io::Result<()> {
    let f = OpenOptions::new().write(true).open(path)?;
    write_all_at(&f, &header(magic, base), 0)?;
    f.sync_data()
}

/// What a raw body holds: whole records, and spans found damaged.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Piece<'a> {
    Record { at: usize, payload: &'a [u8] },
    Damaged { at: usize, len: usize },
}

/// Whether a whole record of ours starts at `at`.
fn whole_at(body: &[u8], at: usize) -> bool {
    let Some(rest) = body.get(at..) else {
        return false;
    };
    let Some(end) = framed_len(rest) else {
        return false;
    };
    // Cheap test first: most random positions fail on the tag, before any checksum.
    let Ok((_, n)) = get_varint(rest) else {
        return false;
    };
    if !matches!(rest.get(n + 4), Some(&tag) if plausible(&[tag])) {
        return false;
    }
    matches!(unframe(&rest[..end]), Ok((p, _)) if plausible(p))
}

/// A raw body's pieces, in order. After a damaged record the scan goes on at the next whole one:
/// where its length says it ends, else the first position a whole record starts at.
pub fn pieces(body: &[u8]) -> Vec<Piece<'_>> {
    let mut out = Vec::new();
    let mut at = 0usize;
    while at < body.len() {
        match unframe(&body[at..]) {
            Ok((payload, n)) if plausible(payload) => {
                out.push(Piece::Record { at, payload });
                at += n;
            }
            _ => {
                let declared = framed_len(&body[at..]).map(|n| at + n);
                let next = match declared {
                    Some(d) if d == body.len() || whole_at(body, d) => d,
                    _ => (at + 1..body.len())
                        .find(|&q| whole_at(body, q))
                        .unwrap_or(body.len()),
                };
                out.push(Piece::Damaged { at, len: next - at });
                at = next;
            }
        }
    }
    out
}

/// One frame of a sealed segment, by its raw layout and its place in the file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FrameEntry {
    /// Its first raw byte, from the segment's logical start.
    pub raw_start: u64,
    pub raw_len: u32,
    pub file_off: u64,
    pub file_len: u32,
}

/// A sealed file's frame table and raw length, verified.
pub fn read_table(file: &File) -> io::Result<(Vec<FrameEntry>, u64)> {
    let size = file.metadata()?.len();
    if size < HEAD + TRAILER as u64 {
        return Err(bad("sealed segment too short"));
    }
    let mut t = [0u8; TRAILER];
    read_full_at(file, &mut t, size - TRAILER as u64)?;
    if &t[16..24] != END_MAGIC {
        return Err(bad("sealed segment: bad trailer"));
    }
    let u32_at = |b: &[u8], k: usize| u32::from_le_bytes([b[k], b[k + 1], b[k + 2], b[k + 3]]);
    let u64_at = |b: &[u8], k: usize| {
        u64::from_le_bytes([
            b[k],
            b[k + 1],
            b[k + 2],
            b[k + 3],
            b[k + 4],
            b[k + 5],
            b[k + 6],
            b[k + 7],
        ])
    };
    let count = u32_at(&t, 0) as u64;
    let raw = u64_at(&t, 4);
    let crc = u32_at(&t, 12);
    let table_len = count
        .checked_mul(ENTRY as u64)
        .filter(|&n| n + HEAD + TRAILER as u64 <= size)
        .ok_or_else(|| bad("sealed segment: bad table"))?;
    let mut table = vec![0u8; table_len as usize];
    read_full_at(file, &mut table, size - TRAILER as u64 - table_len)?;
    if crc32c::crc32c(&table) != crc {
        return Err(bad("sealed segment: table checksum"));
    }
    let frames: Vec<FrameEntry> = table
        .chunks_exact(ENTRY)
        .map(|e| FrameEntry {
            raw_start: u64_at(e, 0),
            raw_len: u32_at(e, 8),
            file_off: u64_at(e, 12),
            file_len: u32_at(e, 20),
        })
        .collect();
    Ok((frames, raw))
}

/// A frame's plain records, its checksum verified by zstd.
pub fn decompress(file: &File, f: &FrameEntry) -> io::Result<Vec<u8>> {
    let mut z = vec![0u8; f.file_len as usize];
    if read_full_at(file, &mut z, f.file_off)? != z.len() {
        return Err(bad("sealed frame cut short"));
    }
    let size = match zstd::zstd_safe::get_frame_content_size(&z) {
        Ok(Some(size)) if size <= MAX_FRAME => size as usize,
        _ => return Err(bad("sealed frame: bad header")),
    };
    // A frame that fails to decode is damage, never a passing error.
    zstd::bulk::decompress(&z, size).map_err(|e| bad(&format!("sealed frame: {e}")))
}

/// The payload at raw offset `rel` of a segment, in the plain records of the frame starting at
/// raw offset `start`.
pub fn locate(plain: &[u8], start: u64, rel: u64) -> io::Result<&[u8]> {
    let (mut raw, mut at) = (start, 0usize);
    while at < plain.len() {
        let (payload, n) = unframe_plain(&plain[at..]).map_err(|e| bad(&e.to_string()))?;
        if raw == rel {
            if payload.first() == Some(&TAG_JUNK) {
                return Err(bad("record damaged on disk"));
            }
            return Ok(payload);
        }
        if raw > rel {
            break;
        }
        raw += raw_len(payload) as u64;
        at += n;
    }
    Err(bad("no record at this offset"))
}

/// Each record of a frame's plain records with its raw offset from the segment's start; junk
/// (damaged) spans are counted, not given.
pub fn walk(plain: &[u8], start: u64, mut each: impl FnMut(u64, &[u8])) -> u64 {
    let (mut raw, mut at, mut damaged) = (start, 0usize, 0u64);
    while at < plain.len() {
        let Ok((payload, n)) = unframe_plain(&plain[at..]) else {
            return damaged + 1;
        };
        if payload.first() == Some(&TAG_JUNK) {
            damaged += 1;
        } else {
            each(raw, payload);
        }
        raw += raw_len(payload) as u64;
        at += n;
    }
    damaged
}

/// Plain records back to their raw layout.
pub fn reframe(plain: &[u8], out: &mut Vec<u8>) -> io::Result<()> {
    let mut at = 0;
    while at < plain.len() {
        let (payload, n) = unframe_plain(&plain[at..]).map_err(|e| bad(&e.to_string()))?;
        if payload.first() == Some(&TAG_JUNK) {
            out.extend_from_slice(&payload[1..]);
        } else {
            frame(payload, out);
        }
        at += n;
    }
    Ok(())
}
