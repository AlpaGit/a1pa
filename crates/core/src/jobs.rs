//! Work a coding agent's CLI runs in the background (a command left running, a watch on one, a
//! subagent of its own): what it says of it as it goes, and the handle to act on it while the
//! CLI's process lives (docs/CONNECTORS.md §6.15).

use crate::BoxFuture;

/// What kind of work runs in the background, as the CLI names it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum JobKind {
    /// A shell command left running (a dev server, a long build).
    Command,
    /// A watch on a command's output, that wakes the agent on what it waits for.
    Monitor,
    /// A subagent of the CLI's own.
    Agent,
    /// Work of another kind the CLI names (an MCP server's task, one on a remote machine).
    Other,
}

/// One piece of background work. Cloned: a few short strings, told to the engine at each change.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Job {
    /// The CLI's id for it: unique in its process.
    pub id: String,
    pub kind: JobKind,
    /// What it does, in the CLI's words (a command's description, its command line).
    pub what: String,
    /// When it began, in milliseconds since the epoch (when the CLI first told it).
    pub since: i64,
}

/// What a CLI's process lets the engine do with its background work, while it lives.
pub trait JobControl: Send + Sync {
    /// Stops job `id` (the CLI then tells it ended).
    fn stop(&self, id: &str);
    /// The end of job `id`'s output as the CLI keeps it (a few kilobytes, escape sequences
    /// removed). None: the CLI keeps none for it, or its process is gone.
    fn output(&self, id: &str) -> BoxFuture<'static, Option<String>>;
}
