//! A coding agent's work: the folders a CLI's own tools (read, edit, shell…) work in, how
//! freely they act there, and the approvals they ask on the way (docs/CONNECTORS.md §6).
//!
//! Five modes, from the most supervised (Plan: it reads and proposes, it changes nothing) to the
//! freest, and full access by default.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// How freely a conversation's coding agent acts.
///
/// The names are stored on disk: never rename them. The default is never written.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    /// Reads and proposes a plan; changes nothing ("Run the plan" carries it out in the mode
    /// before it, `alpaa_engine::plus::plan`).
    // TEMP: the real trial of Plan and "Run the plan" with Codex (read-only) and an ACP agent;
    // Claude Code's was made on 2026-11-11 (waits for: the user's approval of a Codex trial, an
    // ACP agent installed here).
    Plan,
    /// Asks before commands and file changes.
    Supervised,
    /// File changes in its folders go; other actions ask.
    Edits,
    /// The provider's own review approves routine actions; the others still ask.
    Auto,
    /// Nothing is asked.
    #[default]
    Full,
}

impl Mode {
    /// From the most supervised to the freest.
    pub const ALL: [Mode; 5] = [
        Mode::Plan,
        Mode::Supervised,
        Mode::Edits,
        Mode::Auto,
        Mode::Full,
    ];

    /// The default, which a conversation never stores.
    pub fn is_default(&self) -> bool {
        *self == Mode::Full
    }

    /// The mode a coding agent that works in `offered` modes runs in for this one: itself when
    /// offered, else the nearest more supervised (asking more than the user chose, never less),
    /// else the nearest freer. None: it offers no mode.
    pub fn within(self, offered: &[Mode]) -> Option<Mode> {
        if offered.contains(&self) {
            return Some(self);
        }
        let at = Mode::ALL.iter().position(|m| *m == self)?;
        let below = Mode::ALL[..at].iter().rev();
        let above = Mode::ALL[at + 1..].iter();
        below.chain(above).find(|m| offered.contains(m)).copied()
    }
}

/// Where a call's coding agent works, and how freely: a conversation linked to folders.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Work {
    folders: Vec<PathBuf>,
    pub mode: Mode,
    /// Where a1pa keeps the files of the user's messages, which a message names by their path:
    /// the agent reads them there without asking, in every mode. None: not told.
    kept: Option<PathBuf>,
    /// a1pa's skills for this conversation, as a plugin folder its CLI loads (`skills`). None:
    /// none.
    skills: Option<PathBuf>,
    /// The folders hold a stranger's code the user has not let run yet (a pull request from a
    /// fork, its setup held): the agent loads none of the settings or hooks they carry.
    stranger: bool,
    /// The conversation the work is for, by its id: its CLI's shell carries it
    /// (`CONVERSATION_VAR`), so a1pa's command line typed there knows whose child it starts.
    conversation: Option<String>,
}

/// The variable a CLI's environment carries for a1pa's command line: the conversation's id.
pub const CONVERSATION_VAR: &str = "A1PA_CONVERSATION";

impl Work {
    /// The first folder is the working directory, the others are reachable beside it. None: no
    /// folder, so no work (a pure chat).
    pub fn new(folders: Vec<PathBuf>, mode: Mode) -> Option<Work> {
        (!folders.is_empty()).then_some(Work {
            folders,
            mode,
            kept: None,
            skills: None,
            stranger: false,
            conversation: None,
        })
    }

    /// The same work, running in `folders` instead of its original list. None: empty list.
    pub fn with_folders(self, folders: Vec<PathBuf>) -> Option<Work> {
        (!folders.is_empty()).then_some(Work { folders, ..self })
    }

    /// The same work, in folders that hold a stranger's code not let run yet.
    pub fn from_stranger(self) -> Work {
        Work {
            stranger: true,
            ..self
        }
    }

    /// Whether the folders hold a stranger's code not let run yet: their settings and hooks stay
    /// unread.
    pub fn stranger(&self) -> bool {
        self.stranger
    }

    /// The same work, told where a1pa keeps the files of the user's messages (`kept`).
    pub fn reading(self, kept: PathBuf) -> Work {
        Work {
            kept: Some(kept),
            ..self
        }
    }

    /// Where a1pa keeps the files of the user's messages, for the agent to read.
    pub fn kept(&self) -> Option<&Path> {
        self.kept.as_deref()
    }

    /// The same work, for conversation `id` (its CLI's shell carries it).
    pub fn of_conversation(self, id: String) -> Work {
        Work {
            conversation: Some(id),
            ..self
        }
    }

    /// The variable a CLI's environment carries for the conversation the work is for, if any.
    pub fn conversation_env(&self) -> Option<(&'static str, &str)> {
        self.conversation
            .as_deref()
            .map(|id| (CONVERSATION_VAR, id))
    }

    /// The same work, with a1pa's skills in plugin folder `dir`: a folder of skills (`skills/<name>/SKILL.md`) its CLI loads for the call.
    pub fn with_skills(self, dir: PathBuf) -> Work {
        Work {
            skills: Some(dir),
            ..self
        }
    }

    /// a1pa's skills for the call, as a plugin folder (its `skills` folder holds them).
    pub fn skills(&self) -> Option<&Path> {
        self.skills.as_deref()
    }

    /// Where the agent works: its working directory.
    pub fn cwd(&self) -> &Path {
        // INVARIANT: `new` never makes a work without a folder.
        &self.folders[0]
    }

    /// The other folders, in their order.
    pub fn extra(&self) -> &[PathBuf] {
        &self.folders[1..]
    }

    pub fn folders(&self) -> &[PathBuf] {
        &self.folders
    }
}

/// What an action asks leave for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Need {
    /// A shell command.
    Command,
    /// A file change.
    Edit,
    /// A read outside what the mode lets it read.
    Read,
    /// Anything else: the network, an MCP tool, more access, the end of a plan.
    Other,
}

/// An action a CLI's own tools want to take, waiting on the user. It travels to every front end
/// (the window, a terminal), as the engine's events do.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Approval {
    /// The CLI's id for the request: unique within its call.
    pub id: String,
    pub need: Need,
    /// The tool as the CLI names it (`Bash`, `Edit`, `commandExecution`, `fileChange`…).
    pub tool: String,
    /// What it would do, to show as is: the command, the file and its change, the access asked.
    pub what: String,
    /// Why it asks, as the CLI words it (a rule that asks, a sandbox it would leave), if it does.
    pub why: Option<String>,
    /// The action's input as the CLI gave it, for a closer look.
    pub input: serde_json::Value,
    /// What allowing it for the turn covers, shown on its card before that is chosen.
    #[serde(default)]
    pub covers: Covers,
}

/// What "allow for this turn" covers until the call ends, as the connector answers it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Covers {
    /// Not known to a1pa (a mode or folders the agent grants, a form's server, an access that
    /// both answers grant alike, a value missing): the card claims nothing rather than too much.
    #[default]
    Unknown,
    /// Every request of the same need (every command, every file change): what a1pa answers
    /// itself for the rest of the call.
    Need,
    /// Every request of the same tool, as the approval names it.
    Tool,
    /// The patterns the agent adds for the rest of the call, in its own words (`git tag *`,
    /// `Read(//d/work/**)`).
    Patterns(Vec<String>),
}

/// The user's answer to an approval.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Decision {
    /// This action, once.
    Allow,
    /// This action, and the ones like it until the call ends (each call is a fresh session).
    AllowTurn,
    /// Not this action: the agent is told the user declined it, and goes on.
    Deny,
    /// Not this action: the user wrote a message instead of answering, which goes to the same
    /// call when it can take it (else to the next one). The agent is told so in `ANSWERED`, its
    /// message after it. The engine's own answer
    /// (a front end answers with the three others).
    Answered,
}

impl Decision {
    /// Whether the action goes.
    pub fn allows(self) -> bool {
        matches!(self, Decision::Allow | Decision::AllowTurn)
    }
}

/// What the agent is told of an action declined by the user's message (`Decision::Answered`),
/// word for word, in English as every prompt is.
pub const ANSWERED: &str =
    "The user answered with a message instead of approving. Their message follows.";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn full_access_is_the_default_and_never_stored() {
        assert_eq!(Mode::default(), Mode::Full);
        assert!(Mode::Full.is_default());
        assert!(!Mode::Auto.is_default());
        // An agent without Auto runs it as Edits; one with Full only, as Full.
        let no_auto = [Mode::Supervised, Mode::Edits, Mode::Full];
        assert_eq!(Mode::Auto.within(&no_auto), Some(Mode::Edits));
        assert_eq!(Mode::Full.within(&no_auto), Some(Mode::Full));
        assert_eq!(Mode::Supervised.within(&[Mode::Full]), Some(Mode::Full));
        assert_eq!(Mode::Auto.within(&[]), None);
        // Plan on an agent without it: the most supervised it has, never freer than needed.
        assert_eq!(Mode::Plan.within(&no_auto), Some(Mode::Supervised));
        let names: Vec<String> = Mode::ALL
            .iter()
            .map(|m| serde_json::to_string(m).unwrap())
            .collect();
        assert_eq!(
            names,
            [
                r#""plan""#,
                r#""supervised""#,
                r#""edits""#,
                r#""auto""#,
                r#""full""#
            ]
        );
        assert_eq!(
            serde_json::from_str::<Mode>(r#""edits""#).unwrap(),
            Mode::Edits
        );
    }

    #[test]
    fn a_work_has_a_folder() {
        assert_eq!(Work::new(Vec::new(), Mode::Full), None);
        let w = Work::new(vec!["a".into(), "b".into(), "c".into()], Mode::Auto).unwrap();
        assert_eq!(w.cwd(), Path::new("a"));
        assert_eq!(w.extra(), [PathBuf::from("b"), PathBuf::from("c")]);
        assert_eq!(w.folders().len(), 3);
    }
}
