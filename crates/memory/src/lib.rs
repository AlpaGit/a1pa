//! a1pa's memory: a chat that never ends (docs/MEMORY.md), stored as docs/STORAGE.md says.

mod memory;
pub mod prompt;
pub mod store;
pub mod text;
pub mod view;

pub use memory::{
    AGAIN, Attempt, CompactorHost, HIGH, JOBS, Limits, Line, Maintenance, Memory, NewMsg, PICS,
    Root, SEEN, Sent, Snapshot, Summaries, TRIES,
};
