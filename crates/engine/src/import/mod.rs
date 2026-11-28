//! Conversations from other apps (docs/MEMORY.md §9): Claude Code's and Codex's sessions and
//! Antigravity's conversations (its app's and its CLI's) on this computer, the JSONL memory format
//! of docs/MEMORY.md §2.1, and the exports ChatGPT and Claude email (a zip, or its
//! `conversations.json`).
//!
//! Each source conversation becomes one conversation, at its own dates and under its own title.
//! Its messages are logged as they were, oldest first, `imported` (side 1 of the tree: they never
//! delay a turn), with the kinds of docs/MEMORY.md §9: a note saying where the conversation comes
//! from, the user's words, and the other AI's replies (`ai`). Thoughts are never imported. Tool
//! calls and their results come only if the user asks for them: calls as `tool` (shown `ai` to
//! the models, §2.2), results as `echo`, cut to their head and tail like any tool output (§2.5).
//!
//! A conversation remembers its source in its meta (`src`): re-importing never duplicates, it
//! only brings what came since; one the user put in the trash is left out. An import runs in the background, on the engine's runtime, a few
//! sessions at a time, and goes on after a crash or a quit where it stopped.
//!
//! - `logs`, `claude_code`, `codex`: the sessions' logs, read line by line from where the last
//!   import stopped.
//! - `antigravity`, `pb`: Antigravity's conversations, a SQLite database each, read step by step
//!   from where the last import stopped (`pb`: their protobuf, read without its schema).
//! - `export`, `zip`: the websites' exports, streamed one chat at a time.
//! - `jsonl`: the JSONL memory format, copied whole: messages, tree and views.
//! - `detect`: what this computer holds.
//! - `write`: a source conversation into its conversation, step by step.
//! - `job`: the queue of imports, their undo; `run`: one import, a few sessions at once.
//! - `listing`, `glance`: every conversation the import knows of, listed without importing any,
//!   to pick some (`said`: the words of the list, the same in every interface).

mod antigravity;
mod claude_code;
mod codex;
mod detect;
mod export;
mod glance;
mod job;
mod jsonl;
pub mod listing;
mod logs;
mod map;
mod pb;
mod run;
pub mod said;
pub mod worked;
mod write;
/// Also read by a registry agent's install (`agents::install`).
pub(crate) mod zip;

#[cfg(test)]
pub(crate) mod tests;

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

pub use job::tests_home;
pub(crate) use job::{Importer, halt, resume};
pub use listing::{Found, Imported, Importing, Listing, Shelf, State};

use crate::Engine;

/// Where conversations come from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Origin {
    /// Claude Code's sessions (`~/.claude/projects`).
    ClaudeCode,
    /// Codex's sessions (`~/.codex/sessions`, `~/.codex/archived_sessions`).
    Codex,
    /// Antigravity's conversations, its app's and its CLI's
    /// (`~/.gemini/antigravity/conversations`, `~/.gemini/antigravity-cli/conversations`).
    Antigravity,
    /// Conversations in the JSONL memory format of docs/MEMORY.md §2.1 (`~/.unii/projects`).
    Jsonl,
    /// A ChatGPT export.
    ChatGpt,
    /// A Claude export.
    Claude,
}

impl Origin {
    /// The sources this computer may hold, in the order the settings list them.
    pub const LOCAL: [Origin; 4] = [
        Origin::ClaudeCode,
        Origin::Codex,
        Origin::Antigravity,
        Origin::Jsonl,
    ];

    /// The start of its conversations' keys in their metas.
    fn prefix(self) -> &'static str {
        match self {
            Origin::ClaudeCode => "cc",
            Origin::Codex => "codex",
            Origin::Antigravity => "agy",
            Origin::Jsonl => "jsonl",
            Origin::ChatGpt => "chatgpt",
            Origin::Claude => "claude",
        }
    }

    fn key(self, id: &str) -> String {
        format!("{}:{id}", self.prefix())
    }
}

/// What to import.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum What {
    /// Everything a source on this computer holds.
    Local(Origin),
    /// A file the user picked: an export (zip or `conversations.json`), or one session's log.
    File(PathBuf),
    /// Conversations the user picked one by one in the list of what the import knows of
    /// (`listing`).
    Chosen(Vec<Chosen>),
}

/// A file's path typed in a terminal (`~`, or a path from where it runs), when it names a file
/// of this machine: an export to list, the terminal having no file picker.
pub fn typed_file(text: &str) -> Option<PathBuf> {
    let home = directories::BaseDirs::new();
    // An unknown working folder leaves a relative path as typed: it is then no file here.
    let cwd = std::env::current_dir().unwrap_or_default();
    crate::plus::folders::typed(text, home.as_ref().map(|h| h.home_dir()), &cwd)
        .filter(|p| p.is_file())
}

/// A conversation picked in the list (`listing::Found`): its source, and where it is (its log,
/// its folder, or the export holding it).
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Chosen {
    pub origin: Origin,
    pub key: String,
    pub path: PathBuf,
}

/// A source found on this computer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SourceView {
    pub origin: Origin,
    /// Where it is.
    pub place: PathBuf,
    /// Its conversations (sessions holding nothing to import count once looked at).
    pub found: usize,
    /// Those imported, with nothing new since.
    pub done: usize,
    /// Those it holds that no import reads (Antigravity's older conversations, encrypted).
    pub locked: usize,
}

impl SourceView {
    /// Conversations new, or grown since they were imported.
    pub fn pending(&self) -> usize {
        self.found.saturating_sub(self.done)
    }
}

/// The import under way.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Running {
    pub what: What,
    /// Conversations looked at, and how many there are (0: not known yet, an export being read).
    pub done: usize,
    pub total: usize,
    /// Messages logged so far.
    pub messages: u64,
}

/// Why an import did not go through.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Problem {
    /// The file is neither an export of ChatGPT or Claude nor a session's log.
    NotExport,
    /// The file or folder could not be read (the system's words).
    Unreadable(String),
    /// The disk refused a write (the system's words); what was written stays, the next import
    /// goes on from there.
    Disk(String),
}

/// How the last import ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Outcome {
    pub what: What,
    /// The conversations it made (an undo puts them in the trash).
    pub created: Vec<String>,
    /// Conversations imported before that got new messages, or came back from the trash.
    pub updated: usize,
    pub messages: u64,
    /// The user stopped it: what was imported stays, the next import goes on.
    pub stopped: bool,
    pub problem: Option<Problem>,
}

/// Everything the settings show about imports.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ImportView {
    /// The sources found on this computer (only those that exist).
    pub sources: Vec<SourceView>,
    /// The computer was looked at (the sources are known).
    pub scanned: bool,
    pub running: Option<Running>,
    /// What waits for the import running.
    pub queued: Vec<What>,
    pub last: Option<Outcome>,
    /// Tool calls and their results are imported too.
    pub tools: bool,
}

impl Engine {
    /// Looks at this computer for conversations to import; answers with `EngineEvent::Import`.
    pub fn import_scan(&self) {
        job::scan(&self.inner);
    }

    /// Imports a source, now or after the import running (nothing is asked twice).
    pub fn import(&self, what: What) {
        job::push(&self.inner, what);
    }

    /// Stops the import running and what waits: what was imported stays, and importing again
    /// goes on from there.
    pub fn import_stop(&self) {
        job::stop(&self.inner);
    }

    /// Tool calls and their results imported too (from now on), or not.
    pub fn set_import_tools(&self, on: bool) {
        job::set_tools(&self.inner, on);
    }

    pub fn import_view(&self) -> ImportView {
        self.inner.import.view()
    }

    /// The imports as they change: the sources found, the one running and its progress, how the
    /// last one ended (the latest state only; progress comes four times a second at most).
    pub fn import_watch(&self) -> tokio::sync::watch::Receiver<ImportView> {
        self.inner.import.watch()
    }

    /// Undoes the last import: the conversations it made go to the trash (restorable). Importing
    /// again leaves them out, as any conversation the user put in the trash, until restored.
    /// Answers them, for the window's own undo.
    pub fn import_undo(&self) -> Vec<String> {
        let ids = job::take_created(&self.inner);
        // All at once, the list told once: an import may have made thousands.
        let now = crate::conversations::now_ms();
        for id in &ids {
            self.stop(id);
        }
        {
            let mut convs = self.inner.convs.lock();
            for id in &ids {
                convs.update(id, |m| m.trashed = Some(now));
            }
        }
        self.inner.emit_conversations();
        ids
    }

    /// Lists every conversation the import knows of, without importing any: the sources looked
    /// at again, what changed read (the rest kept from the last look). Told as it is read
    /// (`listing_watch`, `import_listing`).
    pub fn import_list(&self) {
        listing::refresh(&self.inner, true);
    }

    /// The list as last told (a client asks for it while it is read). Copied out of its share:
    /// it travels to the client as an answer.
    pub fn import_listing(&self) -> Listing {
        Listing::clone(&self.inner.import.listing.now())
    }

    /// The list as it changes: its rows as they are read, the conversations chosen being
    /// imported, how that ended (the latest state only, one share for every reader).
    pub fn listing_watch(&self) -> tokio::sync::watch::Receiver<std::sync::Arc<Listing>> {
        self.inner.import.listing.watch()
    }

    /// An export (or one session's log) the user picked, listed with the rest.
    pub fn import_list_file(&self, path: PathBuf) {
        listing::add_file(&self.inner, path);
    }

    /// Imports the conversations picked in the list, now or after the import running, by the
    /// same rules as every import: only what is new, never twice, the trash's left out.
    pub fn import_chosen(&self, chosen: Vec<Chosen>) {
        if !chosen.is_empty() {
            job::push(&self.inner, What::Chosen(chosen));
        }
    }

    /// The folder holding `.claude`, `.codex`, `.gemini` and `.unii` (the user's home unless
    /// `A1PA_IMPORT_HOME` says otherwise): tests and demos point it at copies.
    pub fn set_import_home(&self, home: PathBuf) {
        *self.inner.import.home.write() = home;
    }
}
