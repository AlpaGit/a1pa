//! The tally's bytes on disk (docs/STORAGE.md §8, "Relevé de la consommation").
//!
//! A day is one block: `varint day | zstd(names, rows)`, framed as the memory frames its records
//! (`varint length | crc32c | payload`). Its names (conversations, connectors, models, speeds) are
//! listed once, and each row points at them by number: no key is ever repeated. A row is
//! `conversation | connector | model | speed | purpose | input | cache read | cache write | output |
//! micro-USD`, all varints (a conversation or a speed 0: none). A day an agent worked ends with its
//! time: `5 | seconds of each part` (`timing::Part::ALL`'s order), varints too; a day without has
//! none, and a reader that knows no time stops before it; one that knows fewer parts reads its
//! own and leaves the rest. Then each conversation's own share of that time:
//! `count | 5 | (conversation's name | seconds of each part) per conversation`, the conversations
//! in the order of their names' numbers, one whose seconds are all 0 left out; a reader that knows
//! no such share stops before it. Then a day a1pa reviewed agents' work has its reviews:
//! `3 | started | findings | addressed` (`Reviews`), a time or a list it lacks written `0` before
//! them; a reader that knows fewer counts reads its own and leaves the rest. What a later
//! version adds comes after them (`0` for a time or a list a day has none of). A year's file is a
//! header, then its days' blocks in the order they ended; the day under way is the same block
//! alone in `day.bin`.

use std::collections::{BTreeMap, HashMap};

use alpaa_memory::store::record::{framed_len, get_varint, put_varint, unframe};

use super::{DayNo, Key, Purpose, Reviews, Share, Tokens};
use crate::timing::{PARTS, Times};

/// The first bytes of every tally file: what it is, and its version.
pub(super) const MAGIC: &[u8; 8] = b"a1patly\x01";

/// zstd's level for a day's block: a few hundred bytes, written once (once a day for a year's
/// file, a moment for `day.bin`); 9 is the memory's sealing level.
const LEVEL: i32 = 9;

/// One day's counts: what each (conversation, connector, model, speed, purpose) used. Cloned
/// only for a query, which reads today's day outside the tally's lock (a few dozen rows).
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Day {
    pub day: DayNo,
    /// The names its rows point at, each once.
    names: Vec<String>,
    pub(super) rows: HashMap<Key, Share>,
    /// The agents' time that day, by part, in ms (seconds on disk).
    pub(super) time: Times,
    /// Each conversation's share of it, by its name's number (`name`), in ms; ordered, so the
    /// same day writes the same bytes.
    pub(super) convs: BTreeMap<u32, Times>,
    /// The reviews a1pa started that day, their findings, those addressed.
    pub(super) reviews: Reviews,
}

impl Day {
    pub(super) fn new(day: DayNo) -> Day {
        Day {
            day,
            names: Vec::new(),
            rows: HashMap::new(),
            time: Times::default(),
            convs: BTreeMap::new(),
            reviews: Reviews::default(),
        }
    }

    /// The number a name goes by in this day; a new one is listed (a day names a few dozen at
    /// most: a scan costs less than a second map holding every name twice).
    pub(super) fn name(&mut self, name: &str) -> u32 {
        match self.names.iter().position(|n| n == name) {
            Some(i) => i as u32,
            None => {
                // Owned: the day keeps its names until it is written and dropped.
                self.names.push(name.to_string());
                (self.names.len() - 1) as u32
            }
        }
    }

    /// The name number `i` stands for.
    pub(crate) fn named(&self, i: u32) -> &str {
        self.names.get(i as usize).map_or("", String::as_str)
    }

    pub(super) fn is_empty(&self) -> bool {
        self.rows.is_empty()
            && self.time.is_empty()
            && self.convs.is_empty()
            && self.reviews.is_empty()
    }

    /// Its block, framed: rows in a steady order (the same day writes the same bytes).
    pub(super) fn encode(&self) -> Option<Vec<u8>> {
        // Built once per write: a few hundred bytes, then compressed into the block.
        let mut raw = Vec::with_capacity(64 + self.rows.len() * 20);
        put_varint(&mut raw, self.names.len() as u64);
        for n in &self.names {
            put_varint(&mut raw, n.len() as u64);
            raw.extend_from_slice(n.as_bytes());
        }
        // Sorted by key, borrowed: the map's order changes from one run to the next.
        let mut rows: Vec<(&Key, &Share)> = self.rows.iter().collect();
        rows.sort_by_key(|(k, _)| **k);
        put_varint(&mut raw, rows.len() as u64);
        for (k, s) in rows {
            for v in [
                u64::from(k.conversation),
                u64::from(k.connector),
                u64::from(k.model),
                u64::from(k.speed),
                k.purpose as u64,
                s.tokens.input,
                s.tokens.cache_read,
                s.tokens.cache_write,
                s.tokens.output,
                s.micros,
            ] {
                put_varint(&mut raw, v);
            }
        }
        let secs = |ms: u64| ms.saturating_add(500) / 1000;
        // Borrowed: the conversations whose share is a second or more, in their names' order.
        let convs: Vec<(&u32, &Times)> = self
            .convs
            .iter()
            .filter(|(_, t)| t.0.iter().any(|ms| secs(*ms) > 0))
            .collect();
        let reviews = !self.reviews.is_empty();
        if !self.time.is_empty() || !convs.is_empty() {
            put_varint(&mut raw, PARTS as u64);
            for ms in self.time.0 {
                put_varint(&mut raw, secs(ms));
            }
        } else if reviews {
            // No time: a time of no parts, for the reviews after it.
            put_varint(&mut raw, 0);
        }
        if reviews && convs.is_empty() {
            // No conversation's share: a list of none.
            put_varint(&mut raw, 0);
        }
        if !convs.is_empty() {
            put_varint(&mut raw, convs.len() as u64);
            put_varint(&mut raw, PARTS as u64);
            for (name, t) in convs {
                put_varint(&mut raw, u64::from(*name));
                for ms in t.0 {
                    put_varint(&mut raw, secs(ms));
                }
            }
        }
        if reviews {
            let fields = self.reviews.fields();
            put_varint(&mut raw, fields.len() as u64);
            for v in fields {
                put_varint(&mut raw, v);
            }
        }
        // zstd fails only for want of memory: said, and the day kept to be written later.
        let packed = zstd::bulk::compress(&raw, LEVEL)
            .inspect_err(|e| tracing::warn!("tally: compressing a day: {e}"))
            .ok()?;
        // The payload, then its frame: two buffers of the block's size, once per write.
        let mut payload = Vec::with_capacity(packed.len() + 5);
        put_varint(&mut payload, u64::try_from(self.day).unwrap_or(0));
        payload.extend_from_slice(&packed);
        let mut out = Vec::with_capacity(payload.len() + 9);
        alpaa_memory::store::record::frame(&payload, &mut out);
        Some(out)
    }

    /// A day from its block's payload (what `unframe` gives); None: not a day of ours.
    fn decode(payload: &[u8]) -> Option<Day> {
        let (day, n) = get_varint(payload).ok()?;
        let raw = zstd::stream::decode_all(payload.get(n..)?).ok()?;
        let mut r = Cursor { buf: &raw, at: 0 };
        let count = r.varint()? as usize;
        // At most what the bytes can hold: a broken count never asks for more memory.
        let mut names = Vec::with_capacity(count.min(raw.len()));
        for _ in 0..count {
            let len = r.varint()? as usize;
            let bytes = r.take(len)?;
            // Owned: the day keeps its names past the decoded buffer.
            names.push(String::from_utf8(bytes.to_vec()).ok()?);
        }
        let count = r.varint()? as usize;
        let mut rows = HashMap::with_capacity(count.min(raw.len() / 10));
        for _ in 0..count {
            let mut v = [0u64; 10];
            for x in &mut v {
                *x = r.varint()?;
            }
            let key = Key {
                conversation: u32::try_from(v[0]).ok()?,
                connector: u32::try_from(v[1]).ok()?,
                model: u32::try_from(v[2]).ok()?,
                speed: u32::try_from(v[3]).ok()?,
                purpose: Purpose::from_u64(v[4])?,
            };
            let share = Share {
                tokens: Tokens {
                    input: v[5],
                    cache_read: v[6],
                    cache_write: v[7],
                    output: v[8],
                },
                micros: v[9],
            };
            // Old records with different auxiliary tags can now share a key.
            rows.entry(key).or_insert_with(Share::default).add(share);
        }
        // The time, if the day has one: the parts this version knows, a later one's after them
        // read and left.
        let mut time = Times::default();
        if r.at < raw.len() {
            time = r.times()?;
        }
        // Each conversation's share, if the day has one, for a conversation its names list.
        let mut convs = BTreeMap::new();
        if r.at < raw.len() {
            let count = r.varint()?;
            // A list of none (`0`, what a later version writes for a day without) ends there.
            let parts = if count > 0 { r.varint()? } else { 0 };
            for _ in 0..count {
                let name = u32::try_from(r.varint()?).ok()?;
                let t = r.times_of(parts)?;
                if (name as usize) < names.len() {
                    convs.insert(name, t);
                }
            }
        }
        // The reviews, if the day has any: the counts this version knows, a later one's left.
        // Bytes it cannot read there cost the reviews alone, never the day.
        let mut reviews = Reviews::default();
        if r.at < raw.len()
            && let Some(fields) = r.varint()
        {
            for k in 0..fields {
                let Some(v) = r.varint() else {
                    break;
                };
                reviews.set(k, v);
            }
        }
        Some(Day {
            day: DayNo::try_from(day).ok()?,
            names,
            rows,
            time,
            convs,
            reviews,
        })
    }
}

/// A cursor over a day's decompressed bytes.
struct Cursor<'a> {
    buf: &'a [u8],
    at: usize,
}

impl<'a> Cursor<'a> {
    fn varint(&mut self) -> Option<u64> {
        let (v, n) = get_varint(self.buf.get(self.at..)?).ok()?;
        self.at += n;
        Some(v)
    }

    /// A time: its count of parts, then the seconds of each.
    fn times(&mut self) -> Option<Times> {
        let parts = self.varint()?;
        self.times_of(parts)
    }

    /// The seconds of `parts` parts: those this version knows, a later one's after them read and
    /// left.
    fn times_of(&mut self, parts: u64) -> Option<Times> {
        let mut time = Times::default();
        for k in 0..parts {
            let secs = self.varint()?;
            if let Some(t) = time.0.get_mut(k as usize) {
                *t = secs.saturating_mul(1000);
            }
        }
        Some(time)
    }

    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let end = self.at.checked_add(n)?;
        let out = self.buf.get(self.at..end)?;
        self.at = end;
        Some(out)
    }
}

/// What a year's file holds: its days, in the order they ended, and the length of its bytes up
/// to the end of the last whole block (what a torn tail is cut back to before the next append).
pub(super) struct Read {
    pub days: Vec<Day>,
    pub whole: u64,
}

/// The days of a tally file's bytes (a year's, or `day.bin`). A block whose bytes went bad is
/// skipped, and the next whole block is found again byte by byte: one damaged day costs that
/// day, never the days after it. Bytes after the last whole block are a torn tail.
pub(super) fn read(bytes: &[u8]) -> Read {
    let mut days = Vec::new();
    if bytes.get(..MAGIC.len()) != Some(MAGIC.as_slice()) {
        return Read { days, whole: 0 };
    }
    let mut at = MAGIC.len();
    let mut whole = at;
    while at < bytes.len() {
        let rest = &bytes[at..];
        match unframe(rest)
            .ok()
            .and_then(|(p, n)| Day::decode(p).map(|d| (d, n)))
        {
            Some((day, n)) => {
                days.push(day);
                at += n;
                whole = at;
            }
            None => {
                // A block that declares a length it has room for, and whose next bytes start a
                // whole block: skipped as a whole. Else one byte further, until one is found.
                at += match framed_len(rest) {
                    Some(n) if starts_block(&bytes[at + n..]) => n,
                    _ => 1,
                };
            }
        }
    }
    Read {
        days,
        whole: whole as u64,
    }
}

/// Whether `bytes` is empty or starts with a whole block of ours.
fn starts_block(bytes: &[u8]) -> bool {
    bytes.is_empty()
        || unframe(bytes)
            .ok()
            .is_some_and(|(p, _)| Day::decode(p).is_some())
}
