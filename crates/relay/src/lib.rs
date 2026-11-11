//! The phone relay (docs/MOBILE.md §3.1 and §8).
//!
//! The engine on the PC opens an outbound WebSocket to a relay; a phone joins it there; no port
//! is opened on the PC. Everything that crosses the relay is encrypted end to end between the PC
//! and the phone before it gets there: the relay pairs sockets by an opaque session id and
//! forwards opaque frames, it reads nothing and stores nothing.
//!
//! - [`server`]: the relay itself (binary `a1pa-relay`), anyone can host it.
//! - [`e2e`]: keys, the pairing offer, the handshake and the record layer, pure and without IO,
//!   mirrored byte for byte by the phone's web app (tweetnacl).
//! - [`client`]: both ends over a relay: the PC endpoint that accepts phones, the phone side
//!   (used by tests, and the reference for the web app), and the [`client::Channel`] they get, a
//!   stream of opaque messages the engine's remote protocol rides on unchanged.
//! - [`http`]: a request head read by hand, plain answers and the upgrade (the relay, and the
//!   engine's own server on the local network).
//! - [`wire`]: what the relay and its clients agree on (paths, notices, close codes).
//! - [`app`]: the phone's web app as a content-addressed bundle, which the relay's host may serve
//!   (static code, never user data).

pub mod app;
pub mod client;
pub mod e2e;
pub mod http;
pub mod server;
pub mod wire;

#[cfg(test)]
mod tests;
