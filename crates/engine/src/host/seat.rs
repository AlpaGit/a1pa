//! The data folder's claim: whoever holds the exclusive lock on `<data>/instance.lock` hosts the
//! engine (the OS lets the lock go when the process ends, however it ends), and listens on a
//! loopback port written to `<data>/instance.port` with a token of its own: a knock that does
//! not bear it gets no answer (`wire`). Std only, the same on every platform.
//!
//! A window that finds the folder held knocks: a window host comes to the front and the new one
//! quits; a terminal host lets the folder go for it, and the window takes the lock once free. It
//! knocks again until one of the two happens: whoever holds the folder may change meanwhile (a
//! terminal started during a handover, another window launched at the same moment), and two
//! engines never run on one folder. A terminal that finds it held is a client.

use std::fs::{File, OpenOptions, TryLockError};
use std::hash::{BuildHasher, Hasher, RandomState};
use std::io::{BufReader, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use super::wire::{self, Answer, Knock, LINE_MAX};
use super::{BUILD, Knocked, Serving};
use crate::Engine;

/// How often a window that waits for the folder knocks again (shorter under test).
const KNOCK_AGAIN: Duration = if cfg!(test) {
    Duration::from_millis(50)
} else {
    Duration::from_secs(1)
};
/// How long a knock waits for the host's answer (a host that runs answers in milliseconds).
const ANSWER: Duration = if cfg!(test) {
    Duration::from_millis(500)
} else {
    Duration::from_secs(3)
};

/// What kind of front end claims.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Who {
    Window,
    Terminal,
}

/// This process's place among the front ends on its data folder.
pub enum Claim {
    /// It hosts: it starts the engine, then serves the others (`Seat::serve`).
    Host(Seat),
    /// A window runs on this folder and comes to the front (a window launched again): quit.
    Shown,
    /// Another front end hosts: this one is its client.
    Client,
    /// The lock could not even be taken (a folder that can't be written): run all the same.
    Alone,
    /// Another app has a1pa's work (`moving`): no one hosts, however free the folder.
    Moved,
}

/// The folder just locked: held, unless another app has the work. Looked at under the lock: the
/// mark is put by whoever holds it, before it lets go.
fn taken(data: &Path, lock: File) -> Claim {
    match crate::moving::moved(data) {
        Some(_) => Claim::Moved,
        None => Claim::Host(seat(data, lock)),
    }
}

/// The folder held: the lock lives as long as this file stays open.
pub struct Seat {
    pub(crate) lock: File,
    pub(crate) listener: Option<TcpListener>,
    /// What a knock bears to be answered, as `instance.port` holds it.
    pub(crate) token: String,
}

impl Seat {
    /// Serves the other front ends with `engine`, as `who` (a window host shows itself to a
    /// window launched again; a terminal host lets the folder go for it): `knocked` says which.
    pub fn serve(
        self,
        engine: std::sync::Arc<Engine>,
        who: Who,
        knocked: impl Fn(Knocked) + Send + Sync + 'static,
    ) -> Serving {
        super::server::start(self, engine, who, Box::new(knocked))
    }
}

pub fn claim(data: &Path, who: Who) -> Claim {
    let Some(lock) = open_lock(data) else {
        return Claim::Alone;
    };
    match lock.try_lock() {
        Ok(()) => return taken(data, lock),
        Err(TryLockError::WouldBlock) => {}
        Err(TryLockError::Error(e)) => {
            tracing::warn!("host: {}: {e}", data.display());
            return Claim::Alone;
        }
    }
    match who {
        Who::Terminal => Claim::Client,
        Who::Window => Knocking {
            data: data.to_path_buf(),
            lock,
            bench: false,
        }
        .wait(),
    }
}

/// A window's claim that never keeps the window from showing (AGENTS.md §3, "instant or
/// honest"): decided within `patience` as `claim` decides, or `Busy`: the running a1pa does not
/// answer yet (frozen, or letting the folder go). The window then shows a calm state while
/// `Knocking::wait` goes on knocking, off its thread.
pub enum WindowClaim {
    Decided(Claim),
    Busy(Knocking),
}

/// A window still knocking at the running a1pa's door (`WindowClaim::Busy`).
pub struct Knocking {
    data: PathBuf,
    lock: File,
    bench: bool,
}

impl Knocking {
    /// Knocks until this window hosts (the other quit, or let the folder go for it) or the
    /// running window comes to the front (`Claim::Shown`): never a second engine. It blocks.
    pub fn wait(self) -> Claim {
        self.wait_with_status(|_| {})
    }

    pub fn waiting_for_bench(&self) -> bool {
        self.bench
    }

    /// The waiting window can explain a terminal's retained private desktop without starting
    /// a second engine or disconnecting that host's existing clients.
    pub fn wait_with_status(self, mut status: impl FnMut(bool)) -> Claim {
        let mut lock = self.lock;
        loop {
            match window_knocks(
                &self.data,
                lock,
                Instant::now() + Duration::from_secs(60),
                &mut status,
            ) {
                Ok(claim) => return claim,
                Err(still) => lock = still,
            }
        }
    }
}

pub fn claim_window(data: &Path, patience: Duration) -> WindowClaim {
    let Some(lock) = open_lock(data) else {
        return WindowClaim::Decided(Claim::Alone);
    };
    match lock.try_lock() {
        Ok(()) => return WindowClaim::Decided(taken(data, lock)),
        Err(TryLockError::WouldBlock) => {}
        Err(TryLockError::Error(e)) => {
            tracing::warn!("host: {}: {e}", data.display());
            return WindowClaim::Decided(Claim::Alone);
        }
    }
    let mut bench = false;
    match window_knocks(data, lock, Instant::now() + patience, |held| bench = held) {
        Ok(claim) => WindowClaim::Decided(claim),
        Err(lock) => WindowClaim::Busy(Knocking {
            // Owned: the knocking goes on on another thread.
            data: data.to_path_buf(),
            lock,
            bench,
        }),
    }
}

/// The folder, if no one holds it (a host gone: a client takes its place; a scripted window
/// that never knocks at anyone's door).
pub fn try_take(data: &Path) -> Option<Seat> {
    let lock = open_lock(data)?;
    lock.try_lock().ok()?;
    match taken(data, lock) {
        Claim::Host(seat) => Some(seat),
        _ => None,
    }
}

/// Whether a front end holds the data folder `data` (its instance's lock taken), asked read only:
/// the lock file is never made, and a shared lock is taken and let go at once.
pub fn held(data: &Path) -> bool {
    let Ok(lock) = File::open(data.join("instance.lock")) else {
        return false;
    };
    match lock.try_lock_shared() {
        Ok(()) => {
            let _ = lock.unlock();
            false
        }
        Err(_) => true,
    }
}

fn open_lock(data: &Path) -> Option<File> {
    if let Err(e) = std::fs::create_dir_all(data) {
        tracing::warn!("host: {}: {e}", data.display());
        return None;
    }
    OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(data.join("instance.lock"))
        .inspect_err(|e| tracing::warn!("host: {e}"))
        .ok()
}

fn seat(data: &Path, lock: File) -> Seat {
    let token = token();
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
        .and_then(|l| {
            let port = l.local_addr()?.port();
            crate::saver::write_atomic(
                &data.join("instance.port"),
                format!("{port} {token}").as_bytes(),
            )?;
            Ok(l)
        })
        .inspect_err(|e| tracing::warn!("host: no other front end can reach this one: {e}"))
        .ok();
    Seat {
        lock,
        listener,
        token,
    }
}

/// 128 random bits: the hasher's keys come from the system's random source.
fn token() -> String {
    let mut parts = [0u64; 2];
    for (k, part) in parts.iter_mut().enumerate() {
        let mut h = RandomState::new().build_hasher();
        h.write_usize(k);
        h.write_u32(std::process::id());
        *part = h.finish();
    }
    format!("{:016x}{:016x}", parts[0], parts[1])
}

/// A window found the folder held: the host shows itself (a window), or lets it go (a terminal).
/// It knocks again until it hosts or is shown, or `until` (the lock back, to go on later): never
/// a second engine on the folder.
fn window_knocks(
    data: &Path,
    lock: File,
    until: Instant,
    mut status: impl FnMut(bool),
) -> Result<Claim, File> {
    let mut knocked: Option<Instant> = None;
    let mut told = false;
    loop {
        // The host may have quit, or let the folder go for this window.
        if lock.try_lock().is_ok() {
            return Ok(taken(data, lock));
        }
        let left = until.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(lock);
        }
        if knocked.is_none_or(|t| t.elapsed() >= KNOCK_AGAIN) {
            knocked = Some(Instant::now());
            // A host that answers does so in a moment: the knock waits no longer than `until`.
            let answer = ANSWER.min(left).max(Duration::from_millis(50));
            let answer = knock_within(data, Who::Window, 0, answer);
            status(matches!(&answer, Some((Answer::BenchHeld, _))));
            match answer {
                Some((Answer::Shown, _)) => return Ok(Claim::Shown),
                // The terminal lets the folder go: the lock frees in a moment.
                Some((Answer::Leaving, _)) => {}
                Some((Answer::BenchHeld, _)) => {}
                _ if !told => {
                    told = true;
                    tracing::info!("host: the running a1pa does not answer yet; waiting for it");
                }
                _ => {}
            }
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// The port and token in `instance.port`, read anew at each knock: a new host writes its own.
fn instance(data: &Path) -> Option<(u16, String)> {
    let text = std::fs::read_to_string(data.join("instance.port")).ok()?;
    let mut words = text.split_whitespace();
    let port = words.next()?.parse().ok()?;
    Some((port, words.next().unwrap_or_default().to_string()))
}

/// Knocks at the host's port: its answer, and the connection (read, write) if it stays open.
/// No answer (no host yet, another one since, a token changed): None, and the caller knocks
/// again, reading the file anew.
pub(crate) fn knock(
    data: &Path,
    who: Who,
    front: u64,
) -> Option<(Answer, (BufReader<TcpStream>, TcpStream))> {
    knock_within(data, who, front, ANSWER)
}

/// `knock`, waiting `answer` at most for the host's answer.
fn knock_within(
    data: &Path,
    who: Who,
    front: u64,
    answer: Duration,
) -> Option<(Answer, (BufReader<TcpStream>, TcpStream))> {
    let (port, token) = instance(data)?;
    let mut stream = TcpStream::connect_timeout(
        &(Ipv4Addr::LOCALHOST, port).into(),
        Duration::from_millis(300),
    )
    .ok()?;
    let _ = stream.set_nodelay(true);
    // The wait goes on the handle that reads, and is lifted from it: under Windows a cloned
    // socket keeps timeouts of its own, and a client whose reads time out leaves its host.
    let read = stream.try_clone().ok()?;
    read.set_read_timeout(Some(answer)).ok()?;
    let mut reader = BufReader::new(read);
    let hello = Knock {
        a1pa: 1,
        who,
        build: BUILD.to_string(),
        front,
        token,
    };
    wire::send(&mut stream, &hello).ok()?;
    let answer: Answer = wire::recv(&mut reader, LINE_MAX).ok()??;
    reader.get_ref().set_read_timeout(None).ok()?;
    stream.flush().ok()?;
    Some((answer, (reader, stream)))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A running a1pa that holds the folder but does not answer (frozen) never keeps a window
    /// from showing; once it goes, the window hosts.
    #[test]
    fn a_window_shows_at_once_beside_a_frozen_host_and_hosts_once_it_goes() {
        let dir = tempfile::tempdir().unwrap();
        // Holds the lock and listens, but nothing ever answers a knock.
        let Claim::Host(frozen) = claim(dir.path(), Who::Window) else {
            panic!("a fresh folder is free");
        };
        // Decided within its patience rather than on an answer that never comes (without it, the
        // claim would never return): on a thread, 20 s at most here, then the test fails rather
        // than hangs. A tighter wall-clock bound only measured how loaded the machine was.
        let data = dir.path().to_path_buf();
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(claim_window(&data, Duration::from_millis(30)));
        });
        let WindowClaim::Busy(knocking) = rx
            .recv_timeout(Duration::from_secs(20))
            .expect("decided within its patience")
        else {
            panic!("the frozen host can't answer");
        };
        drop(frozen);
        // It knocks until it hosts: 20 s at most here, then the test fails rather than hangs.
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(knocking.wait());
        });
        let claim = rx
            .recv_timeout(Duration::from_secs(20))
            .expect("the window hosts once the frozen one goes");
        assert!(
            matches!(claim, Claim::Host(_)),
            "it hosts once the other goes"
        );
    }
}
