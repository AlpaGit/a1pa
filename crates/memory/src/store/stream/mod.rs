//! A log as a series of segments (docs/STORAGE.md §3.1).
//!
//! Records live in one logical byte space: the concatenation of every framed record. A segment
//! covers `[base, base + len)` of it, its base written in its header. The last segment is raw and
//! append-only; full ones are sealed into zstd frames (`segment.rs`). Only the active segment is
//! read whole at open; the others are opened when a read needs them, `FDS` files at most.

use std::collections::VecDeque;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

use parking_lot::Mutex;

use super::flush::flusher;
use super::io::read_full_at;
use super::record::{frame, get_varint, plausible, unframe};
use super::segment::{
    FrameEntry, HEAD, Piece, RAW_MAGIC, ZST_MAGIC, bad, decompress, header, locate, pieces,
    read_head, read_table, walk,
};

/// Raw bytes a segment holds before the next one starts.
pub const SEGMENT: u64 = 1 << 20;
/// Files a log keeps open for reads, besides its active segment (docs/MEMORY.md §1, `FDS`).
pub const FDS: usize = 8;
/// Decompressed frames kept for reads.
const CACHED_FRAMES: usize = 32;

struct Seg {
    no: u32,
    base: u64,
    len: u64,
    /// None: raw.
    frames: Option<Arc<[FrameEntry]>>,
    /// A sealed file's bytes on disk, once asked: a sealed file never changes, and asking the
    /// system for each one at every maintenance at rest cost a thirtieth of the engine's cache
    /// test (docs/MEMORY.md §12.2).
    sealed_bytes: OnceLock<u64>,
}

impl Seg {
    fn new(no: u32, base: u64, len: u64, frames: Option<Arc<[FrameEntry]>>) -> Seg {
        Seg {
            no,
            base,
            len,
            frames,
            sealed_bytes: OnceLock::new(),
        }
    }
}

/// What a load found and repaired.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Repairs {
    /// Bytes cut from the end of the active segment (a write a crash left half done).
    pub cut: u64,
    /// Damaged spans found in the active segment, kept as they are: their records are unreadable.
    pub damaged: u64,
    /// Segment headers rewritten in place.
    pub headers: u64,
    /// Damaged sealed files: deleted when their raw segment remained, else kept aside as
    /// `.damaged` once their readable frames were sealed anew.
    pub dropped: Vec<PathBuf>,
    /// Records may sit at other offsets than the indexes say: they must be rebuilt.
    pub moved: bool,
}

/// Decompressed frames by (segment, frame), most recent first.
type FrameCache = VecDeque<((u32, usize), Arc<[u8]>)>;

/// The segment being appended to.
struct Active {
    /// Reads and appends.
    file: Arc<File>,
    /// Flushes and repairs: on Windows, a flush through the appending handle would make every
    /// append wait for the disk.
    sync: Arc<File>,
    /// A failed write could not be undone: the next append starts a new segment past it.
    torn: bool,
}

pub struct Stream {
    dir: PathBuf,
    segs: Vec<Seg>,
    active: Active,
    end: u64,
    /// Read handles of the other segments, most recent first.
    files: Mutex<Vec<(u32, Arc<File>)>>,
    cache: Mutex<FrameCache>,
    #[cfg(test)]
    fail_after: Option<usize>,
}

fn seg_path(dir: &Path, no: u32, ext: &str) -> PathBuf {
    dir.join(format!("{no:06}.{ext}"))
}

fn open_active(path: &Path) -> io::Result<Active> {
    Ok(Active {
        file: Arc::new(OpenOptions::new().read(true).append(true).open(path)?),
        sync: Arc::new(OpenOptions::new().write(true).open(path)?),
        torn: false,
    })
}

mod back;
mod forth;
mod open;
#[cfg(test)]
mod tests;

pub use back::read_back;
pub use forth::read_forth;

impl Stream {
    /// The logical end: where the next record goes.
    pub fn end(&self) -> u64 {
        self.end
    }

    /// Appends records in one write; answers each one's logical offset. The write reaches the OS
    /// at once and is made durable by a later flush. A failed write is undone, so that no record
    /// ever sits after half of another.
    pub fn append(&mut self, payloads: &[Vec<u8>]) -> io::Result<Vec<u64>> {
        let mut buf = Vec::new();
        let mut rel = Vec::with_capacity(payloads.len());
        for p in payloads {
            rel.push(buf.len() as u64);
            frame(p, &mut buf);
        }
        let active_len = self.segs.last().map_or(0, |s| s.len);
        if self.active.torn || (active_len > 0 && active_len + buf.len() as u64 > SEGMENT) {
            self.roll()?;
        }
        let active_len = self.segs.last().map_or(0, |s| s.len);
        let out = rel.iter().map(|r| self.end + r).collect();
        if let Err(e) = self.write(&buf) {
            if let Err(undo) = self.active.sync.set_len(HEAD + active_len) {
                tracing::error!("undoing a failed write: {undo}");
                self.active.torn = true;
            }
            return Err(e);
        }
        flusher().mark(&self.active.sync);
        if let Some(s) = self.segs.last_mut() {
            s.len += buf.len() as u64;
        }
        self.end += buf.len() as u64;
        Ok(out)
    }

    #[cfg(not(test))]
    fn write(&mut self, buf: &[u8]) -> io::Result<()> {
        (&*self.active.file).write_all(buf)
    }

    /// Writes, or fails after the given bytes (tests of a disk error).
    #[cfg(test)]
    fn write(&mut self, buf: &[u8]) -> io::Result<()> {
        match self.fail_after.take() {
            Some(k) => {
                (&*self.active.file).write_all(&buf[..k.min(buf.len())])?;
                Err(io::Error::other("disk full"))
            }
            None => (&*self.active.file).write_all(buf),
        }
    }

    /// Starts a new active segment; the full one waits to be sealed.
    fn roll(&mut self) -> io::Result<()> {
        if self.active.torn {
            // Bytes past its end could not be undone: they stay in that segment, which covers them.
            let size = self.active.sync.metadata()?.len();
            if let Some(s) = self.segs.last_mut() {
                s.len = s.len.max(size.saturating_sub(HEAD));
                self.end = s.base + s.len;
            }
        }
        let no = self.segs.last().map_or(0, |s| s.no + 1);
        let path = seg_path(&self.dir, no, "seg");
        {
            let mut f = File::create(&path)?;
            f.write_all(&header(RAW_MAGIC, self.end))?;
        }
        let active = open_active(&path)?;
        flusher().mark(&active.sync);
        self.segs.push(Seg::new(no, self.end, 0, None));
        self.active = active;
        Ok(())
    }

    /// Raw segments that are full (not the active one), waiting to be sealed.
    pub fn unsealed(&self) -> Vec<PathBuf> {
        let n = self.segs.len();
        self.segs
            .iter()
            .take(n.saturating_sub(1))
            .filter(|s| s.frames.is_none())
            .map(|s| seg_path(&self.dir, s.no, "seg"))
            .collect()
    }

    /// Closes the active segment if it holds at least `bytes` (maintenance at rest): the next
    /// write starts a new one, and this one can be sealed.
    pub fn roll_if_at_least(&mut self, bytes: u64) -> io::Result<bool> {
        let len = self.segs.last().map_or(0, |s| s.len);
        if len > 0 && len >= bytes {
            self.roll()?;
            return Ok(true);
        }
        Ok(false)
    }

    /// Puts a sealed copy (made by `seal_file`) in place of its raw segment; whether the raw copy is gone (else the
    /// next opening removes it).
    pub fn install_sealed(&mut self, sealed: &Path) -> io::Result<bool> {
        let no: u32 = sealed
            .file_stem()
            .and_then(|s| s.to_str())
            .and_then(|s| s.parse().ok())
            .ok_or_else(|| bad("sealed file name"))?;
        let k = self
            .segs
            .iter()
            .position(|s| s.no == no)
            .ok_or_else(|| bad("no such segment"))?;
        if k + 1 == self.segs.len() {
            return Err(bad("the active segment is never sealed"));
        }
        let read = File::open(sealed)?;
        let mut head = [0u8; HEAD as usize];
        read_full_at(&read, &mut head, 0)?;
        let (frames, len) = read_table(&read)?;
        if len != self.segs[k].len || read_head(&head, ZST_MAGIC).base != Some(self.segs[k].base) {
            return Err(bad("sealed segment differs from the raw one"));
        }
        self.segs[k].frames = Some(frames.into());
        self.segs[k].sealed_bytes = OnceLock::new();
        self.files.lock().retain(|(n, _)| *n != no);
        self.cache.lock().retain(|((n, _), _)| *n != no);
        // The sealed copy serves from now on. A raw copy that cannot go yet (a reader, an
        // antivirus holding it) is no failure: the next opening removes it.
        if let Err(e) = fs::remove_file(seg_path(&self.dir, no, "seg")) {
            tracing::debug!("segment {no} sealed, its raw copy left for now: {e}");
            return Ok(false);
        }
        Ok(true)
    }

    /// The segment holding logical offset `off`, and whether it is the active one.
    fn seg_at(&self, off: u64) -> Option<(&Seg, bool)> {
        let k = self.segs.partition_point(|s| s.base + s.len <= off);
        let seg = self.segs.get(k).filter(|s| off >= s.base)?;
        Some((seg, k + 1 == self.segs.len()))
    }

    /// A read handle on a segment: the active one's, or one of the `FDS` kept.
    fn handle(&self, seg: &Seg, active: bool) -> io::Result<Arc<File>> {
        if active {
            return Ok(self.active.file.clone());
        }
        let mut files = self.files.lock();
        if let Some(k) = files.iter().position(|(n, _)| *n == seg.no) {
            let hit = files.remove(k);
            let file = hit.1.clone();
            files.insert(0, hit);
            return Ok(file);
        }
        let ext = if seg.frames.is_some() { "zst" } else { "seg" };
        let file = Arc::new(File::open(seg_path(&self.dir, seg.no, ext))?);
        files.insert(0, (seg.no, file.clone()));
        files.truncate(FDS);
        Ok(file)
    }

    fn frame_bytes(
        &self,
        seg: &Seg,
        file: &File,
        frames: &[FrameEntry],
        k: usize,
    ) -> io::Result<Arc<[u8]>> {
        let key = (seg.no, k);
        {
            let mut cache = self.cache.lock();
            if let Some(pos) = cache.iter().position(|(c, _)| *c == key)
                && let Some((_, b)) = cache.remove(pos)
            {
                cache.push_front((key, b.clone()));
                return Ok(b);
            }
        }
        let bytes: Arc<[u8]> = decompress(file, &frames[k])?.into();
        let mut cache = self.cache.lock();
        cache.push_front((key, bytes.clone()));
        cache.truncate(CACHED_FRAMES);
        Ok(bytes)
    }

    /// The payload of the record at logical offset `off`; `InvalidData` if it is damaged.
    pub fn read(&self, off: u64) -> io::Result<Vec<u8>> {
        let (seg, active) = self.seg_at(off).ok_or_else(|| bad("offset past the end"))?;
        let rel = off - seg.base;
        let file = self.handle(seg, active)?;
        match &seg.frames {
            None => {
                let mut head = [0u8; 14];
                let got = read_full_at(&file, &mut head, HEAD + rel)?;
                let (len, n) = get_varint(&head[..got]).map_err(|e| bad(&e.to_string()))?;
                // The length comes from the disk: never trusted past the segment.
                let total = (n as u64 + 4).saturating_add(len);
                if total > seg.len - rel {
                    return Err(bad("record runs past its segment"));
                }
                let mut rec = vec![0u8; total as usize];
                if read_full_at(&file, &mut rec, HEAD + rel)? != rec.len() {
                    return Err(bad("record cut short"));
                }
                let (payload, _) = unframe(&rec).map_err(|e| bad(&e.to_string()))?;
                if !plausible(payload) {
                    return Err(bad("record damaged on disk"));
                }
                Ok(payload.to_vec())
            }
            Some(frames) => {
                let k = frames.partition_point(|f| f.raw_start + u64::from(f.raw_len) <= rel);
                let f = frames
                    .get(k)
                    .filter(|f| rel >= f.raw_start)
                    .ok_or_else(|| bad("offset past the frames"))?;
                let bytes = self.frame_bytes(seg, &file, frames, k)?;
                Ok(locate(&bytes, f.raw_start, rel)?.to_vec())
            }
        }
    }

    /// Every readable record from logical offset `from` (a record boundary) to the end, in order.
    /// Damaged spans and frames are skipped; answers how many.
    pub fn scan(&self, from: u64, mut each: impl FnMut(u64, &[u8])) -> io::Result<u64> {
        let mut damaged = 0u64;
        let n = self.segs.len();
        for (k, seg) in self.segs.iter().enumerate() {
            if seg.base + seg.len <= from {
                continue;
            }
            let file = match self.handle(seg, k + 1 == n) {
                Ok(f) => f,
                Err(e) => {
                    tracing::error!("reading segment {}: {e}", seg.no);
                    damaged += 1;
                    continue;
                }
            };
            let skip = from.saturating_sub(seg.base);
            match &seg.frames {
                None => {
                    let mut body = vec![0u8; seg.len as usize];
                    let got = match read_full_at(&file, &mut body, HEAD) {
                        Ok(got) => got,
                        Err(e) => {
                            tracing::error!("reading segment {}: {e}", seg.no);
                            damaged += 1;
                            continue;
                        }
                    };
                    body.truncate(got);
                    for p in pieces(&body) {
                        match p {
                            Piece::Record { at, payload } if at as u64 >= skip => {
                                each(seg.base + at as u64, payload)
                            }
                            Piece::Record { .. } => {}
                            Piece::Damaged { .. } => damaged += 1,
                        }
                    }
                }
                Some(frames) => {
                    for f in frames
                        .iter()
                        .filter(|f| f.raw_start + u64::from(f.raw_len) > skip)
                    {
                        match decompress(&file, f) {
                            Ok(plain) => {
                                damaged += walk(&plain, f.raw_start, |rel, payload| {
                                    if rel >= skip {
                                        each(seg.base + rel, payload);
                                    }
                                });
                            }
                            Err(e) => {
                                tracing::warn!("segment {}: a damaged frame skipped: {e}", seg.no);
                                damaged += 1;
                            }
                        }
                    }
                }
            }
        }
        Ok(damaged)
    }

    /// Bytes on disk, by kind: (raw, sealed).
    pub fn disk_bytes(&self) -> io::Result<(u64, u64)> {
        let (mut raw, mut sealed) = (0, 0);
        // A file gone between the list and the look (a raw copy removed once sealed) holds
        // nothing on disk: 0 is what it costs.
        let size = |s: &Seg, ext| {
            fs::metadata(seg_path(&self.dir, s.no, ext))
                .map(|m| m.len())
                .ok()
        };
        for s in &self.segs {
            if s.frames.is_none() {
                raw += size(s, "seg").unwrap_or(0);
                continue;
            }
            // A failed read is asked again next time, never kept.
            sealed += match s.sealed_bytes.get() {
                Some(&n) => n,
                None => size(s, "zst")
                    .inspect(|&n| {
                        let _ = s.sealed_bytes.set(n);
                    })
                    .unwrap_or(0),
            };
        }
        Ok((raw, sealed))
    }

    /// Files open for reads now, the active segment's included (tests of the `FDS` bound).
    #[cfg(test)]
    pub fn open_files(&self) -> usize {
        self.files.lock().len() + 1
    }
}
