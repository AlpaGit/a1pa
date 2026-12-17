//! A journal checkpoint only records where indexing should resume and opaque caller state.

use std::fs::{self, File};
use std::io::{self, Write};
use std::path::Path;
use std::sync::Arc;

use super::flush::flusher;
use super::record::{get_varint, put_varint};

const MAGIC: &[u8; 5] = b"ALPJ\0";
const LEGACY: &[u8; 5] = b"ALPV\0";
pub(super) const NAME: &str = "main.state";

#[derive(Debug, PartialEq, Eq)]
pub struct Saved {
    pub main_end: u64,
    pub main_count: u64,
    pub state: Vec<u8>,
}

fn take_number(buf: &mut &[u8]) -> Option<u64> {
    let (n, used) = get_varint(buf).ok()?;
    *buf = buf.get(used..)?;
    Some(n)
}

impl Saved {
    fn decode(buf: &[u8]) -> Option<Saved> {
        let (body, crc) = buf.split_at(buf.len().checked_sub(4)?);
        if crc32c::crc32c(body) != u32::from_le_bytes(crc.try_into().ok()?) {
            return None;
        }
        let (magic, mut bytes) = body.split_at_checked(MAGIC.len())?;
        let main_end = take_number(&mut bytes)?;
        let main_count = take_number(&mut bytes)?;
        if magic == LEGACY {
            // Skip the old auxiliary index fields and two byte arrays without allocating them.
            for _ in 0..3 {
                take_number(&mut bytes)?;
            }
            for _ in 0..2 {
                bytes = bytes.get(1..)?;
                let len = usize::try_from(take_number(&mut bytes)?).ok()?;
                bytes = bytes.get(len..)?;
            }
        } else if magic != MAGIC {
            return None;
        }
        let n = usize::try_from(take_number(&mut bytes)?).ok()?;
        if bytes.len() != n {
            return None;
        }
        Some(Saved {
            main_end,
            main_count,
            // The state outlives the read buffer. Usually empty, requiring no allocation.
            state: bytes.to_vec(),
        })
    }

    pub(super) fn read(dir: &Path) -> Option<Saved> {
        // One temporary buffer for the checksum, using the old checkpoint on first upgrade.
        let bytes = match fs::read(dir.join(NAME)) {
            Ok(bytes) => bytes,
            Err(e) if e.kind() == io::ErrorKind::NotFound => fs::read(dir.join("view.bin")).ok()?,
            Err(_) => return None,
        };
        Self::decode(&bytes)
    }
}

pub(super) fn write(dir: &Path, end: u64, count: u64, state: &[u8]) -> io::Result<()> {
    // One CRC-protected write. Three varints need at most 30 bytes in addition to magic and CRC.
    let mut out = Vec::with_capacity(39 + state.len());
    out.extend_from_slice(MAGIC);
    put_varint(&mut out, end);
    put_varint(&mut out, count);
    put_varint(&mut out, state.len() as u64);
    out.extend_from_slice(state);
    let crc = crc32c::crc32c(&out);
    out.extend_from_slice(&crc.to_le_bytes());
    // Sibling paths let the rename publish the whole checkpoint atomically.
    let tmp = dir.join("main.state.new");
    let mut file = File::create(&tmp)?;
    file.write_all(&out)?;
    fs::rename(&tmp, dir.join(NAME))?;
    // Transfer the open handle to the group commit thread for the next flush.
    flusher().mark(&Arc::new(file));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn read_legacy_index_position_and_state() {
        let mut bytes = LEGACY.to_vec();
        bytes.extend_from_slice(&[42, 3, 10, 5, 6, 1, 2, 1, 0, 0, 1, 0, 2, 99, 88]);
        bytes.extend_from_slice(&crc32c::crc32c(&bytes).to_le_bytes());
        let saved = Saved::decode(&bytes).unwrap();
        assert_eq!((saved.main_end, saved.main_count), (42, 3));
        assert_eq!(saved.state, [99, 88]);
    }
}
