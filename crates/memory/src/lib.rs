//! A conversation's append-only journal, branches and storage (docs/STORAGE.md).

mod memory;
pub mod store;
pub mod text;

pub use memory::{BASE, HIGH, Maintenance, Memory, NewMsg, PICS, Root, Sent, base_of};
