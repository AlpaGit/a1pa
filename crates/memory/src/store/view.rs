//! The views' state on disk, `view.bin` (docs/STORAGE.md §3.5).
//!
//! A view covers `[0, end)` contiguously and each node starts at a multiple of `2^l`, so a line's
//! `i` follows from the lines before it: only the levels are stored, one byte each.

use std::fs::{self, File};
use std::io::{self, Write};
use std::path::Path;
use std::sync::Arc;

use alpaa_core::Part;

use super::flush::flusher;
use super::record::{get_varint, put_varint};

const MAGIC: &[u8; 4] = b"ALPV";
const VERSION: u8 = 0;

/// A view as kept: its lines and whether a batch is under way.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct KeptView {
    pub parts: Vec<Part>,
    pub batch: bool,
}

/// Everything `view.bin` holds.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Saved {
    /// The chat's view (turns').
    pub view: KeptView,
    /// The compactions' view.
    pub seen: KeptView,
    /// How far each log is indexed: (logical end of main, messages indexed), logical end of tree.
    pub main_end: u64,
    pub main_count: u64,
    pub tree_end: u64,
    /// What checks the tree index at the next open: the offset of the last node record plus one
    /// (0: none), and the entries the index holds at least.
    pub tree_last: u64,
    pub tree_slots: u64,
    /// The conversation's own state (its pick, …), opaque here.
    pub state: Vec<u8>,
}

fn put_view(out: &mut Vec<u8>, v: &KeptView) {
    out.push(u8::from(v.batch));
    put_varint(out, v.parts.len() as u64);
    out.extend(v.parts.iter().map(|p| p.l as u8));
}

fn get_view(buf: &[u8], at: &mut usize) -> Option<KeptView> {
    let batch = *buf.get(*at)? != 0;
    *at += 1;
    let (n, k) = get_varint(buf.get(*at..)?).ok()?;
    *at += k;
    let levels = buf.get(*at..at.checked_add(usize::try_from(n).ok()?)?)?;
    *at += levels.len();
    let mut parts = Vec::with_capacity(levels.len());
    let mut start = 0u64;
    for &l in levels {
        let l = u32::from(l);
        if l >= 63 || !start.is_multiple_of(1u64 << l) {
            return None;
        }
        parts.push(Part::new(l, start >> l));
        start += 1u64 << l;
    }
    Some(KeptView { parts, batch })
}

impl Saved {
    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(
            64 + self.view.parts.len() + self.seen.parts.len() + self.state.len(),
        );
        out.extend_from_slice(MAGIC);
        out.push(VERSION);
        put_varint(&mut out, self.main_end);
        put_varint(&mut out, self.main_count);
        put_varint(&mut out, self.tree_end);
        put_varint(&mut out, self.tree_last);
        put_varint(&mut out, self.tree_slots);
        put_view(&mut out, &self.view);
        put_view(&mut out, &self.seen);
        put_varint(&mut out, self.state.len() as u64);
        out.extend_from_slice(&self.state);
        let crc = crc32c::crc32c(&out);
        out.extend_from_slice(&crc.to_le_bytes());
        out
    }

    /// None: damaged or from another format (the caller rebuilds).
    pub fn decode(buf: &[u8]) -> Option<Saved> {
        let (body, crc) = buf.split_at(buf.len().checked_sub(4)?);
        if crc32c::crc32c(body) != u32::from_le_bytes(crc.try_into().ok()?) {
            return None;
        }
        if body.get(..4)? != MAGIC || *body.get(4)? != VERSION {
            return None;
        }
        let mut at = 5;
        let varint = |at: &mut usize| -> Option<u64> {
            let (v, k) = get_varint(body.get(*at..)?).ok()?;
            *at += k;
            Some(v)
        };
        let main_end = varint(&mut at)?;
        let main_count = varint(&mut at)?;
        let tree_end = varint(&mut at)?;
        let tree_last = varint(&mut at)?;
        let tree_slots = varint(&mut at)?;
        let view = get_view(body, &mut at)?;
        let seen = get_view(body, &mut at)?;
        let n = usize::try_from(varint(&mut at)?).ok()?;
        let state = body.get(at..at.checked_add(n)?)?.to_vec();
        Some(Saved {
            view,
            seen,
            main_end,
            main_count,
            tree_end,
            tree_last,
            tree_slots,
            state,
        })
    }

    /// Written whole beside it, then moved in place, then flushed by the next batch: a crash at
    /// any point leaves the old file or the new one, never a mix.
    pub fn write(&self, dir: &Path) -> io::Result<()> {
        let tmp = dir.join("view.bin.new");
        let file = {
            let mut f = File::create(&tmp)?;
            f.write_all(&self.encode())?;
            f
        };
        fs::rename(&tmp, dir.join("view.bin"))?;
        flusher().mark(&Arc::new(file));
        Ok(())
    }

    /// None: missing or damaged.
    pub fn read(dir: &Path) -> Option<Saved> {
        Saved::decode(&fs::read(dir.join("view.bin")).ok()?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip() {
        let view = KeptView {
            parts: vec![Part::new(3, 0), Part::new(1, 4), Part::new(0, 10)],
            batch: true,
        };
        let seen = KeptView {
            parts: vec![Part::new(2, 0), Part::new(2, 1)],
            batch: false,
        };
        let saved = Saved {
            view,
            seen,
            main_end: 12345,
            main_count: 11,
            tree_end: 999,
            tree_last: 990,
            tree_slots: 77,
            state: b"{\"pick\":1}".to_vec(),
        };
        let bytes = saved.encode();
        assert_eq!(Saved::decode(&bytes), Some(saved));
        // One byte per line.
        assert!(bytes.len() < 48);
    }

    #[test]
    fn damage_is_detected() {
        let saved = Saved {
            view: KeptView {
                parts: vec![Part::new(0, 0)],
                batch: false,
            },
            ..Default::default()
        };
        let mut bytes = saved.encode();
        bytes[6] ^= 0x40;
        assert_eq!(Saved::decode(&bytes), None);
        assert_eq!(Saved::decode(&[]), None);
    }

    #[test]
    fn misaligned_levels_are_rejected() {
        // A level-1 line starting at message 1 cannot exist.
        let mut out = Vec::new();
        put_view(
            &mut out,
            &KeptView {
                parts: vec![Part::new(0, 0), Part::new(1, 0)],
                batch: false,
            },
        );
        assert_eq!(get_view(&out, &mut 0), None);
    }
}
