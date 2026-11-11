//! One engine per data folder (AGENTS.md, decision of 2026-11-08): the front end that runs it
//! hosts the others. The window hosts when it runs; with no window, the first terminal does.
//! Every other front end (a terminal, later a phone) is a client: it runs no engine of its own,
//! sends its commands to the host's and receives the engine's events. So a conversation shows
//! and moves live in every front end, and each one can write in it, with no lock: there is one
//! engine, and one process per conversation (docs/MEMORY.md §2.4).
//!
//! - `seat`: the folder's claim, an exclusive lock on `<data>/instance.lock`, and the loopback
//!   port the host listens on, with its token, in `<data>/instance.port`. The key is the folder,
//!   never a global name: a throwaway `A1PA_DATA` (screenshots, tests) runs apart from the
//!   user's own.
//! - `wire`: the messages, one JSON value each (a line on the loopback socket).
//! - `commands`: what a front end asks, one line each, run on the engine.
//! - `calls`: a call asked twice runs once.
//! - `server`: the host's side: knocks (a window launched again, a window taking over from a
//!   terminal) and clients; `hub`: what they are sent.
//! - `front`: a front end that hosts or is a client, and switches on its own (the terminal).
//! - `outbox`: what a terminal asked and no host took, kept on disk until one does.
//!
//! Nothing ever shows a "locked" error. A window that starts while a terminal hosts takes over:
//! the terminal stops its turns where they are (as at a quit), keeps what waits for an answer
//! for the window's engine (`waits`), closes every memory, writes its files, lets the folder go,
//! and comes back as a client; what it was asked meanwhile is asked of the window. A host that
//! quits or crashes leaves the folder to one of its clients, which starts the engine; the others
//! come back to it.

mod calls;
mod commands;
mod front;
mod hub;
mod outbox;
mod seat;
mod server;
pub(crate) mod wire;

#[cfg(test)]
mod tests;

/// Under test: the read wait each side of a link left on the socket it reads with, once linked,
/// by the client's number (`Front::waits_left`). None: none, so a quiet link is never cut.
#[cfg(test)]
pub(crate) static LEFT_WAITS: std::sync::Mutex<Vec<(u64, Option<std::time::Duration>)>> =
    std::sync::Mutex::new(Vec::new());

pub(crate) use calls::Calls;
pub use commands::Command;
pub use front::{Front, FrontEvent, LinkState};
pub use seat::{Claim, Knocking, Seat, Who, WindowClaim, claim, claim_window, try_take};
pub use server::{Knocked, Serving};

/// The protocol's version: the messages and the commands as they travel (`wire`, `commands`,
/// and the events and types they carry). Raised with any change to them; the wire test holds
/// the shape it stands for (`tests::the_wire_keeps_its_shape`).
macro_rules! protocol {
    () => {
        "77"
    };
}

/// What two front ends must share to speak: the release and the protocol. Builds of the same
/// release with the same protocol speak, however else their code differs (a terminal rebuilt
/// while the window runs).
pub const BUILD: &str = concat!(env!("CARGO_PKG_VERSION"), "+p", protocol!());
