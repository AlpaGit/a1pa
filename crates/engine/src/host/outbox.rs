//! What a terminal asked and no host took (another build holds the folder, a handover under way,
//! the terminal quit before an answer came), kept on disk so that none of it is lost
//! (AGENTS.md §3): `<data>/outbox/<front>.json`, beside `<front>.lock`, which its terminal holds
//! while it lives. Only what still means something later goes there (`Command::lasting`): a
//! message, a draft, a new conversation, a choice. The files exist only while something waits.
//!
//! A host takes in what a terminal that is gone left: when it starts serving, and each time a
//! client goes. Each call keeps its name, so one that reached a host already runs once (`Calls`).

use std::fs::{File, OpenOptions};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::Duration;

use super::calls::{self, CallId};
use super::commands::{At, Command};
use super::server::Gate;
use crate::Engine;
use crate::drafts::Writer;

/// A call kept: its name, and the command.
pub(crate) type Entry = (CallId, Command);

/// How long a quitting terminal waits for its outbox to be written (shorter under test).
const FLUSH_WAIT: Duration = if cfg!(test) {
    Duration::from_millis(300)
} else {
    Duration::from_secs(2)
};

enum Job {
    Keep(Vec<Entry>),
    Flush(Vec<Entry>, Sender<()>),
}

/// A terminal's outbox, written off its screen's thread.
pub(super) struct Outbox {
    tx: Sender<Job>,
}

impl Outbox {
    pub(super) fn new(data: &Path, me: Writer) -> Outbox {
        let (tx, rx) = mpsc::channel();
        let file = Files::new(data, me);
        if let Err(e) = std::thread::Builder::new()
            .name("a1pa-outbox".into())
            .spawn(move || write(rx, file))
        {
            tracing::error!("outbox: {e}");
        }
        Outbox { tx }
    }

    /// From now on, what waits is `entries` (none: the files go).
    pub(super) fn keep(&self, entries: Vec<Entry>) {
        let _ = self.tx.send(Job::Keep(entries));
    }

    /// `entries`, written before this returns (the terminal quits).
    pub(super) fn flush(&self, entries: Vec<Entry>) {
        let (done, wait) = mpsc::channel();
        if self.tx.send(Job::Flush(entries, done)).is_ok() {
            let _ = wait.recv_timeout(FLUSH_WAIT);
        }
    }
}

/// One front end's files.
struct Files {
    json: PathBuf,
    lock_path: PathBuf,
    /// Held while the outbox holds something: a host leaves it alone then.
    lock: Option<File>,
}

impl Files {
    fn new(data: &Path, me: Writer) -> Files {
        let dir = data.join("outbox");
        Files {
            json: dir.join(format!("{me:016x}.json")),
            lock_path: dir.join(format!("{me:016x}.lock")),
            lock: None,
        }
    }

    fn put(&mut self, entries: &[Entry]) {
        if entries.is_empty() {
            if self.lock.is_some() {
                let _ = std::fs::remove_file(&self.json);
                self.lock = None;
                let _ = std::fs::remove_file(&self.lock_path);
            }
            return;
        }
        if self.lock.is_none() {
            self.lock = hold(&self.lock_path);
        }
        let written = serde_json::to_vec(entries)
            .map_err(std::io::Error::other)
            .and_then(|bytes| crate::saver::write_atomic(&self.json, &bytes));
        if let Err(e) = written {
            tracing::error!("outbox: {}: {e}", self.json.display());
        }
    }
}

fn write(rx: Receiver<Job>, mut files: Files) {
    while let Ok(mut job) = rx.recv() {
        // Only the latest state matters: what came meanwhile replaces it.
        while !matches!(job, Job::Flush(..)) {
            match rx.try_recv() {
                Ok(next) => job = next,
                Err(_) => break,
            }
        }
        match job {
            Job::Keep(entries) => files.put(&entries),
            Job::Flush(entries, done) => {
                files.put(&entries);
                // The lock goes with the process; the files stay for a host to take in.
                let _ = done.send(());
                return;
            }
        }
    }
}

/// Opens and locks `path`; None if it can't be had (the outbox is written all the same).
fn hold(path: &Path) -> Option<File> {
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let file = OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(path)
        .ok()?;
    file.try_lock().ok()?;
    Some(file)
}

/// What terminals that are gone left, run on `engine`, in order, each call once, while `gate`
/// lets commands run; off the caller's thread. What a handover or a quit stops stays on disk,
/// for the next host.
pub(super) fn adopt(engine: &Arc<Engine>, gate: Gate) {
    let engine = engine.clone();
    let spawned = std::thread::Builder::new()
        .name("a1pa-outbox-in".into())
        .spawn(move || {
            let dir = engine.inner.paths.data.join("outbox");
            let Ok(entries) = std::fs::read_dir(&dir) else {
                return;
            };
            let mut left: Vec<PathBuf> = entries
                .flatten()
                .map(|e| e.path())
                .filter(|p| p.extension().is_some_and(|x| x == "json"))
                .collect();
            // One still held may be a host letting the folder go, about to write back what it
            // did not run: tried again a few times (a live terminal's stays held, and waits).
            for _ in 0..HELD_TRIES {
                let mut held = Vec::new();
                for json in left {
                    match take_in(&engine, &gate, &json) {
                        Taken::Done => {}
                        Taken::Held => held.push(json),
                        Taken::Stopped => return,
                    }
                }
                if held.is_empty() {
                    return;
                }
                left = held;
                std::thread::sleep(HELD_AGAIN);
            }
        });
    if let Err(e) = spawned {
        tracing::error!("outbox: {e}");
    }
}

/// How often, and how far apart, an outbox still held is tried again.
const HELD_TRIES: u32 = 10;
const HELD_AGAIN: Duration = Duration::from_millis(200);

/// What became of one outbox.
enum Taken {
    /// Run (or nothing to run, or another build's, kept as it is).
    Done,
    /// Its lock is held: its terminal lives, or a host letting go writes it back.
    Held,
    /// The host stopped running commands: what it did not run is written back.
    Stopped,
}

/// An outbox an earlier build wrote, before a message had files: its messages read with none
/// (the build that wrote it will not run again to take them in).
fn before_files(bytes: &[u8]) -> Option<Vec<Entry>> {
    let mut entries: serde_json::Value = serde_json::from_slice(bytes).ok()?;
    for entry in entries.as_array_mut()? {
        let Some(command) = entry.get_mut(1).and_then(|c| c.as_object_mut()) else {
            continue;
        };
        for (name, args) in command.iter_mut() {
            if (name == "send" || name == "send_now")
                && let Some(args) = args.as_object_mut()
            {
                // Allocated: the empty list the message now names.
                args.entry("files")
                    .or_insert_with(|| serde_json::Value::Array(Vec::new()));
            }
        }
    }
    serde_json::from_value(entries).ok()
}

/// One outbox, if its terminal is gone (its lock is free).
fn take_in(engine: &Engine, gate: &Gate, json: &Path) -> Taken {
    let lock_path = json.with_extension("lock");
    let Some(lock) = hold(&lock_path) else {
        return Taken::Held;
    };
    let entries = match std::fs::read(json) {
        Ok(bytes) => match serde_json::from_slice::<Vec<Entry>>(&bytes) {
            Ok(entries) => entries,
            Err(e) => match before_files(&bytes) {
                Some(entries) => entries,
                // Another build's: kept as it is, never lost; that build takes it in.
                None => {
                    tracing::warn!("outbox: {} kept as it is: {e}", json.display());
                    return Taken::Done;
                }
            },
        },
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
            tracing::warn!("outbox: {}: {e}", json.display());
            return Taken::Done;
        }
        Err(_) => Vec::new(),
    };
    let mut ran = 0;
    for (id, command) in &entries {
        let at = At {
            engine,
            writer: id.0,
            again: None,
            from: Some(*id),
            conn: 0,
        };
        let run = || {
            let command = command.clone();
            if command.once() {
                engine.inner.calls.once(*id, || command.run(&at))
            } else {
                calls::caught(|| command.run(&at))
            }
        };
        if gate.run(run).is_none() {
            break;
        }
        ran += 1;
    }
    if ran < entries.len() {
        let left = serde_json::to_vec(&entries[ran..])
            .map_err(std::io::Error::other)
            .and_then(|bytes| crate::saver::write_atomic(json, &bytes));
        if let Err(e) = left {
            tracing::error!("outbox: {}: {e}", json.display());
        }
        return Taken::Stopped;
    }
    let _ = std::fs::remove_file(json);
    drop(lock);
    let _ = std::fs::remove_file(&lock_path);
    Taken::Done
}

#[cfg(test)]
mod tests {
    /// A message an earlier build left in an outbox, before messages had files: taken in, with
    /// none.
    #[test]
    fn an_outbox_from_before_files_is_taken_in_with_none() {
        let old = br#"[[[1,1],{"send":{"id":"c","text":"hi"}}],[[1,2],{"stop":{"id":"c"}}]]"#;
        let entries = super::before_files(old).unwrap();
        assert!(
            matches!(&entries[0].1, super::Command::send { text, files, .. } if text == "hi" && files.is_empty())
        );
        assert_eq!(entries.len(), 2);
    }
}
