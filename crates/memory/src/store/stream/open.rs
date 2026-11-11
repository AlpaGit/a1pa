//! Opening a log: what a crash or damage left is repaired, and nothing readable is deleted.

use std::collections::{BTreeMap, VecDeque};
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::Path;

use parking_lot::Mutex;

use super::{Repairs, Seg, Stream, open_active, seg_path};
use crate::store::io::read_full_at;
use crate::store::seal::recover;
use crate::store::segment::{
    HEAD, Piece, RAW_MAGIC, ZST_MAGIC, bad, header, pieces, read_head, read_table, repair_head,
};

/// The files of one segment number in a log's folder.
#[derive(Default)]
struct Found {
    raw: bool,
    sealed: bool,
    damaged: bool,
    tmp: bool,
}

/// Where a segment after `prev` starts when its own header can't say.
fn after(prev: Option<&Seg>) -> u64 {
    prev.map_or(0, |s| s.base + s.len)
}

impl Stream {
    /// Opens a log, repairing what a crash or damage left. Nothing readable is ever deleted: a
    /// torn last record is cut, damaged spans are kept and skipped, damaged headers are rewritten
    /// in place, a damaged sealed file is set aside once its readable frames are sealed anew.
    pub fn open(dir: &Path) -> io::Result<(Stream, Repairs)> {
        fs::create_dir_all(dir)?;
        let mut repairs = Repairs::default();
        let mut found: BTreeMap<u32, Found> = BTreeMap::new();
        for entry in fs::read_dir(dir)? {
            let name = entry?.file_name();
            let name = name.to_string_lossy();
            let Some((stem, ext)) = name.split_once('.') else {
                continue;
            };
            let Ok(no) = stem.parse::<u32>() else {
                continue;
            };
            let f = found.entry(no).or_default();
            match ext {
                "seg" => f.raw = true,
                "zst" => f.sealed = true,
                "zst.damaged" => f.damaged = true,
                "zst.tmp" => f.tmp = true,
                _ => {}
            }
        }
        let last_no = found.keys().next_back().copied();
        let mut segs: Vec<Seg> = Vec::new();
        for (&no, f) in &found {
            if f.tmp {
                // A seal or a recovery a crash interrupted: what it came from is still there.
                let _ = fs::remove_file(seg_path(dir, no, "zst.tmp"));
            }
            let hint = after(segs.last());
            let seg = if f.sealed {
                Self::open_sealed(dir, no, f.raw, hint, &mut repairs)
            } else if f.damaged && !f.raw {
                Self::recover(dir, no, hint, &mut repairs)
            } else {
                None
            };
            let seg = match seg {
                Some(seg) => Some(seg),
                None if f.raw && Some(no) != last_no => Self::open_raw(dir, no, hint, &mut repairs),
                None if f.raw => {
                    let (base, len) =
                        Self::check_active(&seg_path(dir, no, "seg"), hint, &mut repairs)?;
                    Some(Seg {
                        no,
                        base,
                        len,
                        frames: None,
                    })
                }
                None => None,
            };
            segs.extend(seg);
        }
        if segs.last().is_none_or(|s| s.frames.is_some()) {
            let no = segs.last().map_or(0, |s| s.no + 1);
            let base = after(segs.last());
            let mut f = File::create(seg_path(dir, no, "seg"))?;
            f.write_all(&header(RAW_MAGIC, base))?;
            segs.push(Seg {
                no,
                base,
                len: 0,
                frames: None,
            });
        }
        let last = segs.last().ok_or_else(|| bad("no segment"))?;
        let active = open_active(&seg_path(dir, last.no, "seg"))?;
        let end = last.base + last.len;
        let stream = Stream {
            dir: dir.to_path_buf(),
            segs,
            active,
            end,
            files: Mutex::new(Vec::new()),
            cache: Mutex::new(VecDeque::new()),
            #[cfg(test)]
            fail_after: None,
        };
        Ok((stream, repairs))
    }

    /// A sealed segment, its header and frame table checked; None: none usable (its raw segment
    /// is used instead, if it remains).
    fn open_sealed(
        dir: &Path,
        no: u32,
        has_raw: bool,
        hint: u64,
        repairs: &mut Repairs,
    ) -> Option<Seg> {
        let path = seg_path(dir, no, "zst");
        let opened = File::open(&path).and_then(|f| {
            let mut head = [0u8; HEAD as usize];
            read_full_at(&f, &mut head, 0)?;
            Ok((read_head(&head, ZST_MAGIC), read_table(&f)?))
        });
        match opened {
            Ok((head, (frames, len))) => {
                if has_raw {
                    // Sealed and verified before its rename: the raw copy is no longer needed.
                    let _ = fs::remove_file(seg_path(dir, no, "seg"));
                }
                let base = match (head.magic_ok, head.base) {
                    (true, Some(base)) => base,
                    (_, base) => {
                        let base = base.unwrap_or(hint);
                        tracing::warn!("rewriting the damaged header of {}", path.display());
                        if let Err(e) = repair_head(&path, ZST_MAGIC, base) {
                            tracing::error!("repairing {}: {e}", path.display());
                        }
                        repairs.headers += 1;
                        repairs.moved |= head.base.is_none();
                        base
                    }
                };
                Some(Seg {
                    no,
                    base,
                    len,
                    frames: Some(frames.into()),
                })
            }
            Err(e) if has_raw => {
                tracing::warn!(
                    "{} is damaged ({e}); its raw segment remains and is used",
                    path.display()
                );
                let _ = fs::remove_file(&path);
                repairs.dropped.push(path);
                None
            }
            Err(e) => {
                tracing::error!(
                    "{} is damaged ({e}): recovering its frames, the file kept aside",
                    path.display()
                );
                let aside = seg_path(dir, no, "zst.damaged");
                if let Err(e) = fs::rename(&path, &aside) {
                    tracing::error!("setting {} aside: {e}", path.display());
                    return None;
                }
                repairs.dropped.push(path);
                Self::recover(dir, no, hint, repairs)
            }
        }
    }

    /// A sealed segment rebuilt from the readable frames of its damaged file (kept aside).
    fn recover(dir: &Path, no: u32, hint: u64, repairs: &mut Repairs) -> Option<Seg> {
        let from = seg_path(dir, no, "zst.damaged");
        let dest = seg_path(dir, no, "zst");
        repairs.moved = true;
        match recover(&from, &dest, hint) {
            Ok((base, found)) => {
                tracing::warn!(
                    "{}: {} frames recovered, {} spans lost",
                    dest.display(),
                    found.frames,
                    found.lost
                );
                let f = File::open(&dest).ok()?;
                let (frames, len) = read_table(&f).ok()?;
                Some(Seg {
                    no,
                    base,
                    len,
                    frames: Some(frames.into()),
                })
            }
            Err(e) => {
                tracing::error!("recovering {}: {e}", from.display());
                None
            }
        }
    }

    /// A raw segment that is not the active one: only its header is read.
    fn open_raw(dir: &Path, no: u32, hint: u64, repairs: &mut Repairs) -> Option<Seg> {
        let path = seg_path(dir, no, "seg");
        let opened = File::open(&path).and_then(|f| {
            let mut head = [0u8; HEAD as usize];
            let got = read_full_at(&f, &mut head, 0)?;
            Ok((read_head(&head[..got], RAW_MAGIC), f.metadata()?.len()))
        });
        let (head, size) = match opened {
            Ok(x) => x,
            Err(e) => {
                tracing::error!("reading {}: {e}", path.display());
                return None;
            }
        };
        let base = match (head.magic_ok, head.base) {
            (true, Some(base)) => base,
            (_, base) => {
                let base = base.unwrap_or(hint);
                tracing::warn!("rewriting the damaged header of {}", path.display());
                if let Err(e) = repair_head(&path, RAW_MAGIC, base) {
                    tracing::error!("repairing {}: {e}", path.display());
                }
                repairs.headers += 1;
                repairs.moved |= head.base.is_none();
                base
            }
        };
        Some(Seg {
            no,
            base,
            len: size.saturating_sub(HEAD),
            frames: None,
        })
    }

    /// The active segment, read whole: its base and its valid length. Only a torn tail (damage
    /// that runs to the end of the file) is cut; damage before it is kept and skipped.
    fn check_active(path: &Path, hint: u64, repairs: &mut Repairs) -> io::Result<(u64, u64)> {
        let bytes = fs::read(path)?;
        let head = read_head(&bytes, RAW_MAGIC);
        let base = match (head.magic_ok, head.base) {
            (true, Some(base)) => base,
            (_, base) => {
                let base = base.unwrap_or(hint);
                tracing::warn!("rewriting the damaged header of {}", path.display());
                if bytes.len() < HEAD as usize {
                    // A segment a crash left before its header was whole: it holds nothing yet.
                    let f = OpenOptions::new().write(true).open(path)?;
                    f.set_len(0)?;
                    drop(f);
                    let mut f = OpenOptions::new().append(true).open(path)?;
                    f.write_all(&header(RAW_MAGIC, base))?;
                    f.sync_data()?;
                    repairs.cut += bytes.len() as u64;
                    repairs.headers += 1;
                    return Ok((base, 0));
                }
                repair_head(path, RAW_MAGIC, base)?;
                repairs.headers += 1;
                repairs.moved |= head.base.is_none();
                base
            }
        };
        let body = &bytes[HEAD as usize..];
        let ps = pieces(body);
        let mut len = body.len();
        if let Some(&Piece::Damaged { at, len: n }) = ps.last()
            && at + n == body.len()
        {
            tracing::warn!("cutting {n} torn bytes at the end of {}", path.display());
            let f = OpenOptions::new().write(true).open(path)?;
            f.set_len(HEAD + at as u64)?;
            f.sync_all()?;
            repairs.cut += n as u64;
            len = at;
        }
        for p in &ps {
            if let &Piece::Damaged { at, len: n } = p
                && at < len
            {
                tracing::warn!(
                    "{}: {n} damaged bytes at {at}, kept and skipped",
                    path.display()
                );
                repairs.damaged += 1;
            }
        }
        Ok((base, len as u64))
    }
}
