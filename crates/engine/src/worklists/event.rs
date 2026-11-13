//! A work list's events, as they are written in its file's bodies (`journal`): each one's tag
//! and fields, written and read back. A body is `varint at | u8 tag | fields`, numbers as
//! varints, texts as `varint length | UTF-8`, an absent text or number as 0 and a present one
//! shifted by one.

use std::path::{Path, PathBuf};

use alpaa_memory::store::record::{get_varint, put_varint};

use super::list::{Phase, State};

/// What happened to a list or one of its items. Cloned only by tests, which compare what they
/// wrote with what they read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Event {
    Made {
        title: String,
        project: Option<PathBuf>,
    },
    Titled(String),
    Rules(String),
    Parallel(u8),
    Profiles {
        executor: Option<String>,
        reviewer: Option<String>,
    },
    Coordinator(Option<String>),
    Running(bool),
    Handoff {
        by: Option<String>,
        text: String,
    },
    Trashed(bool),
    Added {
        item: u32,
        title: String,
        what: String,
        done_when: String,
        after: Vec<u32>,
        by: Option<String>,
    },
    Texts {
        item: u32,
        title: String,
        what: String,
        done_when: String,
    },
    After {
        item: u32,
        after: Vec<u32>,
    },
    /// Moved before item `before`; None: to the end.
    Moved {
        item: u32,
        before: Option<u32>,
    },
    /// Taken by conversation `by`, whose journal held `from` messages then.
    Claimed {
        item: u32,
        by: String,
        from: u64,
    },
    Released {
        item: u32,
    },
    State {
        item: u32,
        state: State,
    },
    Note {
        item: u32,
        by: Option<String>,
        text: String,
    },
    Asked {
        item: u32,
        n: u32,
        text: String,
    },
    Answered {
        item: u32,
        n: u32,
        text: String,
    },
    Review {
        item: u32,
        phase: Phase,
    },
    /// Taken out of the list for good (an added item's undo): no longer shown, its id never
    /// given again.
    Removed {
        item: u32,
    },
}

/// Writes `text` as `varint length | bytes`.
fn put_str(out: &mut Vec<u8>, text: &str) {
    put_varint(out, text.len() as u64);
    out.extend_from_slice(text.as_bytes());
}

/// Writes an absent text as 0, a present one as its length plus one, then its bytes.
fn put_opt(out: &mut Vec<u8>, text: Option<&str>) {
    match text {
        None => out.push(0),
        Some(t) => {
            put_varint(out, t.len() as u64 + 1);
            out.extend_from_slice(t.as_bytes());
        }
    }
}

fn put_ids(out: &mut Vec<u8>, ids: &[u32]) {
    put_varint(out, ids.len() as u64);
    for id in ids {
        put_varint(out, u64::from(*id));
    }
}

fn state_byte(s: State) -> u8 {
    match s {
        State::Todo => 0,
        State::Doing => 1,
        State::Done => 2,
        State::Verified => 3,
        State::Dropped => 4,
    }
}

fn state_of(b: u64) -> Option<State> {
    Some(match b {
        0 => State::Todo,
        1 => State::Doing,
        2 => State::Done,
        3 => State::Verified,
        4 => State::Dropped,
        _ => return None,
    })
}

impl Event {
    /// Its body: when it happened (`at`, ms), its tag, its fields.
    pub(super) fn body(&self, at: i64) -> Vec<u8> {
        // Built once per event: its fields' bytes, then framed.
        let mut out = Vec::with_capacity(32);
        put_varint(&mut out, u64::try_from(at).unwrap_or(0));
        match self {
            Event::Made { title, project } => {
                out.push(1);
                put_str(&mut out, title);
                let project = project.as_deref().and_then(Path::to_str);
                put_opt(&mut out, project);
            }
            Event::Titled(t) => {
                out.push(2);
                put_str(&mut out, t);
            }
            Event::Rules(t) => {
                out.push(3);
                put_str(&mut out, t);
            }
            Event::Parallel(n) => {
                out.push(4);
                put_varint(&mut out, u64::from(*n));
            }
            Event::Profiles { executor, reviewer } => {
                out.push(5);
                put_opt(&mut out, executor.as_deref());
                put_opt(&mut out, reviewer.as_deref());
            }
            Event::Coordinator(c) => {
                out.push(6);
                put_opt(&mut out, c.as_deref());
            }
            Event::Running(on) => {
                out.push(7);
                out.push(u8::from(*on));
            }
            Event::Handoff { by, text } => {
                out.push(8);
                put_opt(&mut out, by.as_deref());
                put_str(&mut out, text);
            }
            Event::Trashed(on) => {
                out.push(9);
                out.push(u8::from(*on));
            }
            Event::Added {
                item,
                title,
                what,
                done_when,
                after,
                by,
            } => {
                out.push(20);
                put_varint(&mut out, u64::from(*item));
                put_str(&mut out, title);
                put_str(&mut out, what);
                put_str(&mut out, done_when);
                put_ids(&mut out, after);
                put_opt(&mut out, by.as_deref());
            }
            Event::Texts {
                item,
                title,
                what,
                done_when,
            } => {
                out.push(21);
                put_varint(&mut out, u64::from(*item));
                put_str(&mut out, title);
                put_str(&mut out, what);
                put_str(&mut out, done_when);
            }
            Event::After { item, after } => {
                out.push(22);
                put_varint(&mut out, u64::from(*item));
                put_ids(&mut out, after);
            }
            Event::Moved { item, before } => {
                out.push(23);
                put_varint(&mut out, u64::from(*item));
                put_varint(&mut out, before.map_or(0, |b| u64::from(b) + 1));
            }
            Event::Claimed { item, by, from } => {
                out.push(24);
                put_varint(&mut out, u64::from(*item));
                put_str(&mut out, by);
                put_varint(&mut out, *from);
            }
            Event::Released { item } => {
                out.push(25);
                put_varint(&mut out, u64::from(*item));
            }
            Event::State { item, state } => {
                out.push(26);
                put_varint(&mut out, u64::from(*item));
                out.push(state_byte(*state));
            }
            Event::Note { item, by, text } => {
                out.push(27);
                put_varint(&mut out, u64::from(*item));
                put_opt(&mut out, by.as_deref());
                put_str(&mut out, text);
            }
            Event::Asked { item, n, text } => {
                out.push(28);
                put_varint(&mut out, u64::from(*item));
                put_varint(&mut out, u64::from(*n));
                put_str(&mut out, text);
            }
            Event::Answered { item, n, text } => {
                out.push(29);
                put_varint(&mut out, u64::from(*item));
                put_varint(&mut out, u64::from(*n));
                put_str(&mut out, text);
            }
            Event::Review { item, phase } => {
                out.push(30);
                put_varint(&mut out, u64::from(*item));
                match phase {
                    Phase::None => out.push(0),
                    Phase::Running(by) => {
                        out.push(1);
                        put_str(&mut out, by);
                    }
                    Phase::Answering => out.push(2),
                    Phase::Stopped => out.push(3),
                }
            }
            Event::Removed { item } => {
                out.push(31);
                put_varint(&mut out, u64::from(*item));
            }
        }
        out
    }

    /// The event a body holds, and when it happened; None: not one this version reads (a later
    /// version's, or damage).
    pub(super) fn read(body: &[u8]) -> Option<(i64, Event)> {
        let mut r = Cursor { buf: body, at: 0 };
        let at = i64::try_from(r.varint()?).ok()?;
        let tag = r.byte()?;
        let ev = match tag {
            1 => Event::Made {
                title: r.text()?,
                project: r.opt()?.map(PathBuf::from),
            },
            2 => Event::Titled(r.text()?),
            3 => Event::Rules(r.text()?),
            4 => Event::Parallel(u8::try_from(r.varint()?).ok()?),
            5 => Event::Profiles {
                executor: r.opt()?,
                reviewer: r.opt()?,
            },
            6 => Event::Coordinator(r.opt()?),
            7 => Event::Running(r.byte()? != 0),
            8 => Event::Handoff {
                by: r.opt()?,
                text: r.text()?,
            },
            9 => Event::Trashed(r.byte()? != 0),
            20 => Event::Added {
                item: r.id()?,
                title: r.text()?,
                what: r.text()?,
                done_when: r.text()?,
                after: r.ids()?,
                by: r.opt()?,
            },
            21 => Event::Texts {
                item: r.id()?,
                title: r.text()?,
                what: r.text()?,
                done_when: r.text()?,
            },
            22 => Event::After {
                item: r.id()?,
                after: r.ids()?,
            },
            23 => Event::Moved {
                item: r.id()?,
                before: match r.varint()? {
                    0 => None,
                    b => Some(u32::try_from(b - 1).ok()?),
                },
            },
            24 => Event::Claimed {
                item: r.id()?,
                by: r.text()?,
                from: r.varint()?,
            },
            25 => Event::Released { item: r.id()? },
            26 => Event::State {
                item: r.id()?,
                state: state_of(u64::from(r.byte()?))?,
            },
            27 => Event::Note {
                item: r.id()?,
                by: r.opt()?,
                text: r.text()?,
            },
            28 => Event::Asked {
                item: r.id()?,
                n: u32::try_from(r.varint()?).ok()?,
                text: r.text()?,
            },
            29 => Event::Answered {
                item: r.id()?,
                n: u32::try_from(r.varint()?).ok()?,
                text: r.text()?,
            },
            30 => Event::Review {
                item: r.id()?,
                phase: match r.byte()? {
                    0 => Phase::None,
                    1 => Phase::Running(r.text()?),
                    2 => Phase::Answering,
                    3 => Phase::Stopped,
                    _ => return None,
                },
            },
            31 => Event::Removed { item: r.id()? },
            _ => return None,
        };
        Some((at, ev))
    }
}

/// A cursor over an event's body.
struct Cursor<'a> {
    buf: &'a [u8],
    at: usize,
}

impl Cursor<'_> {
    fn varint(&mut self) -> Option<u64> {
        let (v, n) = get_varint(self.buf.get(self.at..)?).ok()?;
        self.at += n;
        Some(v)
    }

    fn byte(&mut self) -> Option<u8> {
        let b = *self.buf.get(self.at)?;
        self.at += 1;
        Some(b)
    }

    fn id(&mut self) -> Option<u32> {
        u32::try_from(self.varint()?).ok()
    }

    fn bytes(&mut self, n: usize) -> Option<&[u8]> {
        let end = self.at.checked_add(n)?;
        let out = self.buf.get(self.at..end)?;
        self.at = end;
        Some(out)
    }

    fn text(&mut self) -> Option<String> {
        let n = usize::try_from(self.varint()?).ok()?;
        // Owned: the list keeps its texts past the file's bytes.
        String::from_utf8(self.bytes(n)?.to_vec()).ok()
    }

    fn opt(&mut self) -> Option<Option<String>> {
        match usize::try_from(self.varint()?).ok()? {
            0 => Some(None),
            n => {
                // Owned: as `text`.
                let text = String::from_utf8(self.bytes(n - 1)?.to_vec()).ok()?;
                Some(Some(text))
            }
        }
    }

    fn ids(&mut self) -> Option<Vec<u32>> {
        let n = usize::try_from(self.varint()?).ok()?;
        // At most what the bytes can hold: a broken count never asks for more memory.
        let mut out = Vec::with_capacity(n.min(self.buf.len()));
        for _ in 0..n {
            out.push(self.id()?);
        }
        Some(out)
    }
}
