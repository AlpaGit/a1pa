//! Types shared by the memory engine, the connectors and the app engine.
//!
//! No IO and no GPUI here: only the vocabulary every other crate speaks (docs/MEMORY.md,
//! docs/CONNECTORS.md).

mod admission;
mod call;
mod input;
mod jobs;
mod kind;
mod part;
mod question;
mod repair;
pub mod todos;
mod traffic;
mod work;

pub use admission::{Admission, Queued};
pub use call::{
    Ask, Block, BoxFuture, CacheCaps, Caps, End, Event, FAST, ImageCaps, Img, Native, PDF, Past,
    Pick, Provider, Say, Stop, Thread, ToolHost, ToolSpec, ULTRAFAST, Usage,
};
pub use input::{Input, PendingInput};
pub use jobs::{Job, JobControl, JobKind, Subagent};
pub use kind::Kind;
pub use part::Part;
pub use question::{Answer, Choice, Question, Questions};
pub use repair::repair_input;
pub use todos::{Todo, TodoState};
pub use traffic::{ModelTraffic, Traffic};
pub use work::{ANSWERED, Approval, CONVERSATION_VAR, Covers, Decision, Mode, Need, Work};

/// The agent's name, as written in every log and summary forever (docs/MEMORY.md §2.3).
pub const AGENT: &str = "a1pa";

/// Sizes are UTF-8 bytes, never tokens (docs/MEMORY.md §1).
pub fn bytes(text: &str) -> usize {
    text.len()
}
