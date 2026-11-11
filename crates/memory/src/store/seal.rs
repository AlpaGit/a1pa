//! Sealing (docs/STORAGE.md §2, §3.1): a raw segment compressed into zstd frames, verified from
//! disk before it replaces anything; and the recovery of a sealed file whose frame table is
//! damaged, from the frames that still decode.

use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use super::io::read_full_at;
use super::record::{TAG_JUNK, frame_plain, framed_len};
use super::segment::{
    END_MAGIC, ENTRY, FRAME, HEAD, LEVEL, MAX_FRAME, Piece, RAW_MAGIC, ZST_MAGIC, ZSTD_FRAME, bad,
    decompress, header, pieces, read_head, read_table, reframe,
};

/// A sealed file being written: its bytes, its frame table, and the frame being filled.
struct Sealer {
    out: Vec<u8>,
    table: Vec<u8>,
    plain: Vec<u8>,
    /// The frame's first raw byte, and its raw bytes so far.
    start: usize,
    raw: usize,
    zstd: zstd::bulk::Compressor<'static>,
}

impl Sealer {
    /// Adds a piece of `n` raw bytes at `at`, as `plain`, cutting a frame before it if it would
    /// pass `FRAME`.
    fn add(&mut self, at: usize, n: usize, plain: &[u8]) -> io::Result<()> {
        if self.raw > 0 && self.raw + n > FRAME {
            self.flush()?;
        }
        if self.raw == 0 {
            self.start = at;
        }
        frame_plain(plain, &mut self.plain);
        self.raw += n;
        Ok(())
    }

    fn flush(&mut self) -> io::Result<()> {
        if self.raw == 0 {
            return Ok(());
        }
        let z = self.zstd.compress(&self.plain)?;
        self.table
            .extend_from_slice(&(self.start as u64).to_le_bytes());
        self.table
            .extend_from_slice(&(self.raw as u32).to_le_bytes());
        self.table
            .extend_from_slice(&(self.out.len() as u64).to_le_bytes());
        self.table
            .extend_from_slice(&(z.len() as u32).to_le_bytes());
        self.out.extend_from_slice(&z);
        self.plain.clear();
        self.raw = 0;
        Ok(())
    }
}

/// A raw body as a sealed file: frames of about `FRAME` raw bytes, cut between records, then the
/// frame table and the trailer. Damaged spans are kept verbatim, so nothing moves.
pub fn seal_bytes(base: u64, body: &[u8]) -> io::Result<Vec<u8>> {
    let mut zstd = zstd::bulk::Compressor::new(LEVEL)?;
    zstd.set_parameter(zstd::zstd_safe::CParameter::ChecksumFlag(true))?;
    let mut s = Sealer {
        out: header(ZST_MAGIC, base),
        table: Vec::new(),
        plain: Vec::with_capacity(FRAME + 1024),
        start: 0,
        raw: 0,
        zstd,
    };
    for piece in pieces(body) {
        match piece {
            Piece::Record { at, payload } => {
                s.add(at, framed_len(&body[at..]).unwrap_or(0), payload)?
            }
            Piece::Damaged { at, len } => {
                tracing::warn!("sealing: {len} damaged bytes kept as they are");
                let mut junk = Vec::with_capacity(len + 1);
                junk.push(TAG_JUNK);
                junk.extend_from_slice(&body[at..at + len]);
                s.add(at, len, &junk)?;
            }
        }
    }
    s.flush()?;
    let count = (s.table.len() / ENTRY) as u32;
    let crc = crc32c::crc32c(&s.table);
    let mut out = s.out;
    out.extend_from_slice(&s.table);
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&(body.len() as u64).to_le_bytes());
    out.extend_from_slice(&crc.to_le_bytes());
    out.extend_from_slice(END_MAGIC);
    Ok(out)
}

/// Writes sealed bytes to `tmp`, flushes them, reads them back from disk and checks that they
/// decode to exactly `body` (checksums included), then renames them to `dest`.
fn install(tmp: &Path, dest: &Path, sealed: &[u8], base: u64, body: &[u8]) -> io::Result<()> {
    {
        let mut f = File::create(tmp)?;
        f.write_all(sealed)?;
        if super::flush::syncs() {
            f.sync_all()?;
        }
    }
    let check = File::open(tmp)?;
    let mut head = [0u8; HEAD as usize];
    read_full_at(&check, &mut head, 0)?;
    let (frames, raw) = read_table(&check)?;
    let mut back = Vec::with_capacity(body.len());
    for f in &frames {
        reframe(&decompress(&check, f)?, &mut back)?;
    }
    drop(check);
    let h = read_head(&head, ZST_MAGIC);
    if !h.magic_ok || h.base != Some(base) || raw != body.len() as u64 || back != body {
        let _ = fs::remove_file(tmp);
        return Err(bad("sealing check: decoded bytes differ"));
    }
    fs::rename(tmp, dest)
}

/// Compresses a raw segment into a sealed file beside it, verified from disk before it is renamed
/// into place (docs/STORAGE.md §2: the only physical rewrite). Answers the sealed path. Runs
/// without any lock: a full raw segment no longer changes.
pub fn seal_file(raw: &Path) -> io::Result<PathBuf> {
    let bytes = fs::read(raw)?;
    let head = read_head(&bytes, RAW_MAGIC);
    let (true, Some(base)) = (head.magic_ok && bytes.len() >= HEAD as usize, head.base) else {
        return Err(bad("not a raw segment"));
    };
    let body = &bytes[HEAD as usize..];
    let sealed = seal_bytes(base, body)?;
    let dest = raw.with_extension("zst");
    install(&raw.with_extension("zst.tmp"), &dest, &sealed, base, body)?;
    Ok(dest)
}

/// The zstd frame at the start of `data`, if it decodes whole: its plain records and its length.
fn frame_at(data: &[u8]) -> Option<(Vec<u8>, usize)> {
    let n = zstd::zstd_safe::find_frame_compressed_size(data).ok()?;
    let z = data.get(..n)?;
    let size = zstd::zstd_safe::get_frame_content_size(z).ok()??;
    if size > MAX_FRAME {
        return None;
    }
    let plain = zstd::bulk::decompress(z, size as usize).ok()?;
    let mut check = Vec::new();
    reframe(&plain, &mut check).ok()?;
    Some((plain, n))
}

/// What a recovery found.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Recovered {
    pub frames: u64,
    /// Spans of the file that held no readable frame.
    pub lost: u64,
}

/// Rebuilds a sealed file from a damaged one (`from`, kept): every zstd frame that still decodes
/// whole, in order, sealed anew at `dest`. Its records keep their ids; their offsets may move.
pub fn recover(from: &Path, dest: &Path, base_hint: u64) -> io::Result<(u64, Recovered)> {
    let data = fs::read(from)?;
    let base = read_head(&data, ZST_MAGIC).base.unwrap_or(base_hint);
    let mut body = Vec::new();
    let mut found = Recovered::default();
    let mut at = (HEAD as usize).min(data.len());
    let mut lost_run = false;
    while at + 4 <= data.len() {
        if data[at..at + 4] == ZSTD_FRAME
            && let Some((plain, n)) = frame_at(&data[at..])
        {
            reframe(&plain, &mut body)?;
            found.frames += 1;
            lost_run = false;
            at += n;
            continue;
        }
        if !lost_run {
            found.lost += 1;
            lost_run = true;
        }
        at = match data[at + 1..].windows(4).position(|w| w == ZSTD_FRAME) {
            Some(k) => at + 1 + k,
            None => data.len(),
        };
    }
    let sealed = seal_bytes(base, &body)?;
    let mut tmp = dest.as_os_str().to_owned();
    tmp.push(".tmp");
    install(Path::new(&tmp), dest, &sealed, base, &body)?;
    Ok((base, found))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::record::{MsgRecord, frame};
    use alpaa_core::Kind;

    fn body(n: u64) -> Vec<u8> {
        let mut b = Vec::new();
        for i in 0..n {
            let m = MsgRecord {
                kind: Kind::User,
                date: 1_762_550_000_000 + i as i64,
                text: format!("message {i} {}", "abc ".repeat((i % 50) as usize)),
                line: None,
                images: vec![],
                imported: false,
                more: false,
            };
            frame(&m.encode(i), &mut b);
        }
        b
    }

    #[test]
    fn a_damaged_record_is_one_damaged_piece_and_the_scan_goes_on() {
        let b = body(10);
        let ps = pieces(&b);
        assert_eq!(ps.len(), 10);
        let Piece::Record { at, payload } = ps[3] else {
            panic!()
        };
        let mut bad = b.clone();
        bad[at + 6 + payload.len() / 2] ^= 0x5a;
        let ps = pieces(&bad);
        assert_eq!(
            ps.iter()
                .filter(|p| matches!(p, Piece::Record { .. }))
                .count(),
            9
        );
        assert!(matches!(ps[3], Piece::Damaged { at: a, .. } if a == at));
        // A length damaged too: the scan finds the next whole record.
        let mut worse = b.clone();
        worse[at] ^= 0x7f;
        assert_eq!(
            pieces(&worse)
                .iter()
                .filter(|p| matches!(p, Piece::Record { .. }))
                .count(),
            9
        );
        // Zeros at the end, as a crash leaves them: one damaged tail.
        let mut zeros = b.clone();
        zeros.extend_from_slice(&[0; 40]);
        assert!(matches!(
            pieces(&zeros).last(),
            Some(Piece::Damaged { len: 40, .. })
        ));
    }

    #[test]
    fn sealing_keeps_damaged_bytes_and_every_offset() {
        let dir = tempfile::tempdir().unwrap();
        let mut b = body(3000);
        b[5000] ^= 0x33;
        let raw = dir.path().join("000003.seg");
        let mut file = header(RAW_MAGIC, 777);
        file.extend_from_slice(&b);
        fs::write(&raw, &file).unwrap();
        let sealed = seal_file(&raw).unwrap();
        let f = File::open(&sealed).unwrap();
        let (frames, len) = read_table(&f).unwrap();
        assert_eq!(len, b.len() as u64);
        let mut back = Vec::new();
        for fr in &frames {
            reframe(&decompress(&f, fr).unwrap(), &mut back).unwrap();
        }
        assert_eq!(back, b);
    }

    #[test]
    fn a_sealed_file_with_a_damaged_table_gives_back_its_frames() {
        let dir = tempfile::tempdir().unwrap();
        let b = body(3000);
        let sealed = seal_bytes(42, &b).unwrap();
        let mut damaged = sealed.clone();
        let n = damaged.len();
        damaged[n - 30] ^= 0x11;
        let from = dir.path().join("x.zst.damaged");
        fs::write(&from, &damaged).unwrap();
        let dest = dir.path().join("x.zst");
        let (base, found) = recover(&from, &dest, 0).unwrap();
        assert_eq!(base, 42);
        assert_eq!(found.lost, 1, "only the table and trailer");
        assert_eq!(fs::read(&dest).unwrap(), sealed);
    }
}
