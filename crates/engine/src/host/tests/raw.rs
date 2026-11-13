//! The protocol spoken by hand: a client bearing the folder's token or not, a host of another
//! build, a host that stops reading.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::Path;
use std::time::{Duration, Instant};

use serde::Serialize;

use super::super::BUILD;
use super::super::seat::{Claim, Seat, Who, claim};
use super::super::wire::{self, Answer, Knock, Out};
use crate::EngineEvent;

/// The port and the token `instance.port` holds.
pub(super) fn instance(data: &Path) -> (u16, String) {
    let text = std::fs::read_to_string(data.join("instance.port")).unwrap();
    let mut words = text.split_whitespace();
    let port = words.next().unwrap().parse().unwrap();
    (port, words.next().unwrap_or_default().to_string())
}

pub(super) struct Raw {
    pub r: BufReader<TcpStream>,
    pub s: TcpStream,
}

/// The longest a read waits, and a wait for a line in all.
const READ: Duration = Duration::from_secs(20);

impl Raw {
    /// Connects to the host and knocks as a terminal of this build, bearing `token`.
    pub fn knock(data: &Path, token: &str, front: u64) -> Raw {
        let (port, _) = instance(data);
        let s = TcpStream::connect(("127.0.0.1", port)).unwrap();
        // On the handle that reads: under Windows a cloned socket keeps timeouts of its own.
        let r = s.try_clone().unwrap();
        r.set_read_timeout(Some(READ)).unwrap();
        // A host that stops reading never holds a write (a flood, a call) for ever either.
        s.set_write_timeout(Some(READ)).unwrap();
        let mut raw = Raw {
            r: BufReader::new(r),
            s,
        };
        raw.send(&Knock {
            a1pa: 1,
            who: Who::Terminal,
            build: BUILD.to_string(),
            front,
            token: token.to_string(),
        });
        raw
    }

    pub fn send<T: Serialize>(&mut self, v: &T) {
        let _ = wire::send(&mut self.s, v);
    }

    /// The next line; None at the end of the stream (or a read that fails).
    pub fn line(&mut self) -> Option<String> {
        let mut l = String::new();
        match self.r.read_line(&mut l) {
            Ok(0) | Err(_) => None,
            Ok(_) => Some(l),
        }
    }

    /// The first line that `f` accepts, `READ` at most in all, whatever else comes meanwhile;
    /// fails saying `what` otherwise.
    pub fn until(&mut self, what: &str, f: impl Fn(&str) -> bool) -> String {
        let end = Instant::now() + READ;
        let line = loop {
            let left = end.saturating_duration_since(Instant::now());
            assert!(!left.is_zero(), "never came: {what}");
            self.read_within(left);
            match self.line() {
                Some(l) if f(&l) => break l,
                Some(_) => {}
                None => panic!("never came: {what}"),
            }
        };
        self.read_within(READ);
        line
    }

    /// Whether the host closes the connection within `wait` (what it sent before is read and
    /// dropped): false if it stays open.
    pub fn closed_within(&mut self, wait: Duration) -> bool {
        let end = Instant::now() + wait;
        let mut buf = vec![0u8; 64 * 1024];
        let closed = loop {
            let left = end.saturating_duration_since(Instant::now());
            if left.is_zero() {
                break false;
            }
            // Each read waits what is left, never more: `wait` is the whole wait.
            self.read_within(left);
            match self.r.read(&mut buf) {
                Ok(0) => break true,
                Ok(_) => {}
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => break false,
                Err(e) if e.kind() == std::io::ErrorKind::TimedOut => break false,
                Err(_) => break true,
            }
        };
        self.read_within(READ);
        closed
    }

    /// The reading handle's timeout: `left`, `READ` at most (a zero would mean none at all).
    fn read_within(&self, left: Duration) {
        let wait = left.clamp(Duration::from_millis(1), READ);
        let _ = self.r.get_ref().set_read_timeout(Some(wait));
    }
}

/// Holds the folder as a host would, and answers every knock with `answer` (from a thread);
/// `then` runs on each connection after that.
fn fake_host(data: &Path, answer: fn() -> Answer, then: fn(TcpStream)) -> Seat {
    let Claim::Host(mut seat) = claim(data, Who::Terminal) else {
        panic!("the fake host must hold the folder");
    };
    let listener: TcpListener = seat.listener.take().expect("a port");
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            std::thread::spawn(move || {
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let _: Option<Knock> = wire::recv(&mut reader, wire::KNOCK_MAX).ok().flatten();
                let _ = wire::send(&mut stream, &answer());
                then(stream);
            });
        }
    });
    seat
}

/// A host of another build: it says so, and closes.
pub(super) fn other_build(data: &Path) -> Seat {
    fake_host(
        data,
        || Answer::OtherBuild {
            build: "9.9.9+other".into(),
        },
        drop,
    )
}

/// A host that welcomes, then never reads a line again (frozen).
pub(super) fn deaf_host(data: &Path) -> Seat {
    fake_host(
        data,
        || Answer::Welcome {
            config: Box::default(),
            engine: 1,
        },
        |mut stream| {
            // What follows a welcome, then nothing read ever again.
            let _ = wire::send(&mut stream, &Out::List(Vec::new()));
            let _ = wire::send(
                &mut stream,
                &Out::Event(EngineEvent::Connectors(Vec::new())),
            );
            std::thread::sleep(Duration::from_secs(120));
            drop(stream);
        },
    )
}

/// Writes `bytes` with no end of line.
pub(super) fn flood(s: &mut TcpStream, bytes: usize) {
    let chunk = vec![b'a'; 64 * 1024];
    let mut left = bytes;
    while left > 0 {
        let n = left.min(chunk.len());
        if s.write_all(&chunk[..n]).is_err() {
            return;
        }
        left -= n;
    }
}
