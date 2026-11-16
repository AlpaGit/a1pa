//! A CLI's own subagent's thread, kept beside its conversation (docs/STORAGE.md §4, §8): never
//! in the conversation's journal, never read by a model. One file per subagent, written whole when
//! it ends, as one zstd frame (`LEVEL`, with its checksum) of: a magic and a version; its head (when it
//! started and ended, in ms since the epoch, how it ended, what it was asked in a few words, its
//! kind as the CLI names it, the CLI's name); then each entry of its thread as a message record
//! (`MsgRecord`, its index, its kind, its date, its text), a varint length before each. A file of
//! version 1 has no CLI's name: it reads as an empty one.

use std::io;

use alpaa_core::Kind;

use super::record::{MsgRecord, get_varint, put_varint};

const MAGIC: &[u8; 4] = b"A1AG";
/// Its zstd level: written once and never again, a thread is worth the slower level the sealed
/// segments' background work cannot afford (`segment::LEVEL`).
const LEVEL: i32 = 19;
const VERSION: u8 = 3;
/// The largest thread written and read back whole: a thread past it keeps its first entries (one
/// written so is still read), a file that claims more is damage.
const MAX: usize = 256 << 20;

/// How a subagent ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ending {
    /// Its work done.
    Done,
    /// It failed, was stopped, or went with its process.
    Failed,
}

/// What a subagent's file says of it before its thread.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Head {
    pub started: i64,
    pub ended: i64,
    pub ending: Ending,
    pub what: String,
    pub kind: String,
    /// Its CLI's name (`Claude Code`, `Codex`); empty in a file of version 1.
    pub cli: String,
    pub traffic: Vec<alpaa_core::ModelTraffic>,
}

/// One entry of its thread: its kind, its date (ms since the epoch), its text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub kind: Kind,
    pub date: i64,
    pub text: String,
}

/// The plain bytes a listing decodes for a file's head (`head`): its words are a few, a head
/// longer than this is read whole.
const HEAD_READ: usize = 16 << 10;

/// A subagent's file, its bytes on disk: its head and each entry of its thread (its kind, its
/// date, its text), borrowed.
pub fn encode<'a>(
    head: &Head,
    entries: impl IntoIterator<Item = (Kind, i64, &'a str)>,
) -> io::Result<Vec<u8>> {
    // Allocated: the plain bytes, once per subagent, compressed right after.
    let mut plain = Vec::with_capacity(4 << 10);
    plain.extend_from_slice(MAGIC);
    plain.push(VERSION);
    put_varint(&mut plain, head.started.max(0) as u64);
    put_varint(&mut plain, head.ended.max(0) as u64);
    plain.push(match head.ending {
        Ending::Done => 0,
        Ending::Failed => 1,
    });
    for s in [&head.what, &head.kind, &head.cli] {
        put_varint(&mut plain, s.len() as u64);
        plain.extend_from_slice(s.as_bytes());
    }
    put_varint(&mut plain, head.traffic.len() as u64);
    for model in &head.traffic {
        put_varint(&mut plain, model.model.len() as u64);
        plain.extend_from_slice(model.model.as_bytes());
        let t = model.traffic;
        let u = t.usage;
        for n in [
            t.requests,
            t.first,
            t.last,
            t.peak,
            t.incomplete,
            u.input,
            u.cache_read,
            u.cache_write,
            u.output,
        ] {
            put_varint(&mut plain, n);
        }
    }
    // Allocated: one record at a time, in one buffer reused for every entry.
    let mut rec = Vec::new();
    for (i, (kind, date, text)) in entries.into_iter().enumerate() {
        rec.clear();
        MsgRecord::plain_into(&mut rec, i as u64, kind, date, text);
        if plain.len() + rec.len() + 10 > MAX {
            break;
        }
        put_varint(&mut plain, rec.len() as u64);
        plain.extend_from_slice(&rec);
    }
    let mut zstd = zstd::bulk::Compressor::new(LEVEL)?;
    zstd.set_parameter(zstd::zstd_safe::CParameter::ChecksumFlag(true))?;
    zstd.compress(&plain)
}

/// A varint read off the front of `rest`.
fn varint(rest: &mut &[u8]) -> Option<u64> {
    let (v, n) = get_varint(rest).ok()?;
    *rest = &rest[n..];
    Some(v)
}

/// A file's plain bytes, read up to the end of its head: the head, and what follows it.
fn read_head(plain: &[u8]) -> Option<(Head, &[u8])> {
    let rest = plain.strip_prefix(MAGIC.as_slice())?;
    let (&version, mut rest) = rest.split_first()?;
    if !(1..=VERSION).contains(&version) {
        return None;
    }
    let started = i64::try_from(varint(&mut rest)?).ok()?;
    let ended = i64::try_from(varint(&mut rest)?).ok()?;
    let (&ending, mut rest) = rest.split_first()?;
    let string = |rest: &mut &[u8]| -> Option<String> {
        let len = varint(rest)? as usize;
        // Owned: the head keeps its words past the plain bytes.
        let s = std::str::from_utf8(rest.get(..len)?).ok()?.to_string();
        *rest = &rest[len..];
        Some(s)
    };
    let what = string(&mut rest)?;
    let kind = string(&mut rest)?;
    let cli = match version {
        1 => String::new(),
        _ => string(&mut rest)?,
    };
    // Allocated: one small record per model observed; old threads carry none.
    let mut traffic = Vec::new();
    if version >= 3 {
        let count = varint(&mut rest)?;
        // Each model needs a length and nine counters even when its name is empty.
        if count > (rest.len() / 10) as u64 {
            return None;
        }
        for _ in 0..count {
            traffic.push(alpaa_core::ModelTraffic {
                model: string(&mut rest)?,
                traffic: alpaa_core::Traffic {
                    requests: varint(&mut rest)?,
                    first: varint(&mut rest)?,
                    last: varint(&mut rest)?,
                    peak: varint(&mut rest)?,
                    incomplete: varint(&mut rest)?,
                    usage: alpaa_core::Usage {
                        input: varint(&mut rest)?,
                        cache_read: varint(&mut rest)?,
                        cache_write: varint(&mut rest)?,
                        output: varint(&mut rest)?,
                        ..Default::default()
                    },
                },
            });
        }
    }
    let ending = match ending {
        0 => Ending::Done,
        1 => Ending::Failed,
        _ => return None,
    };
    let head = Head {
        started,
        ended,
        ending,
        what,
        kind,
        cli,
        traffic,
    };
    Some((head, rest))
}

/// A subagent's file read back: its head and its thread. None: not one, or damaged.
pub fn decode(bytes: &[u8]) -> Option<(Head, Vec<Entry>)> {
    let size = zstd::zstd_safe::get_frame_content_size(bytes).ok()??;
    if size > MAX as u64 {
        return None;
    }
    let plain = zstd::bulk::decompress(bytes, size as usize).ok()?;
    let (head, mut rest) = read_head(&plain)?;
    // Allocated: the thread read, once per opening.
    let mut entries = Vec::new();
    while !rest.is_empty() {
        let len = varint(&mut rest)? as usize;
        let (index, rec) = MsgRecord::decode(rest.get(..len)?).ok()?;
        if index != entries.len() as u64 {
            return None;
        }
        rest = &rest[len..];
        entries.push(Entry {
            kind: rec.kind,
            date: rec.date,
            text: rec.text,
        });
    }
    Some((head, entries))
}

/// A subagent's file's head alone, for a listing: only the start of the file is read and
/// decoded, as a stream (its checksum, at the frame's end, is checked by `decode`). A head longer
/// than what is read reads the whole file. None: not one, or damaged.
pub fn head(path: &std::path::Path) -> Option<Head> {
    use std::io::Read as _;
    // Allocated: the start of the plain bytes, once per file listed.
    let mut plain = Vec::with_capacity(HEAD_READ);
    zstd::stream::read::Decoder::new(std::fs::File::open(path).ok()?)
        .ok()?
        .take(HEAD_READ as u64)
        .read_to_end(&mut plain)
        .ok()?;
    match read_head(&plain) {
        Some((head, _)) => Some(head),
        None if plain.len() == HEAD_READ => decode(&std::fs::read(path).ok()?).map(|(h, _)| h),
        None => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A thread written and read back as it was, its head alone too; one of version 1 reads with
    /// no CLI's name; a file of other bytes, or of a version to come, is none.
    #[test]
    fn a_subagents_thread_round_trips() {
        let head = Head {
            started: 1_762_550_000_000,
            ended: 1_762_550_009_000,
            ending: Ending::Done,
            what: "Find the parser".into(),
            kind: "Explore".into(),
            cli: "Codex".into(),
            traffic: vec![alpaa_core::ModelTraffic {
                model: "claude-sonnet".into(),
                traffic: alpaa_core::Traffic {
                    requests: 2,
                    first: 1000,
                    last: 1200,
                    peak: 1200,
                    incomplete: 1,
                    usage: alpaa_core::Usage {
                        input: 30,
                        cache_read: 2100,
                        cache_write: 70,
                        output: 50,
                        ..Default::default()
                    },
                },
            }],
        };
        let entries = vec![
            Entry {
                kind: Kind::User,
                date: 1_762_550_000_000,
                text: "Where is the parser?".into(),
            },
            Entry {
                kind: Kind::Tool,
                date: 1_762_550_001_000,
                text: r#"Grep {"pattern":"fn parse"}"#.into(),
            },
            Entry {
                kind: Kind::Agent,
                date: 1_762_550_009_000,
                text: "It is in src/parser.rs.".into(),
            },
        ];
        let bytes = encode(
            &head,
            entries.iter().map(|e| (e.kind, e.date, e.text.as_str())),
        )
        .unwrap();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("toolu_1.zst");
        std::fs::write(&path, &bytes).unwrap();
        assert_eq!(super::head(&path).as_ref(), Some(&head));
        assert_eq!(decode(&bytes), Some((head, entries)));
        assert_eq!(decode(b"not a thread"), None);
        let mut other = zstd::bulk::decompress(&bytes, 1 << 20).unwrap();
        other[4] = 9;
        assert_eq!(decode(&zstd::bulk::compress(&other, 1).unwrap()), None);
        // Version 1: the same head, the CLI's name (its length, 0 here) not written.
        let unnamed = Head {
            cli: String::new(),
            traffic: Vec::new(),
            ..super::head(&path).unwrap()
        };
        let mut v1 = zstd::bulk::decompress(&encode(&unnamed, []).unwrap(), 1 << 20).unwrap();
        v1[4] = 1;
        v1.pop(); // Version 3's empty traffic list.
        let mut v2 = v1.clone();
        v2[4] = 2;
        assert_eq!(
            decode(&zstd::bulk::compress(&v2, 1).unwrap()),
            Some((unnamed.clone(), Vec::new()))
        );
        v1.pop();
        assert_eq!(
            decode(&zstd::bulk::compress(&v1, 1).unwrap()),
            Some((unnamed, Vec::new()))
        );
    }
}
