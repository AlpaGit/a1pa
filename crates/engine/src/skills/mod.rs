//! Skills (docs/CONNECTORS.md §6.12): instructions in Markdown, a `name` and a `description` in
//! a header (the `SKILL.md` format Claude Code and Codex read), the body in English. a1pa ships
//! some (`BUILT_IN`, in the binary); the user's own live in `skills/<name>/SKILL.md` beside the
//! settings file, read again each time they are asked for, and one of the same name replaces
//! a built-in one.
//!
//! Each skill has a state for a conversation, worked out by a1pa from what it knows already
//! (`state`): absent (not even listed), offered (its name and description, the agent loads it
//! when the task matches) or present (meant to be followed in every task), with what made it
//! so (`Reason`). The user sets each one to follow its conditions (`Auto`), or to be always
//! present, offered only, or off.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde::{Deserialize, Serialize};

mod deliver;
pub(crate) mod engine;
pub mod facts;
mod head;
pub mod said;
pub mod turn;

pub use deliver::{Given, materialize, prune, prune_in_background};
pub use engine::{SkillView, Skills, show_folder};
pub use facts::Facts;

/// The skills a1pa ships, by name, as their files say them.
pub const BUILT_IN: &[(&str, &str)] = &[
    (
        "natural-writing",
        include_str!("../../skills/natural-writing.md"),
    ),
    (
        "unfinished-work",
        include_str!("../../skills/unfinished-work.md"),
    ),
    (
        "frontend-design",
        include_str!("../../skills/frontend-design.md"),
    ),
    ("testing", include_str!("../../skills/testing.md")),
    ("rust", include_str!("../../skills/rust.md")),
    ("agents-md", include_str!("../../skills/agents-md.md")),
    (
        "quiet-windows",
        include_str!("../../skills/quiet-windows.md"),
    ),
    (
        "windows-shell",
        include_str!("../../skills/windows-shell.md"),
    ),
    (
        "parallel-agents",
        include_str!("../../skills/parallel-agents.md"),
    ),
    (
        "adversarial-review",
        include_str!("../../skills/adversarial-review.md"),
    ),
    // Where the `ask` tool is (`questions`): decisions as cards, never as a list in a reply.
    ("decisions", include_str!("../../skills/decisions.md")),
    // Orchestration, by the conversation tools (`subchats`): offered everywhere. Each reads the
    // ready-made agents and the user's presets, with their notes, in `list_models`.
    ("handoff", include_str!("../../skills/handoff.md")),
    (
        "second-opinion",
        include_str!("../../skills/second-opinion.md"),
    ),
    ("committee", include_str!("../../skills/committee.md")),
    // Leading work through other chats: present while the conversation holds one it started
    // (`leads`).
    ("orchestrator", include_str!("../../skills/orchestrator.md")),
    // Where nothing is in production yet (`Cutover`): the project's, or the feature's.
    ("hardcutover", include_str!("../../skills/hardcutover.md")),
    (
        "hardcutover-feature",
        include_str!("../../skills/hardcutover-feature.md"),
    ),
];

/// The built-in skill of the adversarial review: its state is the review's (`Situation::review`),
/// set where the review is, never by a mode of its own.
pub const REVIEW: &str = "adversarial-review";

/// The built-in skills of a hard cutover: their state is what the user said of the project and
/// of the conversation (`Situation::cutover`), never a mode of their own.
pub const CUTOVER: &str = "hardcutover";
pub const CUTOVER_FEATURE: &str = "hardcutover-feature";

/// Where nothing is in production yet, as the user said it (`cutover::of`).
// Copy: a tag, read by value.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Cutover {
    /// Everything keeps its compatibility (the project in production, the conversation as it).
    #[default]
    None,
    /// The project is in development: every change is a hard cutover.
    Project,
    /// The project is in production, the conversation's feature is not yet.
    Feature,
}

/// How the user wants a skill. Copied: a tag.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    /// As its conditions say (`state`).
    #[default]
    Auto,
    Present,
    Offered,
    Off,
}

impl Mode {
    pub const ALL: [Mode; 4] = [Mode::Auto, Mode::Present, Mode::Offered, Mode::Off];

    pub fn is_default(&self) -> bool {
        *self == Mode::Auto
    }
}

/// A skill's mode as the settings file holds it: one this version knows, or one a newer
/// version wrote, kept as it is (and followed as Auto here). Cloned with the settings.
#[derive(Clone, Debug, PartialEq)]
pub enum Setting {
    Known(Mode),
    Other(toml::Value),
}

impl Setting {
    /// The mode this version follows.
    pub fn mode(&self) -> Mode {
        match self {
            Setting::Known(m) => *m,
            Setting::Other(_) => Mode::Auto,
        }
    }
}

impl Serialize for Setting {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        match self {
            Setting::Known(m) => m.serialize(s),
            Setting::Other(v) => v.serialize(s),
        }
    }
}

impl<'de> Deserialize<'de> for Setting {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Setting, D::Error> {
        let v = toml::Value::deserialize(d)?;
        // Cloned: kept as it is when this version does not know it.
        Ok(match v.clone().try_into() {
            Ok(m) => Setting::Known(m),
            Err(_) => Setting::Other(v),
        })
    }
}

/// A skill's state for a conversation. Copied: a tag.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum State {
    Absent,
    Offered,
    Present,
}

/// What made a skill present: a file in a folder of the conversation, or the folder itself.
/// Cloned with the view it is part of.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reason {
    /// The file, as a path from its folder; None: the folder itself.
    pub file: Option<String>,
    /// The folder's name.
    pub folder: String,
}

/// A skill, as read. Cloned only in tests: the engine reads each listing afresh.
#[derive(Clone, Debug, PartialEq)]
pub struct Skill {
    pub name: String,
    pub description: String,
    /// The whole file, header and body, as the agents read it.
    pub text: String,
    /// The user's own skill's folder, with any files beside its `SKILL.md`; None: a1pa's.
    pub dir: Option<PathBuf>,
    /// Its header asks for it in every task (`always: true`): the user's own skills.
    pub always: bool,
    /// Its header's `paths` (globs, as Claude Code names them): present where the folders hold
    /// such files.
    pub paths: Vec<String>,
}

impl Skill {
    /// Whether it is the user's own (else a1pa's).
    pub fn own(&self) -> bool {
        self.dir.is_some()
    }
}

/// The skill in `text`; `dir`, the user's own skill's folder (whose name names a skill whose
/// header does not, as the agents read it). None: no header, or no name.
pub fn parse(text: &str, dir: Option<&Path>) -> Option<Skill> {
    let head = head::read(text)?;
    let name = head.name.or_else(|| {
        // Owned: the skill keeps its name.
        dir?.file_name().map(|n| n.to_string_lossy().into_owned())
    })?;
    Some(Skill {
        name,
        description: head.description,
        // Owned: the list keeps each skill's text, read once per listing.
        text: text.to_string(),
        // Owned: the skill keeps where its files are.
        dir: dir.map(Path::to_path_buf),
        always: head.always,
        paths: head.paths,
    })
}

/// Where the user's own skills live: `skills` beside the settings file.
pub fn own_folder(config: &Path) -> PathBuf {
    config
        .parent()
        .map_or_else(|| PathBuf::from("skills"), |p| p.join("skills"))
}

/// Every skill: a1pa's, then the user's own (read now from `folder`, each in a folder of its
/// name holding `SKILL.md`), one of the user's replacing a built-in one of its name. A file that
/// does not read is left out, and said in the log.
pub fn all(folder: &Path) -> Vec<Skill> {
    // Allocated: the list, a dozen skills, once per listing.
    let mut out: Vec<Skill> = BUILT_IN
        .iter()
        .filter_map(|(_, text)| parse(text, None))
        .collect();
    let Ok(entries) = std::fs::read_dir(folder) else {
        return out;
    };
    let mut own: Vec<Skill> = entries
        .flatten()
        .filter_map(|e| {
            let dir = e.path();
            let file = dir.join("SKILL.md");
            let text = std::fs::read_to_string(&file).ok()?;
            let skill = parse(&text, Some(&dir));
            if skill.is_none() {
                tracing::warn!("skill {}: no header", file.display());
            }
            skill
        })
        .collect();
    own.sort_by(|a, b| a.name.cmp(&b.name));
    for skill in own {
        match out.iter().position(|s| s.name == skill.name) {
            Some(k) => out[k] = skill,
            None => out.push(skill),
        }
    }
    out
}

/// What decides a skill's state, beside the skill itself.
#[derive(Clone, Copy, Debug)]
pub struct Situation<'a> {
    /// The conversation works in folders.
    pub folders: bool,
    /// Its agent works there with its own tools (a CLI's coding agent).
    pub coding: bool,
    pub windows: bool,
    /// Its agent reviews its own work adversarially (the conversation's choice, else the
    /// settings'): the condition of `adversarial-review`.
    pub review: bool,
    /// Its turns take the `ask` tool (`questions`): the condition of `decisions`.
    pub asks: bool,
    /// It holds a chat it started itself (a1pa's own reviewers of its turns aside; one the user
    /// detached is no longer its own): the condition of `orchestrator`. Read from the launch
    /// links, nothing kept for it.
    pub leads: bool,
    /// What is in production, as the user said it: the condition of the hard cutover's skills.
    pub cutover: Cutover,
    /// What each of its folders holds, as known (`facts`).
    pub facts: &'a [Arc<Facts>],
}

impl Situation<'_> {
    /// The first folder where `of` finds a file, with that file.
    fn first<'f>(&'f self, of: impl Fn(&'f Facts) -> Option<&'f str>) -> Option<Reason> {
        self.facts.iter().find_map(|f| {
            of(f).map(|file| Reason {
                // Owned: the reason travels to the interfaces.
                file: Some(file.to_string()),
                // Cloned: the reason names its folder.
                folder: f.name.clone(),
            })
        })
    }
}

/// Skill `skill`'s state for a conversation in situation `s`, under the user's `mode`, and what
/// made it present when a file or a folder did.
pub fn state(skill: &Skill, mode: Mode, s: &Situation) -> (State, Option<Reason>) {
    // The review's skill follows the review (its setting, the conversation's choice) alone, for
    // an agent that changes files and runs actions: a1pa's own turns do neither.
    if skill.name == REVIEW && !skill.own() {
        return match s.review && s.coding {
            true => (State::Present, None),
            false => (State::Absent, None),
        };
    }
    // The hard cutover's follow what the user said of the project and the conversation alone.
    let cut = match skill.name.as_str() {
        CUTOVER => Some(Cutover::Project),
        CUTOVER_FEATURE => Some(Cutover::Feature),
        _ => None,
    };
    // A user's own text under one of these names keeps their condition: it changes the words,
    // not when they apply.
    if let Some(cut) = cut {
        return match s.cutover == cut {
            true => (State::Present, None),
            false => (State::Absent, None),
        };
    }
    match mode {
        Mode::Off => return (State::Absent, None),
        Mode::Present => return (State::Present, None),
        Mode::Offered => return (State::Offered, None),
        Mode::Auto => {}
    }
    let present_or = |found: Option<Reason>, otherwise: State| match found {
        Some(r) => (State::Present, Some(r)),
        None => (otherwise, None),
    };
    // Offered where nothing tells the task: no folder, or folders that hold no code at all (a
    // new, empty one, where the user may well ask for a web page); absent where the folders hold
    // code of another kind.
    let told = s
        .facts
        .iter()
        .any(|f| f.rust.is_some() || f.web.is_some() || f.code.is_some());
    let by_folders = |found: Option<Reason>| {
        let otherwise = match s.folders && told {
            true => State::Absent,
            false => State::Offered,
        };
        present_or(found, otherwise)
    };
    if skill.own() {
        return match (skill.always, skill.paths.is_empty()) {
            (true, _) => (State::Present, None),
            (false, true) => (State::Offered, None),
            // Where nothing matched (a folder the walk does not enter, a file not there yet), the
            // agent still weighs it by its own paths.
            (false, false) => present_or(s.first(|f| f.first_match(&skill.paths)), State::Offered),
        };
    }
    match skill.name.as_str() {
        "natural-writing" | "unfinished-work" => (State::Present, None),
        "decisions" if s.asks => (State::Present, None),
        "decisions" => (State::Absent, None),
        "orchestrator" if s.leads => (State::Present, None),
        "rust" => by_folders(s.first(|f| f.rust.as_deref())),
        "frontend-design" => by_folders(s.first(|f| f.web.as_deref())),
        "testing" => present_or(s.first(|f| f.code.as_deref()), State::Offered),
        "agents-md" => present_or(s.first(|f| f.instructions.as_deref()), State::Absent),
        "quiet-windows" => match s.facts.first().filter(|_| s.folders) {
            Some(f) => (
                State::Present,
                Some(Reason {
                    file: None,
                    // Cloned: the reason names its folder.
                    folder: f.name.clone(),
                }),
            ),
            None => (State::Absent, None),
        },
        "windows-shell" if s.windows && s.coding => (State::Present, None),
        "windows-shell" => (State::Absent, None),
        _ => (State::Offered, None),
    }
}

#[cfg(test)]
mod tests;
