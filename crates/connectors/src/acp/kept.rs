//! A Google account's session kept from turn to turn of a conversation (docs/CONNECTORS.md
//! §1.7; a deviation from docs/MEMORY.md §7 the user chose on 2026-11-21): Google's cache follows
//! agy's session, so a session per call reads nothing of the view from one turn to the next.
//!
//! A turn opens a session with the view and its messages, as any turn does; the next turn of the
//! same conversation goes on in it (`session/resume`, a new process: measured as good as a live
//! one) with only what the model has not seen: the turn's state and its new messages. It goes on
//! while the view only grew at its end since the session opened (no merge batch, nor a coarser
//! view, nor other skills before it), on the same system prompt, model and effort, with the last
//! turn on the same pick (`Thread::continues`), and while what the session holds stays within the
//! view's ceiling (`Thread::room`). Otherwise a new session opens, and the old one's files go.

use std::hash::{DefaultHasher, Hasher};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use alpaa_core::{Ask, Block, Thread};
use serde_json::Value;

use super::antigravity::Role;

/// What a call does with its conversation's kept session, and what it adds to it.
#[derive(Debug, Default)]
pub(crate) struct Keeping {
    /// The session to go on; None: a new one.
    pub resume: Option<String>,
    /// The bytes the session held before this call.
    pub held: u64,
    /// The session went on: only the blocks from `tail` on are sent.
    pub resumed: bool,
    pub tail: usize,
    /// The view the session opened with (`opening`), when it goes on.
    opened: Option<(usize, u64)>,
    /// The opening of a new session, for one that does not go on.
    pub reopen: Option<Value>,
    /// The conversation's session that may no longer go on: forgotten once the call ends.
    pub stale: Option<String>,
    /// The bytes this call added: what it sent, what came back.
    pub added: u64,
    /// A prompt went: a new session holds the view only from then on.
    prompted: bool,
}

impl Keeping {
    /// What an update adds to the session: the reply's words, the tools' calls and results
    /// (their content, input and output as JSON, counted without being written).
    pub(crate) fn note(&mut self, update: &Value) {
        match update["sessionUpdate"].as_str() {
            Some("agent_message_chunk") => {
                self.added += update["content"]["text"].as_str().map_or(0, str::len) as u64;
            }
            Some("tool_call" | "tool_call_update") => {
                for field in ["content", "rawInput", "rawOutput"] {
                    let value = &update[field];
                    if !value.is_null() {
                        let mut count = Count(0);
                        if serde_json::to_writer(&mut count, value).is_ok() {
                            self.added += count.0;
                        }
                    }
                }
            }
            _ => {}
        }
    }

    /// What a prompt sends: its texts.
    pub(crate) fn sent(&mut self, blocks: &[Value]) {
        self.prompted = true;
        self.added += blocks
            .iter()
            .filter_map(|b| b["text"].as_str())
            .map(|t| t.len() as u64)
            .sum::<u64>();
    }
}

/// A byte counter that writes nothing.
struct Count(u64);

impl std::io::Write for Count {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0 += buf.len() as u64;
        Ok(buf.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// A conversation's kept session.
struct Kept {
    /// The Gemini folder the session lives in.
    dir: PathBuf,
    thread: String,
    session: String,
    role: Role,
    model: String,
    effort: Option<String>,
    system: u64,
    /// The view the session opened with, without its closing line: its length and its hash.
    opened: (usize, u64),
    /// The bytes it holds: that view, then what each call sent and got.
    held: u64,
}

/// The sessions kept by this process, one per conversation and folder (a handful). None outlives
/// the process: each is listed in its folder from its opening (`ledger`), and the next process
/// removes it at its first call.
static KEPT: Mutex<Vec<Kept>> = Mutex::new(Vec::new());

/// What a turn of `thread` running `role` does: the session it goes on (taken: no other call
/// goes on it meanwhile), or a new one, the one that may no longer go on to forget.
pub(crate) fn take(dir: &Path, thread: &Thread, ask: &Ask, role: Role) -> Keeping {
    let Ok(mut kept) = KEPT.lock() else {
        return Keeping::default();
    };
    let Some(at) = kept
        .iter()
        .position(|k| k.dir == dir && k.thread == thread.id)
    else {
        return Keeping::default();
    };
    let k = kept.swap_remove(at);
    let (prefix, _) = split(&ask.blocks);
    let goes_on = thread.continues
        && k.held <= thread.room
        && k.role == role
        && k.model == ask.pick.model
        && k.effort == ask.pick.effort
        && k.system == hash(ask.system.as_bytes())
        && starts_with(prefix, k.opened);
    if !goes_on {
        return Keeping {
            stale: Some(k.session),
            ..Keeping::default()
        };
    }
    Keeping {
        resume: Some(k.session),
        held: k.held,
        tail: prefix.len(),
        opened: Some(k.opened),
        ..Keeping::default()
    }
}

/// Keeps `session` for `thread` after a call that answered or was stopped. What it holds past
/// the view's ceiling is not kept: the next turn opens a new session (the id is answered, for
/// its files to go).
pub(crate) fn keep(
    dir: &Path,
    thread: &Thread,
    ask: &Ask,
    role: Role,
    session: String,
    keeping: &Keeping,
) -> Option<String> {
    let (prefix, _) = split(&ask.blocks);
    // A new session stopped before its first prompt went (its model or effort being set)
    // holds nothing of the view: the next turn opens another.
    if !keeping.resumed && !keeping.prompted {
        return Some(session);
    }
    // A new session got the view with the rest: all it holds is what the call sent and got.
    let held = if keeping.resumed {
        keeping.held + keeping.added
    } else {
        keeping.added
    };
    if held > thread.room {
        return Some(session);
    }
    // A session kept by another call meanwhile (none should: a conversation runs one turn at a
    // time) is the one to forget.
    let Ok(mut kept) = KEPT.lock() else {
        return Some(session);
    };
    let before = kept
        .iter()
        .position(|k| k.dir == dir && k.thread == thread.id)
        .map(|at| kept.swap_remove(at).session);
    let opened = match keeping.opened {
        Some(opened) if keeping.resumed => opened,
        _ => opening(prefix),
    };
    kept.push(Kept {
        // Owned: kept past the call, for the conversation's next turn.
        dir: dir.to_path_buf(),
        thread: thread.id.clone(),
        session,
        role,
        model: ask.pick.model.clone(),
        effort: ask.pick.effort.clone(),
        system: hash(ask.system.as_bytes()),
        opened,
        held,
    });
    before
}

/// A call's blocks: those before the turn's state and messages (the view, and the skills before
/// it), then those two.
fn split(blocks: &[Block]) -> (&[Block], &[Block]) {
    blocks.split_at(blocks.len().saturating_sub(2))
}

/// The view a session opens with, without its closing line (`</chat>`), which a longer view
/// writes after lines of its own: its length and its hash.
fn opening(prefix: &[Block]) -> (usize, u64) {
    let total: usize = prefix.iter().map(|b| b.text.len()).sum();
    // The last line's bytes, its newline with them: in the last block that holds text, from
    // after the newline before its own (or the block's start) to its end.
    let last_line = prefix
        .iter()
        .rev()
        .map(|b| b.text.as_str())
        .find(|t| !t.is_empty())
        .map_or(0, |t| {
            let body = t.strip_suffix('\n').unwrap_or(t);
            t.len() - body.rfind('\n').map_or(0, |i| i + 1)
        });
    let len = total - last_line;
    (len, hash_prefix(prefix, len))
}

/// Whether `prefix` starts with the opening `opened` (`opening`).
fn starts_with(prefix: &[Block], (len, sum): (usize, u64)) -> bool {
    let total: usize = prefix.iter().map(|b| b.text.len()).sum();
    total >= len && hash_prefix(prefix, len) == sum
}

/// The hash of the first `len` bytes of `blocks`, read in place.
fn hash_prefix(blocks: &[Block], mut len: usize) -> u64 {
    let mut h = DefaultHasher::new();
    for b in blocks {
        if len == 0 {
            break;
        }
        let take = len.min(b.text.len());
        h.write(&b.text.as_bytes()[..take]);
        len -= take;
    }
    h.finish()
}

fn hash(bytes: &[u8]) -> u64 {
    let mut h = DefaultHasher::new();
    h.write(bytes);
    h.finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn view(lines: &[&str]) -> Vec<Block> {
        let mut blocks = vec![Block::new("<chat>\n", false)];
        let body: String = lines.iter().map(|l| format!("{l}\n")).collect();
        blocks.push(Block::new(format!("{body}</chat>\n"), true));
        blocks
    }

    #[test]
    fn a_view_that_grew_at_its_end_starts_with_the_one_opened() {
        let opened = opening(&view(&["0+1|a", "1+1|b"]));
        assert!(starts_with(&view(&["0+1|a", "1+1|b"]), opened));
        assert!(starts_with(&view(&["0+1|a", "1+1|b", "2+1|c"]), opened));
        // A batch merged two lines: the view no longer starts with it.
        assert!(!starts_with(&view(&["0+2|ab", "2+1|c"]), opened));
        assert!(!starts_with(&view(&["0+1|a"]), opened));
    }
}
