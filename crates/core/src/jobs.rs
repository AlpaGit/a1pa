//! Work a coding agent's CLI runs in the background (a command left running, a watch on one, a
//! subagent of its own): what it says of it as it goes, and the handle to act on it while the
//! CLI's process lives (docs/CONNECTORS.md §6.15).

use crate::BoxFuture;

/// How every report of background work begins (`ToolHost::job_ended`): the engine knows such a
/// report by it, and lets it open a turn even after the user's Stop (docs/MEMORY.md §7.2).
pub const JOB_REPORT: &str = "[Background] ";

/// Whether `text` is a report of background work (`JOB_REPORT`), never a conversation's report
/// of a child titled so ("[Title] Chat <id> ...").
pub fn is_job_report(text: &str) -> bool {
    text.strip_prefix(JOB_REPORT)
        .is_some_and(|rest| !rest.starts_with("Chat "))
}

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
    /// One of the CLI's own subagents that the conversation's track shows (`Subagent`): the call
    /// that started it. The track shows it with its thread, the background work does not (the
    /// engine still counts it as work that runs).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent: Option<String>,
}

/// What a CLI's process lets the engine do with its background work, while it lives.
pub trait JobControl: Send + Sync {
    /// Stops job `id` (the CLI then tells it ended).
    fn stop(&self, id: &str);
    /// The end of job `id`'s output as the CLI keeps it (a few kilobytes, escape sequences
    /// removed). None: the CLI keeps none for it, or its process is gone.
    fn output(&self, id: &str) -> BoxFuture<'static, Option<String>>;
}

/// What a CLI's own subagent told (Claude Code's `Agent` tool, docs/CONNECTORS.md §6.21), by the
/// tool call that started it (`call`, unique in its conversation): shown in the conversation's
/// track and kept beside it, never logged in its journal nor read by a model.
#[derive(Debug, PartialEq, Eq)]
pub enum Subagent {
    /// It started (a call refused before its subagent ran never does): what it was asked to do in
    /// a few words (`what`), its kind as the CLI names it (`general-purpose`, `Explore`…; empty
    /// when the call names none), the task it was given whole, the subagent that started it
    /// (`parent`; None: the turn did), whether it runs in the background, and its CLI's name as
    /// the interfaces say it (`Claude Code`, `Codex`).
    Started {
        call: String,
        what: String,
        kind: String,
        task: String,
        parent: Option<String>,
        background: bool,
        cli: &'static str,
    },
    /// It went on in the background, the turn no longer waiting on it.
    Background { call: String },
    /// It ended, then was given more to do (`task`, the message that resumed it; empty when the
    /// CLI says none): its thread goes on, in the background or not, as a start says it.
    Resumed {
        call: String,
        task: String,
        background: bool,
    },
    /// An entry of its thread: a reply (`Agent`), a tool call (`Tool`), a tool result (`Echo`).
    Entry {
        call: String,
        kind: crate::Kind,
        text: String,
    },
    /// A native request's newly observed counters, deduplicated by message id by the connector.
    /// `request`: first observation; later messages can correct its output. An empty call is
    /// internal CLI work known only from a fresh session's cumulative per-model result.
    Usage {
        call: String,
        model: String,
        usage: crate::Usage,
        request: bool,
        /// This observation supplies the request's final output for the first time.
        completed: bool,
    },
    /// It ended; `ok`: it did not fail.
    Ended { call: String, ok: bool },
}
