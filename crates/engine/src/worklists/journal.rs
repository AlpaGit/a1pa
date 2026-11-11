//! A work list's events on disk (docs/STORAGE.md §8, "Chantiers").
//!
//! One file per list, `<data>/worklists/<list id>.wl`: a header (`a1pawl`, then its version: 8
//! bytes), then each event framed as the memory frames its records (`varint length | crc32c |
//! payload`), appended as it happens and never rewritten. A payload is `u8 packing | body`: 0, the
//! body as it is; 1, the body compressed by zstd (level 9), kept only when it saves a quarter of it
//! (a short event stays raw: zstd's own frame would cost more than it saves). A body is an event
//! (`event`). The list is its events replayed in order:
//! a damaged event costs that event (the next whole one is found byte by byte), a torn tail is cut
//! before the next append, and a file that is not ours from its header is put aside, never written
//! over.

use std::io::{Seek, Write};
use std::path::PathBuf;
use std::sync::Arc;

use alpaa_memory::store::record::{frame, unframe};

pub(crate) use super::event::Event;

/// The first bytes of every list's file: what it is, and its version.
pub(super) const MAGIC: &[u8; 8] = b"a1pawl\x00\x01";

/// The header's name, before its version.
const NAME: usize = 6;

/// zstd's level for an event's body: written once, read at each start; 9 is the memory's
/// sealing level.
const LEVEL: i32 = 9;

/// A body shorter than this stays raw: zstd's frame alone is a dozen bytes.
const PACK_FROM: usize = 96;

/// Event `ev` at `at`, framed as it goes to the file: packed when that saves a quarter.
pub(super) fn encode(ev: &Event, at: i64) -> Vec<u8> {
    let body = ev.body(at);
    let packed = (body.len() >= PACK_FROM)
        .then(|| zstd::bulk::compress(&body, LEVEL).ok())
        .flatten()
        .filter(|p| p.len() * 4 <= body.len() * 3);
    // The payload, then its frame: once per event.
    let mut payload = Vec::with_capacity(body.len() + 1);
    match packed {
        Some(p) => {
            payload.push(1);
            payload.extend_from_slice(&p);
        }
        None => {
            payload.push(0);
            payload.extend_from_slice(&body);
        }
    }
    let mut out = Vec::with_capacity(payload.len() + 9);
    frame(&payload, &mut out);
    out
}

/// The event a payload holds (what `unframe` gives).
fn decode(payload: &[u8]) -> Option<(i64, Event)> {
    let (&packing, rest) = payload.split_first()?;
    match packing {
        0 => Event::read(rest),
        1 => Event::read(&zstd::stream::decode_all(rest).ok()?),
        _ => None,
    }
}

/// What a list's file holds: its events in order, with when each happened, and the length of its
/// bytes up to the end of the last whole event (where a torn tail is cut before the next append).
pub(super) struct Read {
    pub events: Vec<(i64, Event)>,
    pub whole: u64,
    /// Not ours from its first bytes: put aside rather than appended to.
    pub foreign: bool,
    /// Ours, from a later version: left as it is, and not shown.
    pub later: bool,
}

/// The events of a list's file's bytes. An event whose bytes went bad is skipped, and the next
/// whole one found again byte by byte; bytes after the last whole event are a torn tail.
pub(super) fn read(bytes: &[u8]) -> Read {
    let mut events = Vec::new();
    if bytes.get(..MAGIC.len()) != Some(MAGIC.as_slice()) {
        // Ours from a later version (the same name, another version): left as it is, unread.
        let later = bytes.get(..NAME) == Some(&MAGIC[..NAME])
            && bytes.get(NAME..MAGIC.len()) > Some(&MAGIC[NAME..]);
        return Read {
            events,
            whole: 0,
            foreign: !bytes.is_empty() && !later,
            later,
        };
    }
    let mut at = MAGIC.len();
    let mut whole = at;
    while at < bytes.len() {
        let rest = &bytes[at..];
        match unframe(rest)
            .ok()
            .and_then(|(p, n)| decode(p).map(|e| (e, n)))
        {
            Some((ev, n)) => {
                events.push(ev);
                at += n;
                whole = at;
            }
            None => match unframe(rest) {
                // Its checksum holds but this version does not read it (a later version's
                // event): stepped over whole, and kept (never cut).
                Ok((payload, n)) if !payload.is_empty() => {
                    at += n;
                    whole = at;
                }
                // Damage, or zeros a crash left (they frame themselves as an empty record): one
                // byte further, until a whole event is found again.
                _ => at += 1,
            },
        }
    }
    Read {
        events,
        whole: whole as u64,
        foreign: false,
        later: false,
    }
}

/// A list's file open for appends: its handle for flushes, and where its whole events end.
pub(super) struct File {
    path: PathBuf,
    /// Flushes through a handle of its own (`flusher`): on Windows, a flush through the
    /// appending handle makes each append wait.
    sync: Option<Arc<std::fs::File>>,
    whole: u64,
}

impl File {
    /// The file at `path`, as `read` found it (`whole`: where its whole events end).
    pub(super) fn at(path: PathBuf, whole: u64) -> File {
        File {
            path,
            sync: None,
            whole,
        }
    }

    /// Appends framed events (`encode`'s) in one write: at once in the system's cache, made
    /// durable by the next batch of the memory's flusher. A torn tail is cut first.
    pub(super) fn append(&mut self, framed: &[u8]) -> std::io::Result<()> {
        if let Some(dir) = self.path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        // Read and write, not append: a file opened to append cannot be cut on Windows.
        let mut f = std::fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(&self.path)?;
        let len = f.metadata()?.len();
        if self.whole < len {
            f.set_len(self.whole)?;
        }
        f.seek(std::io::SeekFrom::Start(self.whole))?;
        if self.whole == 0 {
            f.write_all(MAGIC)?;
            self.whole = MAGIC.len() as u64;
        }
        if let Err(e) = f.write_all(framed) {
            // Undone: no event ever sits after half of another.
            let _ = f.set_len(self.whole);
            return Err(e);
        }
        self.whole += framed.len() as u64;
        let sync = match &self.sync {
            Some(s) => Arc::clone(s),
            None => {
                // Shared with the flusher, which syncs it with the next batch.
                let s = Arc::new(std::fs::OpenOptions::new().write(true).open(&self.path)?);
                self.sync = Some(Arc::clone(&s));
                s
            }
        };
        alpaa_memory::store::flusher().mark(&sync);
        Ok(())
    }

    /// The bytes of the file on disk (the measures).
    #[cfg(test)]
    pub(super) fn len(&self) -> u64 {
        self.whole
    }
}
