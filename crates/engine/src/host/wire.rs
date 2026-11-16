//! The messages between a host and the front ends it serves: one JSON value each, a line on the
//! loopback socket (a phone will take the same values over a WebSocket, docs/MOBILE.md).
//!
//! A connection opens with a `Knock` from whoever connects, and the host's `Answer`. The knock
//! carries the folder's token, read in `<data>/instance.port` beside the port: a process that
//! can read the data folder is let in (the user's own front ends always can), one that can only
//! reach the port is answered nothing at all, not even which build runs (a process with the
//! network but not the files; another account, where the system keeps the user's folder to the
//! user). Then a client sends `Call`s, and the host sends `Out`s.

use std::io::{self, BufRead, Read, Write};

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use super::Who;
use super::commands::Command;
use crate::EngineEvent;
use crate::config::Config;
use crate::conversations::Meta;

/// The longest knock: it is read before anything is known of who knocks.
pub(crate) const KNOCK_MAX: usize = 4 * 1024;
/// The longest line after it: a page of long messages, a pasted log sent as one message. A line
/// longer than that is a broken peer, and its connection closes.
pub(crate) const LINE_MAX: usize = if cfg!(test) {
    1024 * 1024
} else {
    256 * 1024 * 1024
};

/// The first line on a connection, from the one who connects.
#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct Knock {
    /// Always 1: a line of a1pa's, whatever its build.
    pub a1pa: u32,
    #[serde(rename = "as")]
    pub who: Who,
    pub build: String,
    /// The client's number for its drafts (`drafts::Writer`), the same across reconnections.
    #[serde(default)]
    pub front: u64,
    /// The folder's token, as `instance.port` holds it.
    #[serde(default)]
    pub token: String,
}

/// The host's answer to a knock bearing the folder's token.
#[derive(Debug, Serialize, Deserialize)]
pub(crate) enum Answer {
    /// To a window launched again: the host's window comes to the front.
    Shown,
    /// To a window, from a terminal host: it lets the folder go for the window.
    Leaving,
    /// A terminal host keeps its private application desktop until its last window closes.
    BenchHeld,
    /// To a client of the same build. What the engine holds follows as events. `engine`
    /// names this host's run: a client linked again to the same one asks again what never
    /// reached it as it was, and what reached another as sent again (`Call::again`).
    Welcome { config: Box<Config>, engine: u64 },
    /// To a client of another build: the host's own; the connection closes.
    OtherBuild { build: String },
}

/// A client's command, numbered: the host answers each one, so that what a host gone before
/// answering was asked is asked again of the next one, under the same number: it runs once
/// (`Calls`).
#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct Call {
    pub n: u64,
    pub command: Command,
    /// Sent again to another host (the one it went to went before answering): when it was
    /// first sent, ms since the epoch. A message it sends then runs once (`chat::again`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub again: Option<i64>,
}

/// A conversation as it travels: its meta, and the ids of the messages in its queue. On disk a
/// queue holds no id (its texts, their files, the client's call that sent each while it may be
/// asked again), and each process names their messages its own way: a client acts on a queued
/// message by the host's id for it.
pub(crate) type Listed = (Meta, Vec<u64>);

pub(crate) fn listed(m: &Meta) -> Listed {
    (m.clone(), m.queue.iter().map(|q| q.id).collect())
}

pub(crate) fn unlisted((mut m, ids): Listed) -> Meta {
    for (q, id) in m.queue.iter_mut().zip(ids) {
        q.id = id;
    }
    m
}

/// What a host sends a client after the welcome.
#[derive(Debug, Serialize, Deserialize)]
pub(crate) enum Out {
    Event(EngineEvent),
    /// Call `n` ran: what it answered (null for nothing).
    Reply {
        n: u64,
        value: serde_json::Value,
    },
    /// Call `n` broke on the host (a bug): it answers nothing, the link goes on.
    Failed {
        n: u64,
    },
    /// The whole list, right after the welcome.
    List(Vec<Listed>),
    /// The list changed: these conversations are new or changed, those are gone. A client keeps
    /// the list it was sent at its welcome and applies these (a change costs what changed, not
    /// the whole list).
    Metas {
        set: Vec<Listed>,
        gone: Vec<String>,
    },
    /// The settings changed (they have no event of their own).
    Config(Box<Config>),
    /// The host lets the folder go for a window that starts: wait for that one, do not take
    /// the folder meanwhile.
    HandingOver,
    /// The user quit the host on purpose (Quit): a command that waits stops there and says so,
    /// rather than starting a host of its own (a terminal still takes the folder).
    QuitByUser,
    /// What streams at the welcome has all come (`Mirror::catch_up`): a turn the client saw at
    /// work before and that is not at work now ended while the link was down.
    CaughtUp,
}

/// Writes one message, then the end of its line.
pub(crate) fn send<T: Serialize>(w: &mut impl Write, msg: &T) -> io::Result<()> {
    let mut line = serde_json::to_vec(msg).map_err(io::Error::other)?;
    line.push(b'\n');
    w.write_all(&line)?;
    w.flush()
}

/// One message as its line, to send it to many.
pub(crate) fn line<T: Serialize>(msg: &T) -> Option<std::sync::Arc<[u8]>> {
    let mut line = serde_json::to_vec(msg)
        .inspect_err(|e| tracing::warn!("host: a message did not serialize: {e}"))
        .ok()?;
    line.push(b'\n');
    Some(line.into())
}

/// Reads one message of at most `max` bytes; None at the end of the stream. A line that does
/// not read, or runs past `max`, is an error.
pub(crate) fn recv<T: DeserializeOwned>(r: &mut impl BufRead, max: usize) -> io::Result<Option<T>> {
    match read_line(r, max)? {
        Some(line) => serde_json::from_slice(&line)
            .map(Some)
            .map_err(io::Error::other),
        None => Ok(None),
    }
}

/// Reads one line of at most `max` bytes, its end trimmed; None at the end of the stream. A line
/// that runs past `max` is an error.
pub(crate) fn read_line(r: &mut impl BufRead, max: usize) -> io::Result<Option<Vec<u8>>> {
    let mut line = Vec::new();
    let limit = u64::try_from(max).unwrap_or(u64::MAX).saturating_add(1);
    if r.by_ref().take(limit).read_until(b'\n', &mut line)? == 0 {
        return Ok(None);
    }
    if line.last() != Some(&b'\n') && line.len() > max {
        return Err(io::Error::other("a line too long"));
    }
    let end = trim_end(&line).len();
    line.truncate(end);
    Ok(Some(line))
}

fn trim_end(line: &[u8]) -> &[u8] {
    let end = line
        .iter()
        .rposition(|b| !b.is_ascii_whitespace())
        .map_or(0, |k| k + 1);
    &line[..end]
}
