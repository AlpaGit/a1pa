//! What the list shows of a conversation, read without importing it (`listing`), by the same
//! readers as the import (`LineMap`, Antigravity's steps, the exports' chats, the JSONL memory's
//! index): its title is the one the import gives it. A session's log is read at its head, up to
//! the user's first words, and at its tail, where its last messages are and where Claude Code
//! writes its titles again; a small one, or a compressed one, is read whole. An Antigravity
//! conversation is read the same way, by its steps. Nothing is written.

use std::fs::File;
use std::io::{self, BufRead, BufReader, Seek, SeekFrom};
use std::path::Path;
use std::time::SystemTime;

use super::logs::{self, LineMap};
use super::map::{About, Msg};
use super::{Origin, Problem, antigravity, claude_code, codex, detect, export, jsonl};

/// A log this small is read whole.
const WHOLE: u64 = 2 << 20;
/// The head is read up to the user's first words, this far at most.
const HEAD: u64 = 8 << 20;
/// The tail read first, and how far it grows while it holds no message.
const TAIL: u64 = 512 << 10;
const TAIL_MAX: u64 = 16 << 20;
/// A line buffer grown past this (one huge line) is given back.
const KEEP: usize = 16 << 20;

/// What the list shows of a conversation.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Glance {
    /// The title the import gives it (empty: no words to make one of).
    pub title: String,
    /// The folder its session worked in.
    pub folder: Option<String>,
    /// Its last message's date.
    pub last: Option<i64>,
    /// Its messages, where counting them reads nothing more (a JSONL memory's index, a chat).
    pub messages: Option<u64>,
    /// Nothing in it to import: no message at all, or another agent's session.
    pub nothing: bool,
}

impl Glance {
    fn of(about: &About) -> Glance {
        Glance {
            title: about.title(),
            // Copied: the glance outlives the map that read it (a path).
            folder: about.cwd.clone(),
            last: about.last,
            messages: None,
            nothing: about.foreign || (about.first_user.is_none() && about.last.is_none()),
        }
    }
}

/// A conversation held in a file the user added (an export's chat, or one session's log).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Held {
    pub origin: Origin,
    pub key: String,
    pub glance: Glance,
    /// What the import compares with how far it read (`src.at`): a chat's last date, a log's
    /// length.
    pub len: u64,
    /// A chat's messages' dates, to count those after its last import (a log counts its own).
    pub dates: Box<[i64]>,
    /// The list's order: when it was last written to.
    pub when: i64,
}

/// A file's last change, in milliseconds since the epoch (0: unknown).
pub(crate) fn millis(t: SystemTime) -> i64 {
    t.duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
}

/// The map that reads a log of `origin`, as the import makes it.
fn map_for(origin: Origin, tools: bool, since: i64, name: Option<&str>) -> Box<dyn LineMap> {
    match origin {
        // Boxed: one map per log read, of either kind.
        Origin::Codex => Box::new(codex::Codex::new(tools, since, name)),
        _ => Box::new(claude_code::ClaudeCode::new(tools, since)),
    }
}

/// Feeds whole lines to the map until `enough` says so or `limit` bytes are read; answers the
/// bytes read and the messages the lines made.
fn feed(
    text: &mut dyn BufRead,
    map: &mut dyn LineMap,
    limit: u64,
    enough: &dyn Fn(&About) -> bool,
) -> io::Result<(u64, usize)> {
    // Allocated: one line buffer and one message buffer per stretch read, reused for its lines.
    let mut line = Vec::with_capacity(1 << 16);
    let mut out: Vec<Msg> = Vec::new();
    let (mut read, mut msgs) = (0u64, 0usize);
    while read < limit && !enough(map.about()) {
        if line.capacity() > KEEP {
            line = Vec::with_capacity(1 << 16);
        }
        line.clear();
        let n = text.read_until(b'\n', &mut line)?;
        if n == 0 {
            break;
        }
        read += n as u64;
        map.line(&line, &mut out);
        msgs += out.len();
        out.clear();
    }
    Ok((read, msgs))
}

/// A session's log: its head up to the user's first words, then its tail (grown back while it
/// holds no message); whole when it is small or compressed.
pub(crate) fn log(
    path: &Path,
    origin: Origin,
    tools: bool,
    name: Option<&str>,
) -> io::Result<Glance> {
    let meta = std::fs::metadata(path)?;
    // A line without a date is of the log's last change, as the import reads it.
    let since = meta.modified().map_or(0, millis);
    let mut map = map_for(origin, tools, since, name);
    let len = meta.len();
    let never = |_: &About| false;
    if logs::zst(path) || len <= WHOLE {
        let mut text: Box<dyn BufRead> = if logs::zst(path) {
            // Boxed: a compressed log or a plain one, read the same way.
            Box::new(BufReader::new(zstd::stream::read::Decoder::new(
                File::open(path)?,
            )?))
        } else {
            Box::new(BufReader::new(File::open(path)?))
        };
        feed(&mut text, map.as_mut(), u64::MAX, &never)?;
        return Ok(Glance::of(map.about()));
    }
    let mut file = File::open(path)?;
    let head = {
        let mut text = BufReader::with_capacity(64 << 10, &mut file);
        let said = |a: &About| a.first_user.is_some() || a.foreign;
        feed(&mut text, map.as_mut(), HEAD, &said)?.0
    };
    if map.about().foreign {
        return Ok(Glance::of(map.about()));
    }
    let mut start = head.max(len.saturating_sub(TAIL));
    loop {
        // Past the head, from the byte before: what is skipped up to its newline is the end of
        // the line before (only that newline when the tail starts on a line of its own).
        let skip = start > head;
        file.seek(SeekFrom::Start(start - u64::from(skip)))?;
        let mut text = BufReader::with_capacity(64 << 10, &mut file);
        if skip {
            // Allocated: the part skipped, held once.
            let mut cut = Vec::new();
            text.read_until(b'\n', &mut cut)?;
        }
        let (_, msgs) = feed(&mut text, map.as_mut(), u64::MAX, &never)?;
        let span = (len - start).saturating_mul(4);
        if msgs > 0 || start == head || span > TAIL_MAX {
            break;
        }
        start = head.max(len.saturating_sub(span));
    }
    Ok(Glance::of(map.about()))
}

/// The messages a log holds after byte `from` (an Antigravity conversation, after step `from`):
/// what importing it again would bring, read as the import reads them.
pub(crate) fn grown(
    path: &Path,
    origin: Origin,
    from: u64,
    tools: bool,
    name: Option<&str>,
) -> Result<u64, Problem> {
    let mut n = 0u64;
    let mut count = |msgs: Vec<Msg>, _: u64, _: &About| {
        n += msgs.len() as u64;
        Ok(true)
    };
    if origin == Origin::Antigravity {
        // Its last change, its WAL's included: the same date as its import and its row.
        let since = millis(antigravity::stamp(path).1);
        let mut map = antigravity::Steps::new(tools, since, name);
        let now = SystemTime::now();
        antigravity::read(path, from, &mut map, now, &|| false, &mut count)?;
    } else {
        let since = std::fs::metadata(path)
            .and_then(|m| m.modified())
            .map_or(0, millis);
        let mut map = map_for(origin, tools, since, name);
        logs::read(path, from, map.as_mut(), &|| false, &mut count)?;
    }
    Ok(n)
}

/// An Antigravity conversation: its title, its folder, its last message (`antigravity::look`).
pub(crate) fn steps(path: &Path, tools: bool, title: Option<&str>) -> Result<Glance, Problem> {
    antigravity::look(path, tools, title).map(|about| Glance::of(&about))
}

/// A JSONL memory: its title, its records counted by its index, its last record's date.
pub(crate) fn memory(dir: &Path) -> Glance {
    let count = jsonl::count(dir);
    Glance {
        title: jsonl::about(dir).title(),
        folder: None,
        last: jsonl::last_date(dir),
        messages: Some(count),
        nothing: count == 0,
    }
}

/// What a file the user added holds: an export's chats, or one session's log.
pub(crate) fn file(
    path: &Path,
    tools: bool,
    names: &dyn Fn(&str) -> Option<String>,
) -> Result<Vec<Held>, Problem> {
    if !path.is_file() {
        return Err(Problem::Unreadable(path.display().to_string()));
    }
    if detect::is_log(path) {
        let unit = detect::log_unit(path)?;
        let id = unit.key.split_once(':').map_or("", |(_, id)| id);
        let name = names(id);
        let glance = log(path, unit.origin, tools, name.as_deref())
            .map_err(|e| Problem::Unreadable(e.to_string()))?;
        // One row: the log's.
        return Ok(vec![Held {
            origin: unit.origin,
            key: unit.key,
            when: glance.last.unwrap_or(millis(unit.modified)),
            glance,
            len: unit.len,
            dates: Box::default(),
        }]);
    }
    // Allocated: the chats' rows, one per chat of the export (it is listed whole).
    let mut out = Vec::new();
    export::read(path, tools, &mut |chat| {
        let mut glance = Glance::of(&chat.about);
        glance.messages = Some(chat.msgs.len() as u64);
        glance.nothing = chat.msgs.is_empty();
        let dates: Box<[i64]> = chat.msgs.iter().map(|m| m.date).collect();
        let last = dates.iter().copied().max().unwrap_or(0);
        out.push(Held {
            origin: chat.origin,
            key: chat.origin.key(&chat.id),
            when: chat.about.last.or(chat.about.first).unwrap_or(0),
            glance,
            len: u64::try_from(last).unwrap_or(0),
            dates,
        });
        Ok(true)
    })?;
    Ok(out)
}
