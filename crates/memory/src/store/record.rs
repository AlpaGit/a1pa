//! Binary records (docs/STORAGE.md §3.2): no JSON, no repeated keys.
//!
//! In a raw segment a record is `varint length | crc32c | payload`; inside a sealed zstd frame it is
//! `varint length | payload` (the frame's own checksum covers it). A message stores its id, so an
//! index rebuild never depends on counting records (a lost segment shifts nothing); its size is
//! recomputed, never stored.

use alpaa_core::{Kind, Part};

/// An image reference: the first 128 bits of its content hash.
pub type ImageId = [u8; 16];

/// A message (one page) as stored.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MsgRecord {
    pub kind: Kind,
    /// Milliseconds since the Unix epoch.
    pub date: i64,
    pub text: String,
    /// The line it was logged with, its node's source (docs/MEMORY.md §3).
    pub line: Option<String>,
    pub images: Vec<ImageId>,
    pub imported: bool,
    /// Logged as one with the next page.
    pub more: bool,
}

/// A tree node as stored.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NodeRecord {
    pub l: u32,
    pub i: u64,
    pub text: String,
}

pub const TAG_MSG: u8 = 1;
pub const TAG_NODE: u8 = 2;
/// A segment's first record: the logical offset it starts at (docs/STORAGE.md §3.1).
pub const TAG_BASE: u8 = 3;
/// Only inside a sealed frame: raw bytes a check found damaged, kept as they were so that sealing
/// never loses a byte nor moves a record.
pub const TAG_JUNK: u8 = 0xff;

const F_IMPORTED: u8 = 1;
const F_MORE: u8 = 2;
const F_LINE: u8 = 4;
const F_IMAGES: u8 = 8;

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum DecodeError {
    #[error("record cut short")]
    Short,
    #[error("record checksum mismatch")]
    Checksum,
    #[error("malformed record")]
    Malformed,
}

/// What a record is about, read from its payload alone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    Msg(u64),
    Node(Part),
    Base(u64),
}

pub fn put_varint(out: &mut Vec<u8>, mut v: u64) {
    while v >= 0x80 {
        out.push((v as u8) | 0x80);
        v >>= 7;
    }
    out.push(v as u8);
}

/// A varint at the start of `buf`: its value and length.
pub fn get_varint(buf: &[u8]) -> Result<(u64, usize), DecodeError> {
    let mut v = 0u64;
    for (k, &b) in buf.iter().enumerate().take(10) {
        v |= u64::from(b & 0x7f) << (7 * k);
        if b & 0x80 == 0 {
            return Ok((v, k + 1));
        }
    }
    if buf.len() < 10 {
        Err(DecodeError::Short)
    } else {
        Err(DecodeError::Malformed)
    }
}

fn put_bytes(out: &mut Vec<u8>, bytes: &[u8]) {
    put_varint(out, bytes.len() as u64);
    out.extend_from_slice(bytes);
}

/// A cursor over a payload.
struct Reader<'a> {
    buf: &'a [u8],
    at: usize,
}

impl<'a> Reader<'a> {
    fn u8(&mut self) -> Result<u8, DecodeError> {
        let b = *self.buf.get(self.at).ok_or(DecodeError::Malformed)?;
        self.at += 1;
        Ok(b)
    }

    fn varint(&mut self) -> Result<u64, DecodeError> {
        let (v, n) = get_varint(self.buf.get(self.at..).unwrap_or(&[]))
            .map_err(|_| DecodeError::Malformed)?;
        self.at += n;
        Ok(v)
    }

    fn take(&mut self, n: usize) -> Result<&'a [u8], DecodeError> {
        let end = self.at.checked_add(n).ok_or(DecodeError::Malformed)?;
        let out = self.buf.get(self.at..end).ok_or(DecodeError::Malformed)?;
        self.at = end;
        Ok(out)
    }

    fn bytes(&mut self) -> Result<&'a [u8], DecodeError> {
        let n = usize::try_from(self.varint()?).map_err(|_| DecodeError::Malformed)?;
        self.take(n)
    }

    fn string(&mut self) -> Result<String, DecodeError> {
        String::from_utf8(self.bytes()?.to_vec()).map_err(|_| DecodeError::Malformed)
    }
}

impl MsgRecord {
    /// Its payload as message `i`.
    pub fn encode(&self, i: u64) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.text.len() + 20);
        let mut flags = 0;
        if self.imported {
            flags |= F_IMPORTED;
        }
        if self.more {
            flags |= F_MORE;
        }
        if self.line.is_some() {
            flags |= F_LINE;
        }
        if !self.images.is_empty() {
            flags |= F_IMAGES;
        }
        Self::put_head(&mut out, i, self.kind, flags, self.date, &self.text);
        if let Some(line) = &self.line {
            put_bytes(&mut out, line.as_bytes());
        }
        if !self.images.is_empty() {
            put_varint(&mut out, self.images.len() as u64);
            for id in &self.images {
                out.extend_from_slice(id);
            }
        }
        out
    }

    /// The payload of a message with no line, no images and no flags, as message `i`, written at
    /// the end of `out`, its text borrowed: what `encode` makes of such a record (a subagent's
    /// thread, `agents`, writes each entry so into one buffer it reuses).
    pub fn plain_into(out: &mut Vec<u8>, i: u64, kind: Kind, date: i64, text: &str) {
        Self::put_head(out, i, kind, 0, date, text);
    }

    /// What every message's record starts with: its tag, its id, its kind, its flags, its date
    /// and its text.
    fn put_head(out: &mut Vec<u8>, i: u64, kind: Kind, flags: u8, date: i64, text: &str) {
        out.push(TAG_MSG);
        put_varint(out, i);
        out.push(kind.code());
        out.push(flags);
        put_varint(out, date.max(0) as u64);
        put_bytes(out, text.as_bytes());
    }

    /// The message and its id.
    pub fn decode(payload: &[u8]) -> Result<(u64, MsgRecord), DecodeError> {
        let mut r = Reader {
            buf: payload,
            at: 0,
        };
        if r.u8()? != TAG_MSG {
            return Err(DecodeError::Malformed);
        }
        let i = r.varint()?;
        let kind = Kind::from_code(r.u8()?).ok_or(DecodeError::Malformed)?;
        let flags = r.u8()?;
        let date = i64::try_from(r.varint()?).map_err(|_| DecodeError::Malformed)?;
        let text = r.string()?;
        let line = if flags & F_LINE != 0 {
            Some(r.string()?)
        } else {
            None
        };
        let mut images = Vec::new();
        if flags & F_IMAGES != 0 {
            let n = r.varint()?;
            for _ in 0..n {
                images.push(r.take(16)?.try_into().map_err(|_| DecodeError::Malformed)?);
            }
        }
        let rec = MsgRecord {
            kind,
            date,
            text,
            line,
            images,
            imported: flags & F_IMPORTED != 0,
            more: flags & F_MORE != 0,
        };
        Ok((i, rec))
    }
}

impl NodeRecord {
    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.text.len() + 12);
        out.push(TAG_NODE);
        out.push(self.l as u8);
        put_varint(&mut out, self.i);
        put_bytes(&mut out, self.text.as_bytes());
        out
    }

    pub fn decode(payload: &[u8]) -> Result<NodeRecord, DecodeError> {
        let mut r = Reader {
            buf: payload,
            at: 0,
        };
        if r.u8()? != TAG_NODE {
            return Err(DecodeError::Malformed);
        }
        let l = u32::from(r.u8()?);
        let i = r.varint()?;
        let text = r.string()?;
        Ok(NodeRecord { l, i, text })
    }
}

/// A base record's payload: fixed size, so that a damaged one is rewritten in place.
pub fn base_payload(base: u64) -> [u8; 9] {
    let mut p = [0u8; 9];
    p[0] = TAG_BASE;
    p[1..].copy_from_slice(&base.to_le_bytes());
    p
}

/// What a payload is about; None: not a record we write (damage).
pub fn key(payload: &[u8]) -> Option<Key> {
    let mut r = Reader {
        buf: payload,
        at: 0,
    };
    match r.u8().ok()? {
        TAG_MSG => Some(Key::Msg(r.varint().ok()?)),
        TAG_NODE => {
            let l = u32::from(r.u8().ok()?);
            let i = r.varint().ok()?;
            // Its slot, `(2i + 1) × 2^l − 1`, must fit in 64 bits.
            (l < 63 && i < (u64::MAX >> (l + 1))).then_some(Key::Node(Part::new(l, i)))
        }
        TAG_BASE if payload.len() == 9 => {
            Some(Key::Base(u64::from_le_bytes(payload[1..].try_into().ok()?)))
        }
        _ => None,
    }
}

/// Whether a payload whose checksum matched is one of ours: zeros a crash left behind frame
/// themselves as a valid empty record.
pub fn plausible(payload: &[u8]) -> bool {
    matches!(payload.first(), Some(&(TAG_MSG | TAG_NODE | TAG_BASE)))
}

/// Frames a payload: `varint length | crc32c | payload`.
pub fn frame(payload: &[u8], out: &mut Vec<u8>) {
    put_varint(out, payload.len() as u64);
    out.extend_from_slice(&crc32c::crc32c(payload).to_le_bytes());
    out.extend_from_slice(payload);
}

/// The framed record at the start of `buf`: its payload and its whole length.
pub fn unframe(buf: &[u8]) -> Result<(&[u8], usize), DecodeError> {
    let (len, n) = get_varint(buf)?;
    let len = usize::try_from(len).map_err(|_| DecodeError::Malformed)?;
    let head = n + 4;
    let end = head.checked_add(len).ok_or(DecodeError::Malformed)?;
    if buf.len() < end {
        return Err(DecodeError::Short);
    }
    let crc = u32::from_le_bytes([buf[n], buf[n + 1], buf[n + 2], buf[n + 3]]);
    let payload = &buf[head..end];
    if crc32c::crc32c(payload) != crc {
        return Err(DecodeError::Checksum);
    }
    Ok((payload, end))
}

/// The whole length a framed record at the start of `buf` declares, if it fits in `buf`.
pub fn framed_len(buf: &[u8]) -> Option<usize> {
    let (len, n) = get_varint(buf).ok()?;
    let end = (n + 4).checked_add(usize::try_from(len).ok()?)?;
    (end <= buf.len()).then_some(end)
}

/// Frames a payload without a checksum, inside a sealed frame: `varint length | payload`.
pub fn frame_plain(payload: &[u8], out: &mut Vec<u8>) {
    put_varint(out, payload.len() as u64);
    out.extend_from_slice(payload);
}

/// The plain record at the start of `buf`: its payload and its whole length.
pub fn unframe_plain(buf: &[u8]) -> Result<(&[u8], usize), DecodeError> {
    let (len, n) = get_varint(buf)?;
    let end = n
        .checked_add(usize::try_from(len).map_err(|_| DecodeError::Malformed)?)
        .ok_or(DecodeError::Malformed)?;
    let payload = buf.get(n..end).ok_or(DecodeError::Short)?;
    Ok((payload, end))
}

/// The bytes a plain record takes in the raw layout: framed with its checksum, or verbatim (junk).
pub fn raw_len(payload: &[u8]) -> usize {
    if payload.first() == Some(&TAG_JUNK) {
        return payload.len() - 1;
    }
    let mut v = Vec::new();
    put_varint(&mut v, payload.len() as u64);
    v.len() + 4 + payload.len()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn varints() {
        for v in [0u64, 1, 127, 128, 300, u32::MAX as u64, u64::MAX] {
            let mut out = Vec::new();
            put_varint(&mut out, v);
            assert_eq!(get_varint(&out), Ok((v, out.len())));
        }
        assert_eq!(get_varint(&[0x80]), Err(DecodeError::Short));
    }

    #[test]
    fn messages_round_trip_with_their_id() {
        let msg = MsgRecord {
            kind: Kind::Agent,
            date: 1_762_550_000_123,
            text: "Bonjour, ça va ? \u{1F642}".into(),
            line: Some("a line".into()),
            images: vec![[7; 16], [9; 16]],
            imported: true,
            more: true,
        };
        assert_eq!(
            MsgRecord::decode(&msg.encode(70_000)),
            Ok((70_000, msg.clone()))
        );
        assert_eq!(key(&msg.encode(70_000)), Some(Key::Msg(70_000)));
        let plain = MsgRecord {
            line: None,
            images: vec![],
            imported: false,
            more: false,
            ..msg
        };
        let bytes = plain.encode(5);
        // tag, id, kind, flags, date (6 bytes), text length and text: nothing else.
        assert_eq!(bytes.len(), 4 + 6 + 1 + plain.text.len());
        assert_eq!(MsgRecord::decode(&bytes), Ok((5, plain)));
    }

    #[test]
    fn nodes_round_trip() {
        let node = NodeRecord {
            l: 3,
            i: 5,
            text: "user: hi; a1pa: hello".into(),
        };
        assert_eq!(NodeRecord::decode(&node.encode()), Ok(node.clone()));
        assert_eq!(key(&node.encode()), Some(Key::Node(Part::new(3, 5))));
    }

    #[test]
    fn frames_detect_damage() {
        let mut out = Vec::new();
        frame(b"hello", &mut out);
        assert_eq!(unframe(&out), Ok((&b"hello"[..], out.len())));
        assert_eq!(unframe(&out[..out.len() - 1]), Err(DecodeError::Short));
        let mut bad = out.clone();
        *bad.last_mut().unwrap() ^= 1;
        assert_eq!(unframe(&bad), Err(DecodeError::Checksum));
        // Zeros frame as a valid empty record: never taken for one of ours.
        let (payload, _) = unframe(&[0u8; 8]).unwrap();
        assert!(!plausible(payload));
    }

    #[test]
    fn plain_frames_and_raw_lengths() {
        let payload = base_payload(1 << 20);
        let mut raw = Vec::new();
        frame(&payload, &mut raw);
        assert_eq!(raw.len(), 14);
        assert_eq!(raw_len(&payload), raw.len());
        let mut plain = Vec::new();
        frame_plain(&payload, &mut plain);
        assert_eq!(unframe_plain(&plain), Ok((&payload[..], plain.len())));
        assert_eq!(key(&payload), Some(Key::Base(1 << 20)));
        let junk = [TAG_JUNK, 1, 2, 3];
        assert_eq!(raw_len(&junk), 3);
    }
}
