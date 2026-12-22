//! A conversation's messages, streamed from its journal to one JSON object a line: a frame of
//! the journal and one message are in memory at a time.

use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};

use alpaa_memory::store::{MsgRecord, count_in, messages_forth};
use alpaa_memory::text::LOST;
use serde::Serialize;

use crate::command_line::offline::past_parent;
use crate::config::Paths;
use crate::conversations::Meta;

/// zstd's level for the files: read once or twice, then deleted.
const LEVEL: i32 = 3;

/// One message, as a line of the file.
#[derive(Serialize)]
struct Line<'a> {
    i: u64,
    kind: &'static str,
    /// Milliseconds since the Unix epoch.
    at: i64,
    text: &'a str,
    /// The pictures it holds: files of the header's `files` folder.
    #[serde(skip_serializing_if = "<[String]>::is_empty")]
    images: &'a [String],
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    imported: bool,
}

/// Pages that do not read on the disk, said in their place.
#[derive(Serialize)]
struct Gap {
    i: u64,
    lost: u64,
}

/// What a conversation's file holds.
#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct Said {
    pub pages: u64,
    pub messages: u64,
}

/// One journal a conversation reads: its folder, the id of its first page, and where the next
/// one takes over (`u64::MAX` for the conversation's own).
struct Part {
    dir: PathBuf,
    first: u64,
    end: u64,
}

/// The journals of `meta`, the oldest past first: a branch reads what came before its cut in its
/// parent's, and so on up (docs/STORAGE.md §3.7).
fn parts(paths: &Paths, meta: &Meta) -> Vec<Part> {
    // Allocated: one part per branch of a branch, once per conversation.
    let mut parts = Vec::new();
    let mut dir = paths.conversations().join(&meta.id);
    let mut end = u64::MAX;
    loop {
        let cut = cut_of(&dir);
        let up = match cut {
            Some(cut) if cut > 0 => past_parent(&dir).map(|p| (cut, p.id)),
            _ => None,
        };
        parts.push(Part {
            dir,
            first: cut.unwrap_or(0),
            end,
        });
        // More parts than a chain of branches could have: a damaged meta names its own child.
        let Some((cut, id)) = up.filter(|_| parts.len() < 1000) else {
            break;
        };
        dir = paths.conversations().join(id);
        end = cut.min(end);
    }
    parts.reverse();
    parts
}

/// Where the journal in `dir` starts in its parent's; None: it holds its whole past. A branch
/// never opened has no journal yet: its past is its parent's up to where it was cut.
fn cut_of(dir: &Path) -> Option<u64> {
    match alpaa_memory::base_of(dir).ok().flatten() {
        Some(cut) => Some(cut),
        None if !dir.join("main").exists() => past_parent(dir).map(|p| p.at),
        None => None,
    }
}

/// The pages `meta`'s journal holds, without reading one; None: not known before reading it.
pub(super) fn pages(paths: &Paths, meta: &Meta) -> Option<u64> {
    let dir = paths.conversations().join(&meta.id);
    match (cut_of(&dir), count_in(&dir)) {
        (cut, Some(own)) => Some(cut.unwrap_or(0) + own),
        (cut, None) if !dir.join("main").exists() => Some(cut.unwrap_or(0)),
        _ => None,
    }
}

/// Writes every message of `meta`'s conversation to `out`.
pub(super) fn write(paths: &Paths, meta: &Meta, out: &mut std::fs::File) -> std::io::Result<Said> {
    let mut packed = zstd::stream::write::Encoder::new(out, LEVEL)?;
    packed.include_checksum(true)?;
    // serde writes a few bytes at a time: gathered before the encoder.
    let mut lines = Lines {
        out: BufWriter::with_capacity(64 << 10, packed),
        next: 0,
        open: None,
        said: Said::default(),
        failed: None,
    };
    for part in parts(paths, meta) {
        let read = messages_forth(&part.dir, |i, rec| {
            let i = part.first.saturating_add(i);
            if i < part.end {
                lines.page(i, rec);
            }
        });
        match read {
            Ok(_) => {}
            // No journal yet: a conversation that never held a message.
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(e),
        }
        // What the end of a parent's journal no longer has is a gap like another.
        if part.end != u64::MAX {
            lines.gap_to(part.end);
        }
    }
    lines.end()
}

/// A message whose pages are being joined.
struct Open {
    i: u64,
    rec: MsgRecord,
}

struct Lines<W: Write> {
    out: W,
    /// The page expected next.
    next: u64,
    open: Option<Open>,
    said: Said,
    /// The first write that failed: nothing is written after it.
    failed: Option<std::io::Error>,
}

impl<W: Write> Lines<W> {
    fn page(&mut self, i: u64, rec: MsgRecord) {
        // Logged twice: said already.
        if i < self.next {
            return;
        }
        self.gap_to(i);
        self.next = i + 1;
        let more = rec.more;
        match &mut self.open {
            Some(open) => {
                open.rec.text.push_str(&rec.text);
                open.rec.images.extend(rec.images);
            }
            None => self.open = Some(Open { i, rec }),
        }
        if !more {
            self.close();
        }
    }

    /// The pages from the one expected to `i` do not read: said, after what the message they
    /// cut had said so far.
    fn gap_to(&mut self, i: u64) {
        let lost = i.saturating_sub(self.next);
        if lost == 0 {
            return;
        }
        if let Some(open) = &mut self.open {
            open.rec.text.push_str(LOST);
            self.close();
        }
        self.line(&Gap { i: self.next, lost });
        self.next = i;
        self.said.pages = i;
    }

    /// The message at hand is whole: written.
    fn close(&mut self) {
        let Some(Open { i, rec }) = self.open.take() else {
            return;
        };
        // Allocated: a picture's name, for the few messages that hold one.
        let images: Vec<String> = rec.images.iter().map(crate::export::hex).collect();
        self.line(&Line {
            i,
            kind: rec.kind.tag(),
            at: rec.date,
            text: &rec.text,
            images: &images,
            imported: rec.imported,
        });
        self.said.messages += 1;
        self.said.pages = self.next;
    }

    fn line(&mut self, line: &impl Serialize) {
        if self.failed.is_some() {
            return;
        }
        let wrote = serde_json::to_writer(&mut self.out, line)
            .map_err(std::io::Error::from)
            .and_then(|()| self.out.write_all(b"\n"));
        self.failed = wrote.err();
    }
}

impl<W: Write> Lines<BufWriter<zstd::stream::write::Encoder<'_, W>>> {
    /// Ends the file. A message whose last page is not logged yet (its turn is at work) is for
    /// the next export: `Said::pages` stops before it.
    fn end(self) -> std::io::Result<Said> {
        if let Some(e) = self.failed {
            return Err(e);
        }
        let packed = self.out.into_inner().map_err(|e| e.into_error())?;
        packed.finish()?.flush()?;
        Ok(self.said)
    }
}
