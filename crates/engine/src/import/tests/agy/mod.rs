//! Antigravity's conversations, on databases written here as Antigravity keeps them (a step's
//! payload encoded by a few lines of protobuf): no real conversation, no network.
//!
//! - `imports`: through the engine, into conversations, and the list.
//! - `reads`: read straight from a database, its files watched.

mod imports;
mod reads;

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::Path;
use std::time::{Duration, SystemTime};

use alpaa_core::Kind;
use rusqlite::{Connection, params};

use super::super::antigravity::{self, Steps};
use super::super::map::Msg;
use super::super::write::Known;
use super::super::{Origin, Problem, Shelf, State, What, detect};
use super::listing::{listed, look, pick, row, settled};
use super::runs::{journal, meta_of, run, start};

const ID: &str = "6f1c2a9e-1111-4222-8333-944455556666";
const SUB: &str = "7a2d3b0f-1111-4222-8333-944455556666";
const LATE: &str = "8b3e4c1a-1111-4222-8333-944455556666";
/// 2026-10-01T10:00:00Z.
const T: u64 = 1_790_848_800;

/// Step types and statuses as Antigravity numbers them.
const USER: i64 = 14;
const REPLY: i64 = 15;
const SYSTEM: i64 = 101;
const GENERIC: i64 = 132;
const PENDING: i64 = 1;
const DONE: i64 = 3;
const CLEARED: i64 = 5;
const GENERATING: i64 = 8;
const WAITING: i64 = 9;

/// A protobuf message, as the wire writes it.
struct Pb(Vec<u8>);

impl Pb {
    fn new() -> Pb {
        Pb(Vec::new())
    }

    fn varint(&mut self, mut v: u64) {
        while v >= 0x80 {
            self.0.push((v as u8) | 0x80);
            v >>= 7;
        }
        self.0.push(v as u8);
    }

    fn int(mut self, n: u32, v: u64) -> Pb {
        self.varint(u64::from(n) << 3);
        self.varint(v);
        self
    }

    fn text(mut self, n: u32, t: &str) -> Pb {
        self.varint((u64::from(n) << 3) | 2);
        self.varint(t.len() as u64);
        self.0.extend_from_slice(t.as_bytes());
        self
    }

    fn msg(mut self, n: u32, m: Pb) -> Pb {
        self.varint((u64::from(n) << 3) | 2);
        self.varint(m.0.len() as u64);
        self.0.extend(m.0);
        self
    }
}

/// A step's payload: its type and status, its metadata (made at `secs` and a half), its body in
/// the field of its type.
fn step(kind: i64, status: i64, secs: u64, body: Pb) -> Vec<u8> {
    let field = match kind {
        USER => 19,
        REPLY => 20,
        SYSTEM => 114,
        _ => 140,
    };
    let created = Pb::new().int(1, secs).int(2, 500_000_000);
    Pb::new()
        .int(1, kind as u64)
        .int(4, status as u64)
        .msg(5, Pb::new().msg(1, created))
        .msg(field, body)
        .0
}

/// What the user wrote, and its items as Antigravity keeps them too.
fn said(text: &str) -> Pb {
    Pb::new().text(2, text).msg(3, Pb::new().text(1, text))
}

/// A reply with its thinking, raw and summed up.
fn reply(text: &str) -> Pb {
    Pb::new()
        .text(1, text)
        .text(3, "a secret plan")
        .text(16, "the raw secret")
        .text(8, text)
}

fn call(name: &str, args: &str) -> Pb {
    Pb::new().text(1, "call_1").text(2, name).text(3, args)
}

fn result(text: &str) -> Pb {
    Pb::new().msg(2, Pb::new().text(1, text))
}

/// A folder's address as Antigravity writes it.
fn uri(dir: &Path) -> String {
    let path = dir.to_string_lossy().replace('\\', "/");
    format!("file:///{}", path.trim_start_matches('/'))
}

/// A conversation's database, kept open for writing while the test runs: its WAL holds what is
/// written, as while Antigravity has it open.
fn conversation(path: &Path, meta: Pb) -> Connection {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let db = Connection::open(path).unwrap();
    db.query_row("PRAGMA journal_mode=WAL", [], |_| Ok(()))
        .unwrap();
    db.execute_batch(
        "PRAGMA wal_autocheckpoint=0;
         CREATE TABLE steps (idx integer, step_type integer NOT NULL DEFAULT 0,
             status integer NOT NULL DEFAULT 0, step_payload blob, PRIMARY KEY (idx));
         CREATE TABLE trajectory_metadata_blob (id text DEFAULT 'main', data blob,
             PRIMARY KEY (id));",
    )
    .unwrap();
    db.execute(
        "INSERT INTO trajectory_metadata_blob (id, data) VALUES ('main', ?1)",
        [meta.0],
    )
    .unwrap();
    db
}

fn put(db: &Connection, idx: i64, kind: i64, status: i64, payload: Vec<u8>) {
    db.execute(
        "INSERT OR REPLACE INTO steps (idx, step_type, status, step_payload) \
         VALUES (?1, ?2, ?3, ?4)",
        params![idx, kind, status, payload],
    )
    .unwrap();
}

/// The steps of a conversation the user had: a request, a reply that ran a command, the
/// command's result, a reminder of Antigravity's, the last reply (its words shown left blank:
/// they are its response's).
fn steps(db: &Connection) {
    put(
        db,
        0,
        USER,
        DONE,
        step(USER, DONE, T, said("Fix the build, please.")),
    );
    let ran =
        reply("I will run the tests.").msg(7, call("run_command", "{\"cmd\":\"cargo test\"}"));
    put(db, 1, REPLY, DONE, step(REPLY, DONE, T + 1, ran));
    put(
        db,
        2,
        GENERIC,
        DONE,
        step(GENERIC, DONE, T + 2, result("test result: ok")),
    );
    let reminder = Pb::new()
        .text(1, "Reminder: work efficiently.")
        .text(3, "work_efficiently_reminder");
    put(db, 3, SYSTEM, DONE, step(SYSTEM, DONE, T + 3, reminder));
    let last = Pb::new().text(1, "The tests pass.").text(8, " \n");
    put(db, 4, REPLY, DONE, step(REPLY, DONE, T + 4, last));
}

fn kinds(msgs: &[Msg]) -> Vec<(Kind, &str)> {
    msgs.iter().map(|m| (m.kind, m.text.as_str())).collect()
}

/// A conversation read from `from` at `now`: its messages, and where reading stopped (None:
/// Antigravity started writing it meanwhile).
fn read_at(
    path: &Path,
    from: u64,
    tools: bool,
    now: SystemTime,
    stopped: &dyn Fn() -> bool,
) -> (Vec<Msg>, Option<u64>) {
    let mut map = Steps::new(tools, 0, None);
    let mut out = Vec::new();
    let reached = antigravity::read(path, from, &mut map, now, stopped, &mut |msgs, _, _| {
        out.extend(msgs);
        Ok(true)
    })
    .unwrap();
    (out, reached)
}

fn read(path: &Path, tools: bool) -> Vec<Msg> {
    read_at(path, 0, tools, SystemTime::now(), &|| false).0
}
