//! Types shared by the memory engine, the connectors and the app engine.
//!
//! No IO and no GPUI here: only the vocabulary every other crate speaks (docs/MEMORY.md,
//! docs/CONNECTORS.md).

mod call;
mod input;
mod jobs;
mod kind;
mod question;
mod repair;
pub mod todos;
mod traffic;
mod work;

pub use call::{
    Ask, Block, BoxFuture, CacheCaps, Caps, End, Event, FAST, ImageCaps, Img, Native, PDF, Past,
    Pick, Provider, Say, Stop, ToolHost, ToolSpec, ULTRAFAST, Usage,
};
pub use input::{Input, PendingInput};
pub use jobs::{JOB_REPORT, Job, JobControl, JobKind, Subagent, is_job_report};
pub use kind::Kind;
pub use question::{Answer, Choice, Question, Questions};
pub use repair::repair_input;
pub use todos::{Todo, TodoState};
pub use traffic::{ModelTraffic, Traffic};
pub use work::{ANSWERED, Approval, CONVERSATION_VAR, Covers, Decision, Mode, Need, Work};

/// The agent's name, as written in the conversation journal.
pub const AGENT: &str = "a1pa";
