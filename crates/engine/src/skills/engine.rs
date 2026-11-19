//! The skills as the engine hands them out: their states for a conversation (what its folders
//! hold, walked off the turns' way and kept a moment), the folder a coding agent loads, and
//! the settings page's list.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

use parking_lot::Mutex;
use serde::{Deserialize, Serialize};

use super::{Facts, Given, Mode, Reason, Setting, Situation, Skill, State};
use crate::conversations::now_ms;
use crate::{Engine, Inner};

/// How long what a folder holds is taken as known before it is walked again.
const FRESH_MS: i64 = 120_000;

/// What each folder holds, as last walked, and when. Shared: a walk lands from the blocking
/// pool, and the facts are read without copying their list of files.
#[derive(Default)]
pub(crate) struct FolderFacts(Mutex<HashMap<PathBuf, (i64, Arc<Facts>)>>);

/// A skill as the interfaces show it: what it is, how the user wants it, and its state in the
/// conversation shown, with what made it present. Cloned by the interfaces that keep a list.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SkillView {
    pub name: String,
    pub description: String,
    pub own: bool,
    pub mode: Mode,
    pub state: State,
    pub reason: Option<Reason>,
}

/// The skills for a conversation, as the interfaces show them. Cloned by the interfaces that
/// keep it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Skills {
    /// The conversation's agent gets them (every connector's turns, `turn`); false: the
    /// conversation has no connector yet.
    pub reaches: bool,
    pub list: Vec<SkillView>,
}

/// A skill judged for a conversation.
pub(crate) struct Judged {
    pub skill: Skill,
    pub mode: Mode,
    pub state: State,
    pub reason: Option<Reason>,
}

impl Inner {
    /// What each of `folders` holds, as known now. A folder never walked is walked now (a
    /// bounded walk, a few milliseconds: the first turn gets the same skills as the next ones);
    /// one not walked lately is walked again, now if `now` (a listing, off the interfaces'
    /// thread), else on the blocking pool (the next turn has it).
    fn facts_of(&self, folders: &[PathBuf], now: bool) -> Vec<Arc<Facts>> {
        let at = now_ms();
        // Allocated: each folder's facts (shared), and the folders to walk, a few at most.
        let mut out = Vec::with_capacity(folders.len());
        let mut stale = Vec::new();
        let mut walk_now = Vec::new();
        {
            let mut known = self.skill_facts.0.lock();
            for (k, f) in folders.iter().enumerate() {
                match known.get_mut(f) {
                    Some((when, facts)) => {
                        out.push(Some(Arc::clone(facts)));
                        if now || at - *when > FRESH_MS {
                            // Marked fresh now: one walk at a time per folder.
                            *when = at;
                            match now {
                                true => walk_now.push(k),
                                // Cloned: the walk owns the path it goes through.
                                false => stale.push(f.clone()),
                            }
                        }
                    }
                    None => {
                        out.push(None);
                        walk_now.push(k);
                    }
                }
            }
        }
        for k in walk_now {
            // Walked outside the lock: another listing goes on meanwhile.
            let facts = self.walked(&folders[k]);
            out[k] = Some(facts);
        }
        if !stale.is_empty()
            && let Some(inner) = self.me.get().and_then(std::sync::Weak::upgrade)
        {
            self.rt.spawn_blocking(move || {
                for f in stale {
                    inner.walked(&f);
                }
            });
        }
        out.into_iter().flatten().collect()
    }

    /// Walks `folder` and keeps what it holds, after what an earlier walk saw (`Facts::after`).
    fn walked(&self, folder: &PathBuf) -> Arc<Facts> {
        let mut facts = super::facts::scan(folder);
        let before = self
            .skill_facts
            .0
            .lock()
            .get(folder)
            .map(|(_, f)| Arc::clone(f));
        if let Some(before) = before {
            facts = facts.after(&before);
        }
        let facts = Arc::new(facts);
        // Owned: the map keeps the folder and what it holds.
        self.skill_facts
            .0
            .lock()
            .insert(folder.clone(), (now_ms(), Arc::clone(&facts)));
        facts
    }

    /// Every skill, how the user wants it, and its state in conversation `id` (none: one with
    /// no folder), with whether its agent gets them; `now`, the folders walked now when stale.
    pub(crate) fn skills_of(&self, id: Option<&str>, now: bool) -> (bool, Vec<Judged>) {
        // Read before the conversations' lock, never under it. Owned: a short id.
        let default = self
            .config
            .read()
            .default_pick
            .as_ref()
            .map(|p| p.connector.clone());
        let (folders, connector, review, child, unreleased, leads) = id
            .and_then(|id| {
                let convs = self.convs.lock();
                let m = convs.get(id)?;
                // Copied: the folders and the connector, read once per listing.
                Some((
                    m.folders.clone(),
                    // The pick turns run on: the conversation's, else the settings' default.
                    m.pick.as_ref().map(|p| p.connector.clone()).or(default),
                    m.review,
                    // A child is never reviewed on its own (`review`): the one that started it
                    // reads what it reports.
                    m.launched_by.is_some(),
                    // A conversation it launched works on the same feature (a sub-conversation,
                    // its reviewer, a work list's item).
                    crate::cutover::launched_unreleased(&convs, m),
                    // It has started a chat itself: one in the trash still counts, so the skills
                    // sent do not change when a child is put away; a1pa's own reviewer of a turn
                    // is not one it started.
                    convs
                        .iter()
                        .any(|c| !c.reviewer && c.launched_by.as_deref() == Some(id)),
                ))
            })
            .unwrap_or_default();
        let cutover = self.projects.cutover(&folders, unreleased);
        let (modes, kind, review, served) = {
            let cfg = self.config.read();
            let review = !child && review.unwrap_or_else(|| cfg.review());
            let found = connector.as_deref().and_then(|c| cfg.connector(c));
            let kind = found.map(|c| c.kind);
            // An OpenCode server takes none of a1pa's tools (`docs/CONNECTORS.md` §1.4).
            let served = found.is_none_or(|c| {
                c.agent.as_ref().and_then(|a| a.protocol)
                    != Some(crate::config::AgentProtocol::OpenCode)
            });
            // Copied: the user's modes, a few, once per listing.
            (cfg.skills.clone(), kind, review, served)
        };
        let coding =
            kind.is_some_and(|k| k.is_account() || k == crate::config::ConnectorKind::Agent);
        // Every turn of a1pa's reads them (`turn`), a CLI's coding agent lists them too.
        let reaches = kind.is_some();
        let facts = self.facts_of(&folders, now);
        // The `ask` tool: a CLI's or an agent's from the local MCP server, a1pa's own loop for a
        // conversation that began with it.
        let asks = served
            && (kind.is_some_and(|k| k.is_account() || k == crate::config::ConnectorKind::Agent)
                || id.is_some_and(|id| self.ask_tool_offered(id)));
        let s = Situation {
            folders: !folders.is_empty(),
            coding,
            windows: cfg!(windows),
            review,
            asks,
            leads,
            cutover,
            facts: &facts,
        };
        let list = super::all(&super::own_folder(&self.paths.config))
            .into_iter()
            .map(|skill| {
                let mode = modes.get(&skill.name).map_or(Mode::Auto, Setting::mode);
                let (state, reason) = super::state(&skill, mode, &s);
                Judged {
                    skill,
                    mode,
                    state,
                    reason,
                }
            })
            .collect();
        (reaches, list)
    }

    /// The plugin folder of the skills a coding agent gets among `all` (a conversation's,
    /// `skills_of`): those not absent there, written in a1pa's data folder (`deliver`); None:
    /// none. Writes the disk: off the async runtime (`turn_skills`).
    pub(crate) fn plugin_of(&self, all: &[Judged]) -> Option<PathBuf> {
        // Borrowed: the skills not absent, as the folder holds them.
        let given: Vec<Given> = all
            .iter()
            .filter(|j| j.state != State::Absent)
            .map(|j| Given {
                skill: &j.skill,
                unbound: j.mode != Mode::Auto || j.skill.always,
            })
            .collect();
        super::materialize(&self.paths.data, &given)
    }
}

impl Engine {
    /// Every skill, how the user wants it, and its state in conversation `id` (the one shown),
    /// its folders walked again now if they were not lately. Off the interfaces' thread.
    pub fn skills(&self, id: Option<&str>) -> Skills {
        let (reaches, all) = self.inner.skills_of(id, true);
        Skills {
            reaches,
            list: all
                .into_iter()
                .map(|j| SkillView {
                    name: j.skill.name,
                    description: j.skill.description,
                    own: j.skill.dir.is_some(),
                    mode: j.mode,
                    state: j.state,
                    reason: j.reason,
                })
                .collect(),
        }
    }

    /// `skills` for conversation `id`, none for an empty one (as a command of the host carries
    /// it).
    pub fn skills_in(&self, id: &str) -> Skills {
        self.skills((!id.is_empty()).then_some(id))
    }

    /// How the user wants skill `name`: nothing written at Auto.
    pub fn set_skill(&self, name: &str, mode: Mode) {
        self.set_config(|c| match mode {
            Mode::Auto => {
                c.skills.remove(name);
            }
            // Owned: the settings keep the name.
            _ => {
                c.skills.insert(name.to_string(), Setting::Known(mode));
            }
        });
    }

    /// Conversation `id`'s adversarial review (the skill `adversarial-review`); None: as the
    /// settings say. From its agent's next call on.
    pub fn set_review(&self, id: &str, on: Option<bool>) {
        self.inner.convs.lock().update(id, |m| m.review = on);
        self.inner.emit_conversations();
    }

    /// Where the user's own skills live (`skills` beside the settings file).
    pub fn skills_folder(&self) -> PathBuf {
        super::own_folder(&self.inner.paths.config)
    }
}

/// Makes `folder` if it is not there (the user's own skills go there) and shows it in the
/// system's file manager. Off the interfaces' thread: it touches the disk and starts a program.
pub fn show_folder(folder: &std::path::Path) {
    if let Err(e) = std::fs::create_dir_all(folder) {
        tracing::warn!("skills {}: {e}", folder.display());
    }
    crate::agents::open_in_system(&folder.to_string_lossy());
}
