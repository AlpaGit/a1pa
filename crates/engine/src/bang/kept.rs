//! What a command's output keeps: its head and its end in memory, the characters dropped between
//! them counted (the message cuts it to `alpaa_memory::text::CAP`); and, once it is longer than a
//! message keeps, the output itself written to a scratch file of the store as it comes, kept by
//! its content when the message cuts it (docs/MEMORY.md §7.13). That file has a ceiling: its first
//! `EACH` bytes and its last `EACH` bytes, the last written to a ring file on the disk as they come
//! (never held in memory), the middle counted and said.

use std::collections::VecDeque;
use std::fs::File;
use std::io::{self, BufWriter, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use sha2::Digest as _;

/// The bytes of an output kept from its start and from its end: far more than the head and tail
/// a message keeps of it (`alpaa_memory::text::CAP` characters in all).
const HEAD_BYTES: usize = 256 * 1024;
const TAIL_BYTES: usize = 256 * 1024;
/// The bytes of its end the front ends read while it runs.
const SHOWN_BYTES: usize = 8 * 1024;
/// The bytes a kept output keeps from its start, and as many from its end: 64 MB in all (the
/// user's ceiling, 2026-11-12; a MB of 2^20 bytes, as the interfaces count it), the middle left
/// out and counted.
pub(super) const EACH: u64 = 32 * 1024 * 1024;

/// An output's head, its end, and the characters dropped between them; and, once it is longer
/// than a message keeps, the output written as it comes aside (`Aside`), kept by its content if
/// the message cuts it.
pub(super) struct Kept {
    head: Vec<u8>,
    tail: VecDeque<u8>,
    cut: u64,
    /// Where the output goes past `CAP` bytes; None: nowhere (a test's), or taken to be kept.
    spill: Option<PathBuf>,
    /// The bytes kept from the start, and as many from the end (`EACH`).
    each: u64,
    /// The output written aside; None until it passes `CAP` bytes, and once a write failed.
    aside: Option<Aside>,
    /// Its bytes so far, and whether writing them failed (said once in the log).
    seen: u64,
    failed: bool,
}

impl Default for Kept {
    fn default() -> Kept {
        Kept {
            head: Vec::new(),
            tail: VecDeque::new(),
            cut: 0,
            spill: None,
            each: EACH,
            aside: None,
            seen: 0,
            failed: false,
        }
    }
}

/// An output written aside: a scratch file of the store with its first `each` bytes, hashed as
/// they are written (kept, the file only takes its id), and a ring file beside it with its last
/// `each` bytes. Taken out of its command (`Kept::take_aside`), it is kept without holding it.
pub(super) struct Aside {
    path: PathBuf,
    file: BufWriter<File>,
    hash: sha2::Sha256,
    each: u64,
    /// The bytes written to the file, at most `each`.
    filed: u64,
    /// The output past the file's `each` bytes, written in turn over its last `each` bytes, with
    /// its path; None while the output fits the file.
    ring: Option<(BufWriter<File>, PathBuf)>,
    /// The bytes sent to the ring so far.
    ringed: u64,
}

/// An output kept in the store: how a message names it (`files/<id>.txt`), and the bytes left
/// out of its middle past the ceiling (0: kept whole).
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Stored {
    pub link: String,
    pub left_out: u64,
}

impl Kept {
    /// An output written to `spill` once it passes what a message keeps.
    pub(super) fn spilling_to(spill: PathBuf) -> Kept {
        Kept {
            spill: Some(spill),
            ..Kept::default()
        }
    }

    /// `spilling_to`, keeping `each` bytes from the start and from the end rather than `EACH`:
    /// the ceiling met without writing 64 MB.
    #[cfg(test)]
    pub(super) fn spilling_within(spill: PathBuf, each: u64) -> Kept {
        Kept {
            each,
            ..Kept::spilling_to(spill)
        }
    }

    pub(super) fn add(&mut self, mut more: &[u8]) {
        self.spill_more(more);
        if self.head.len() < HEAD_BYTES {
            let take = more.len().min(HEAD_BYTES - self.head.len());
            self.head.extend_from_slice(&more[..take]);
            more = &more[take..];
        }
        self.tail.extend(more);
        if self.tail.len() > TAIL_BYTES {
            let over = self.tail.len() - TAIL_BYTES;
            // Counted as characters: each byte that starts one.
            let dropped = self.tail.drain(..over).filter(|b| b & 0xC0 != 0x80).count();
            self.cut += dropped as u64;
        }
    }

    /// `more` written aside: from the moment the output passes `CAP` bytes (no byte has left the
    /// head yet: it holds far more), then each piece as it comes.
    fn spill_more(&mut self, more: &[u8]) {
        self.seen += more.len() as u64;
        if self.failed || self.seen <= alpaa_memory::text::CAP as u64 {
            return;
        }
        let written = if let Some(aside) = &mut self.aside {
            aside.write(more)
        } else if let Some(path) = &self.spill {
            let (a, b) = self.tail.as_slices();
            Aside::start(path, self.each, &[&self.head[..], a, b, more]).map(|aside| {
                self.aside = Some(aside);
            })
        } else {
            return;
        };
        if let Err(e) = written {
            tracing::warn!("a command's whole output could not be written aside: {e}");
            self.failed = true;
            if let Some(aside) = self.aside.take() {
                aside.discard();
            }
        }
    }

    /// The output written aside, taken to be kept or removed (`Aside::keep`) out of the
    /// command's lock: a front end reading its end meanwhile never waits on the copy. None:
    /// nothing was written aside (a short output, a write that failed).
    pub(super) fn take_aside(&mut self) -> Option<Aside> {
        self.spill = None;
        self.aside.take()
    }

    /// `take_aside`, then `Aside::keep`, at once.
    #[cfg(test)]
    pub(super) fn keep(&mut self, store: &crate::files::Store, cut: bool) -> Option<Stored> {
        self.take_aside()?.keep(store, cut)
    }

    /// The output a message keeps: its escape sequences gone, cut to its head and its tail
    /// (docs/MEMORY.md §2.5), the characters dropped in the middle counted in the note; and
    /// whether it was cut.
    pub(super) fn text(&self) -> (String, bool) {
        let plain = |bytes: &[u8]| alpaa_connectors::plain_output(&String::from_utf8_lossy(bytes));
        // Allocated: the end made one slice, once at the end.
        let tail: Vec<u8> = self.tail.iter().copied().collect();
        if self.cut == 0 {
            // Allocated: as above, the whole output once.
            let mut all = self.head.clone();
            all.extend_from_slice(&tail);
            let all = plain(&all);
            let cut = all.chars().count() > alpaa_memory::text::CAP;
            return (alpaa_memory::text::clip_output(&all), cut);
        }
        let (head, tail) = (plain(&self.head), plain(&tail));
        let cap = alpaa_memory::text::CAP;
        let head_text: String = head.chars().take(cap / 2).collect();
        let tail_count = tail.chars().count();
        let keep_tail = (cap / 2 - 64).min(tail_count);
        let tail_text: String = tail.chars().skip(tail_count - keep_tail).collect();
        let total = head.chars().count() as u64 + self.cut + tail_count as u64;
        let kept = (head_text.chars().count() + keep_tail) as u64;
        // Allocated: the message's output, once.
        let text = format!(
            "{head_text}\n[... {} characters cut ...]\n{tail_text}",
            total - kept
        );
        (text, true)
    }

    /// The end the front ends show while it runs, its escape sequences gone: its last
    /// `SHOWN_BYTES`, from the tail, else from the head's end before it.
    pub(super) fn shown(&self) -> String {
        let from_tail = self.tail.len().saturating_sub(SHOWN_BYTES);
        let from_head = self
            .head
            .len()
            .saturating_sub(SHOWN_BYTES - (self.tail.len() - from_tail));
        // Allocated: a few kilobytes at most, once per read (a front end reads each second).
        let mut end = self.head[from_head..].to_vec();
        end.extend(self.tail.range(from_tail..));
        alpaa_connectors::plain_output(&String::from_utf8_lossy(&end))
    }
}

impl Aside {
    /// The scratch file at `path` started with `parts` (the head, the bytes that went past it,
    /// then the piece that passed `CAP`). Failed, nothing of it stays.
    fn start(path: &Path, each: u64, parts: &[&[u8]]) -> io::Result<Aside> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let mut aside = Aside {
            // Owned: the scratch file's path, once per output that passes `CAP`.
            path: path.to_path_buf(),
            // Allocated: the writer's buffer, as above.
            file: BufWriter::new(File::create(path)?),
            hash: sha2::Sha256::new(),
            each,
            filed: 0,
            ring: None,
            ringed: 0,
        };
        match parts.iter().try_for_each(|part| aside.write(part)) {
            Ok(()) => Ok(aside),
            Err(e) => {
                aside.discard();
                Err(e)
            }
        }
    }

    /// `part` written: to the file up to its `each` bytes, the rest to the ring.
    fn write(&mut self, part: &[u8]) -> io::Result<()> {
        let room = self.each.saturating_sub(self.filed);
        let (filed, ringed) = part.split_at(part.len().min(room as usize));
        if !filed.is_empty() {
            self.hash.update(filed);
            self.file.write_all(filed)?;
            self.filed += filed.len() as u64;
        }
        if ringed.is_empty() {
            return Ok(());
        }
        let ring = match &mut self.ring {
            Some((ring, _)) => ring,
            None => {
                let path = ring_path(&self.path);
                // Read back at the end (`ring_copy`): opened for both.
                let file = std::fs::OpenOptions::new()
                    .read(true)
                    .write(true)
                    .create(true)
                    .truncate(true)
                    .open(&path)?;
                // Allocated: the ring's writer buffer, once per output past the ceiling's half.
                &mut self.ring.insert((BufWriter::new(file), path)).0
            }
        };
        ring_write(ring, self.ringed, self.each, ringed)?;
        self.ringed += ringed.len() as u64;
        Ok(())
    }

    /// Kept in `store` by its content when the message cut the output (`cut`), named as a
    /// message names a file (`files/<id>.txt`): the scratch file, already in the store's folder
    /// and hashed as it was written, takes its id (a rename, never a copy) once the ring's bytes
    /// follow it, after a line that counts the middle when the output passed the ceiling;
    /// otherwise both go.
    pub(super) fn keep(self, store: &crate::files::Store, cut: bool) -> Option<Stored> {
        if !cut {
            self.discard();
            return None;
        }
        let Aside {
            path,
            mut file,
            mut hash,
            each,
            ring,
            ringed,
            ..
        } = self;
        let left_out = ringed.saturating_sub(each);
        let (ring, ring_at) = ring.unzip();
        let done = (|| {
            if let Some(ring) = ring {
                // Its buffer written out: the copy reads the file.
                let mut ring = ring.into_inner().map_err(io::IntoInnerError::into_error)?;
                if left_out > 0 {
                    // Allocated: one short line, once.
                    let note = format!("\n[... {left_out} bytes left out ...]\n");
                    hash.update(note.as_bytes());
                    file.write_all(note.as_bytes())?;
                }
                let held = ringed.min(each);
                let oldest = if left_out > 0 { ringed % each } else { 0 };
                ring_copy(&mut ring, oldest, held, each, &mut file, &mut hash)?;
            }
            file.flush()?;
            file.get_ref().sync_data()
        })();
        drop(file);
        if let Some(at) = &ring_at {
            let _ = std::fs::remove_file(at);
        }
        let mut id = [0; 16];
        id.copy_from_slice(&hash.finalize()[..16]);
        let kept = done
            .and_then(|()| store.adopt(&path, &id))
            .map_err(|e| tracing::warn!("a command's whole output was not kept: {e}"))
            .ok()
            .map(|hex| Stored {
                link: store.link(&hex, Some("txt")),
                left_out,
            });
        if kept.is_none() {
            let _ = std::fs::remove_file(&path);
        }
        kept
    }

    /// Its files removed: the output is not kept. Their writers let go without writing out what
    /// they still hold (`into_parts`): the files go anyway.
    fn discard(self) {
        let Aside {
            path, file, ring, ..
        } = self;
        drop(file.into_parts());
        let _ = std::fs::remove_file(&path);
        if let Some((ring, at)) = ring {
            drop(ring.into_parts());
            let _ = std::fs::remove_file(at);
        }
    }
}

/// The ring file beside a scratch file: its name and `.t`, a scratch name still (the store's
/// sweep takes it after a crash). Allocated: a path, once per output past the ceiling's half.
fn ring_path(spill: &Path) -> PathBuf {
    let mut name = spill.as_os_str().to_owned();
    name.push(".t");
    PathBuf::from(name)
}

/// `bytes` written to `ring` as the output's bytes from `at` on, over a ring of `each` bytes:
/// they follow on from the last write, the only seek is around the ring.
fn ring_write(ring: &mut BufWriter<File>, at: u64, each: u64, mut bytes: &[u8]) -> io::Result<()> {
    let mut pos = at % each;
    while !bytes.is_empty() {
        let n = bytes.len().min((each - pos) as usize);
        ring.write_all(&bytes[..n])?;
        bytes = &bytes[n..];
        pos += n as u64;
        if pos == each {
            pos = 0;
            ring.seek(SeekFrom::Start(0))?;
        }
    }
    Ok(())
}

/// The `held` bytes of `ring` from `oldest` on, around its `each` bytes, appended to `file` and
/// to its hash, a buffer at a time.
fn ring_copy(
    ring: &mut File,
    oldest: u64,
    held: u64,
    each: u64,
    file: &mut BufWriter<File>,
    hash: &mut sha2::Sha256,
) -> io::Result<()> {
    // Allocated: one buffer for the copy, never the ring whole.
    let mut buf = vec![0; 64 * 1024];
    let (mut pos, mut left) = (oldest, held);
    ring.seek(SeekFrom::Start(pos))?;
    while left > 0 {
        let n = (buf.len() as u64).min(left).min(each - pos) as usize;
        ring.read_exact(&mut buf[..n])?;
        hash.update(&buf[..n]);
        file.write_all(&buf[..n])?;
        left -= n as u64;
        pos += n as u64;
        if pos == each {
            pos = 0;
            ring.seek(SeekFrom::Start(0))?;
        }
    }
    Ok(())
}
