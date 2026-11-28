//! Antigravity's conversations, its app's and its CLI's (agy): one SQLite database a
//! conversation, `~/.gemini/antigravity/conversations/<id>.db` and
//! `~/.gemini/antigravity-cli/conversations/<id>.db`, each step a row of `steps` whose payload is
//! a protobuf message, read without its schema (`pb`). Never read: the conversations a1pa runs
//! itself through agy (`~/.gemini/antigravity-acp`, already a1pa's), and the older conversations
//! Antigravity keeps encrypted (`<id>.pb`: only counted).
//!
//! A step's index is its place: an import goes on from the step after the last one read. The
//! user's words are the user inputs' texts (and their images, as `[image]`); the replies are the
//! planner responses' texts. Never imported: their thinking (and its signatures), the system's
//! messages (reminders, background tasks' notices, another agent's messages), errors,
//! checkpoints (Antigravity's own summaries), and the conversations of its subagents (a
//! subagent's report comes back as a tool result). Tool calls (a response's) and their results
//! (a generic step's) only when the user asks for them. The title is the one Antigravity gave
//! (its `conversation_summaries.db`), else the user's first words; the folder is the
//! conversation's first workspace.
//!
//! A step still being made (generated, running, waiting, queued) stops the reading there:
//! Antigravity finishes it in place, and the next import reads it then. A conversation goes as
//! far as its last finished step (`db::reach`), so steps still being made at its end leave it up
//! to date. Only one followed by a finished step, in a conversation that has not changed for a
//! while (its app was cut short, the step will never end), is read as it is and passed.
//!
//! The databases are only read, and Antigravity keeps writing to them meanwhile (`db::open`).

mod db;
mod steps;

use std::path::Path;
use std::time::{Duration, SystemTime};

use rusqlite::params;

use super::Problem;
use super::glance::millis;
use super::logs::Step;
use super::map::{About, Msg};
use db::{blob, failed, open, place, reach, unfinished};
pub(crate) use db::{folders, len, locked, stamp, titles};
pub(crate) use steps::Steps;
use steps::{GENERIC, PLANNER_RESPONSE, USER_INPUT};

/// A step Antigravity discarded (`CortexStepStatus` invalid): never read.
const INVALID: i64 = 4;
/// What one step of the import holds at most, as for a log.
const STEP_BYTES: usize = 4 << 20;
const STEP_MSGS: usize = 4096;
/// Steps read by one query: each query is a read transaction of its own, short, and none is open
/// while a step is logged in a1pa.
const ROWS: i64 = 256;
/// How long a conversation stays unchanged before a step still being made in its middle is taken
/// for one its app will never end.
const STILL: Duration = Duration::from_secs(600);

/// Reads a conversation from step `from`, at time `now`. Each step's messages, with the index
/// after its last step and what is known of the conversation so far, go to `step`, which answers
/// whether to go on. Answers where reading stopped (a step still being made waits there; a
/// subagent's conversation is passed whole), or None when Antigravity started writing the
/// database while it was read alone: what was read since the last step logged is dropped, and
/// the next import reads it again.
pub(crate) fn read(
    path: &Path,
    from: u64,
    map: &mut Steps,
    now: SystemTime,
    stopped: &dyn Fn() -> bool,
    step: &mut Step<'_>,
) -> Result<Option<u64>, Problem> {
    let db = open(path)?;
    let sql = failed(path);
    map.trajectory(&db.conn).map_err(&sql)?;
    // A subagent's: never the user's, however it grows.
    let end = reach(&db.conn).map_err(&sql)?;
    if map.about.foreign {
        return Ok(db.holds(path).then_some(end));
    }
    let still = now
        .duration_since(stamp(path).1)
        .is_ok_and(|age| age >= STILL);
    let mut q = db
        .conn
        .prepare(concat!(
            "SELECT idx, step_type, status IN ",
            unfinished!(),
            ", status = ?3, step_payload FROM steps WHERE idx >= ?1 ORDER BY idx LIMIT ?2"
        ))
        .map_err(&sql)?;
    let mut at = from;
    // Allocated: one step's messages, handed over whole and taken anew.
    let mut out = Vec::new();
    let mut bytes = 0;
    loop {
        // Allocated: the words of a failure, once.
        let start = i64::try_from(at)
            .map_err(|_| Problem::Unreadable(format!("{}: step {at}", path.display())))?;
        let mut rows = q.query(params![start, ROWS, INVALID]).map_err(&sql)?;
        let (mut n, mut waits, mut full) = (0, false, false);
        while let Some(row) = rows.next().map_err(&sql)? {
            n += 1;
            let idx = place(row, 0).map_err(&sql)?;
            let kind: i64 = row.get(1).map_err(&sql)?;
            let (making, invalid): (bool, bool) =
                (row.get(2).map_err(&sql)?, row.get(3).map_err(&sql)?);
            if map.wanted(kind) {
                // Passed only when a finished step follows it, all still for a while.
                if making && !(still && idx < end) {
                    waits = true;
                    break;
                }
                if !invalid {
                    // Borrowed: the payload is read where SQLite holds it, only its texts copied.
                    let payload = blob(row.get_ref(4).map_err(&sql)?);
                    let before = out.len();
                    map.step(kind, payload, &mut out);
                    bytes += out[before..].iter().map(|m| m.text.len()).sum::<usize>();
                }
            }
            at = idx + 1;
            full = bytes >= STEP_BYTES || out.len() >= STEP_MSGS;
            if full {
                break;
            }
        }
        // The read transaction ends before the step is logged (the connection stays, idle).
        drop(rows);
        if full {
            if !db.holds(path) {
                return Ok(None);
            }
            bytes = 0;
            if !step(std::mem::take(&mut out), at, map.about())? {
                return Ok(Some(at));
            }
        }
        if stopped() || waits || (n < ROWS && !full) {
            break;
        }
    }
    if !db.holds(path) {
        return Ok(None);
    }
    step(out, at, map.about())?;
    Ok(Some(at))
}

/// What the list shows of a conversation, read without importing it: its user inputs from the
/// first, up to the user's first words; its messages from the last, back to the last one there
/// is. The rest is never read.
pub(crate) fn look(path: &Path, tools: bool, title: Option<&str>) -> Result<About, Problem> {
    let db = open(path)?;
    let sql = failed(path);
    let mut map = Steps::new(tools, millis(stamp(path).1), title);
    map.trajectory(&db.conn).map_err(&sql)?;
    if map.about.foreign {
        return Ok(map.about);
    }
    let mut head = db
        .conn
        .prepare(
            "SELECT step_type, step_payload FROM steps \
             WHERE step_type = ?1 AND status <> ?2 ORDER BY idx",
        )
        .map_err(&sql)?;
    let rows = head.query(params![USER_INPUT, INVALID]).map_err(&sql)?;
    feed(&mut map, rows, |about, _| about.first_user.is_some()).map_err(&sql)?;
    let last = if tools { GENERIC } else { PLANNER_RESPONSE };
    let mut tail = db
        .conn
        .prepare(
            "SELECT step_type, step_payload FROM steps \
             WHERE step_type IN (?1, ?2, ?3) AND status <> ?4 ORDER BY idx DESC",
        )
        .map_err(&sql)?;
    let rows = tail
        .query(params![USER_INPUT, PLANNER_RESPONSE, last, INVALID])
        .map_err(&sql)?;
    feed(&mut map, rows, |_, msgs| !msgs.is_empty()).map_err(&sql)?;
    Ok(map.about)
}

/// Feeds rows (a step's type, its payload) to the map until `enough` says so of what is known
/// and of the messages of the last row.
fn feed(
    map: &mut Steps,
    mut rows: rusqlite::Rows<'_>,
    enough: impl Fn(&About, &[Msg]) -> bool,
) -> rusqlite::Result<()> {
    // Allocated: one row's messages at a time, cleared after each.
    let mut out = Vec::new();
    while let Some(row) = rows.next()? {
        let kind: i64 = row.get(0)?;
        map.step(kind, blob(row.get_ref(1)?), &mut out);
        if enough(&map.about, &out) {
            break;
        }
        out.clear();
    }
    Ok(())
}
