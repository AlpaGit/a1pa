//! A zip's files, read without unpacking the rest: the entries in its central directory at its
//! end, then one entry's data, inflated if it is deflated. A ZIP64 archive (over 4 GB, or 65 535
//! entries) says where its directory is in its own end record, found by the locator just before
//! the classic one.

use std::fs::File;
use std::io::{self, BufReader, Read, Seek, SeekFrom};
use std::path::Path;

/// An entry of the central directory.
#[derive(Clone, Debug)]
pub(crate) struct Entry {
    pub name: String,
    /// 0: stored, 8: deflated.
    method: u16,
    packed: u64,
    /// Where its local header starts.
    at: u64,
}

const END: u32 = 0x0605_4b50;
const END64: u32 = 0x0606_4b50;
const LOCATOR64: u32 = 0x0706_4b50;
const DIR: u32 = 0x0201_4b50;
const LOCAL: u32 = 0x0403_4b50;

fn bad(what: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, format!("not a zip ({what})"))
}

fn u16_at(b: &[u8], at: usize) -> io::Result<u16> {
    b.get(at..at + 2)
        .map(|s| u16::from_le_bytes([s[0], s[1]]))
        .ok_or_else(|| bad("short"))
}

fn u32_at(b: &[u8], at: usize) -> io::Result<u32> {
    b.get(at..at + 4)
        .map(|s| u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
        .ok_or_else(|| bad("short"))
}

fn u64_at(b: &[u8], at: usize) -> io::Result<u64> {
    b.get(at..at + 8)
        .and_then(|s| s.try_into().ok())
        .map(u64::from_le_bytes)
        .ok_or_else(|| bad("short"))
}

fn read_at(file: &mut File, at: u64, n: usize) -> io::Result<Vec<u8>> {
    file.seek(SeekFrom::Start(at))?;
    let mut buf = vec![0; n];
    file.read_exact(&mut buf)?;
    Ok(buf)
}

/// Whether a file starts like a zip.
pub(crate) fn is_zip(path: &Path) -> bool {
    let mut head = [0u8; 4];
    File::open(path)
        .and_then(|mut f| f.read_exact(&mut head))
        .is_ok_and(|()| u32::from_le_bytes(head) == LOCAL)
}

/// The zip's entries.
pub(crate) fn entries(path: &Path) -> io::Result<Vec<Entry>> {
    let mut file = File::open(path)?;
    let size = file.metadata()?.len();
    let back = size.min(22 + 65_535);
    let tail = read_at(&mut file, size - back, back as usize)?;
    let end = (0..=tail.len().saturating_sub(22))
        .rev()
        .find(|&k| u32_at(&tail, k).is_ok_and(|s| s == END))
        .ok_or_else(|| bad("no end record"))?;
    let (mut count, mut dir_size, mut dir_at) = (
        u64::from(u16_at(&tail, end + 10)?),
        u64::from(u32_at(&tail, end + 12)?),
        u64::from(u32_at(&tail, end + 16)?),
    );
    if end >= 20 && u32_at(&tail, end - 20)? == LOCATOR64 {
        let at64 = u64_at(&tail, end - 12)?;
        let rec = read_at(&mut file, at64, 56)?;
        if u32_at(&rec, 0)? != END64 {
            return Err(bad("ZIP64 end record"));
        }
        count = u64_at(&rec, 32)?;
        dir_size = u64_at(&rec, 40)?;
        dir_at = u64_at(&rec, 48)?;
    }
    if dir_at.checked_add(dir_size).is_none_or(|e| e > size) {
        return Err(bad("directory past the end"));
    }
    let dir = read_at(&mut file, dir_at, dir_size as usize)?;
    let mut out = Vec::new();
    let mut p = 0usize;
    for _ in 0..count {
        if u32_at(&dir, p)? != DIR {
            return Err(bad("directory entry"));
        }
        let name_len = usize::from(u16_at(&dir, p + 28)?);
        let extra_len = usize::from(u16_at(&dir, p + 30)?);
        let comment_len = usize::from(u16_at(&dir, p + 32)?);
        let name = dir
            .get(p + 46..p + 46 + name_len)
            .map(|n| String::from_utf8_lossy(n).into_owned())
            .ok_or_else(|| bad("short"))?;
        // Sizes too large for 32 bits read 0xFFFFFFFF; their values are in the ZIP64 extra
        // field (id 1), which holds only those, in this order.
        let short = [
            u32_at(&dir, p + 24)?,
            u32_at(&dir, p + 20)?,
            u32_at(&dir, p + 42)?,
        ];
        let extra = dir
            .get(p + 46 + name_len..p + 46 + name_len + extra_len)
            .unwrap_or(&[]);
        let mut wide = None;
        let mut x = 0;
        while x + 4 <= extra.len() {
            let (id, len) = (u16_at(extra, x)?, usize::from(u16_at(extra, x + 2)?));
            if id == 1 {
                wide = extra.get(x + 4..x + 4 + len);
                break;
            }
            x += 4 + len;
        }
        let mut k = 0;
        let mut full = [0u64; 3];
        for (slot, &v) in full.iter_mut().zip(&short) {
            *slot = if v == u32::MAX {
                let w = u64_at(wide.unwrap_or(&[]), 8 * k)?;
                k += 1;
                w
            } else {
                u64::from(v)
            };
        }
        out.push(Entry {
            name,
            method: u16_at(&dir, p + 10)?,
            packed: full[1],
            at: full[2],
        });
        p += 46 + name_len + extra_len + comment_len;
    }
    Ok(out)
}

/// An entry's content, as it streams.
pub(crate) fn open(path: &Path, entry: &Entry) -> io::Result<Box<dyn Read>> {
    let mut file = File::open(path)?;
    let head = read_at(&mut file, entry.at, 30)?;
    if u32_at(&head, 0)? != LOCAL {
        return Err(bad("local header"));
    }
    let skip = 30 + u64::from(u16_at(&head, 26)?) + u64::from(u16_at(&head, 28)?);
    file.seek(SeekFrom::Start(entry.at + skip))?;
    let data = BufReader::with_capacity(1 << 20, file).take(entry.packed);
    match entry.method {
        0 => Ok(Box::new(data)),
        8 => Ok(Box::new(flate2::read::DeflateDecoder::new(data))),
        m => Err(io::Error::new(
            io::ErrorKind::Unsupported,
            format!("zip entry {} packed with method {m}", entry.name),
        )),
    }
}
