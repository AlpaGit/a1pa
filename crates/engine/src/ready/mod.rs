//! Ready-made agents (docs/MEMORY.md §7.2): four agents a1pa ships, good with no setting, that a
//! conversation starts by `start_chat`'s `agent` and that `list_models` gives first, resolved.
//! Each carries what a preset carries (a model, an effort, a mode, a note on when to take it),
//! with one difference: its model is a rule, resolved when it is started among the connectors the
//! user has at that moment, so it follows them with nothing written (a connector added, removed
//! or signed out changes what it takes next time). No prompt goes with it: the note tells the
//! starting agent when to take it, the mode bounds it (Plan: it reads, changes nothing), and the
//! task it is given says the rest. Nothing tells it to save or hurry (AGENTS.md §3).
//!
//! The user may change one (a model fixed in place of the rule, its effort, its mode, its note) or
//! hide it from the agents: only what differs is kept in the settings (`[[agent]]`), nothing
//! written while none changed. a1pa's own reviewer takes the Reviewer while the settings' reviewer
//! model is Automatic (`review`), and a work list with no preset of its own takes the Worker and
//! the Reviewer (`worklists`).

mod engine;
pub mod said;

pub use engine::Now;

use alpaa_core::{Mode, Pick};
use serde::{Deserialize, Serialize};

use crate::ConnectorView;
use crate::config::Config;
use crate::connect::Offering;
use crate::providers::provider_of;

/// A ready-made agent.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Agent {
    /// Finds, reads and sums up, changing nothing.
    Explorer,
    /// Designs a plan, looks for a cause, weighs an architecture.
    Planner,
    /// Reads a diff or a plan with fresh eyes.
    Reviewer,
    /// Does a bounded piece of work that changes files.
    Worker,
}

/// How an agent's model is found when it starts, among the connectors that can take a call.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rule {
    /// The light model of the conversation's connector, else its middle one, else the
    /// conversation's own.
    Light,
    /// The most capable model of the conversation's connector.
    Best,
    /// The most capable model of another provider's connector, else of the conversation's.
    OtherBest,
    /// The conversation's own model and effort.
    Own,
}

impl Agent {
    pub const ALL: [Agent; 4] = [
        Agent::Explorer,
        Agent::Planner,
        Agent::Reviewer,
        Agent::Worker,
    ];

    /// Its name, as the tools and the settings file write it.
    pub fn name(self) -> &'static str {
        match self {
            Agent::Explorer => "explorer",
            Agent::Planner => "planner",
            Agent::Reviewer => "reviewer",
            Agent::Worker => "worker",
        }
    }

    pub fn named(name: &str) -> Option<Agent> {
        Agent::ALL
            .into_iter()
            .find(|a| a.name().eq_ignore_ascii_case(name.trim()))
    }

    /// When to take it, as the agents read it (English, words of a1pa's): never an economy.
    pub fn note(self) -> &'static str {
        match self {
            Agent::Explorer => {
                "Find things in the code or the docs, read them and sum them up, changing nothing; fast. Start several at once for separate questions."
            }
            Agent::Planner => {
                "Design a plan, find the cause of a bug, weigh an architecture or a hard choice, changing nothing."
            }
            Agent::Reviewer => {
                "Review a diff, a plan or a claim with fresh eyes: bugs, missed cases, what does not hold. Another provider's model when the user has one."
            }
            Agent::Worker => {
                "Carry out a bounded piece of work that changes files, owning it whole; give it everything it needs in the task."
            }
        }
    }

    pub fn rule(self) -> Rule {
        match self {
            Agent::Explorer => Rule::Light,
            Agent::Planner => Rule::Best,
            Agent::Reviewer => Rule::OtherBest,
            Agent::Worker => Rule::Own,
        }
    }

    /// Its effort when the user set none (None: the model's own, or the conversation's for the
    /// Worker), taken where the model takes it.
    pub fn effort(self) -> Option<&'static str> {
        match self {
            Agent::Explorer => Some("low"),
            Agent::Planner | Agent::Reviewer => Some("high"),
            Agent::Worker => None,
        }
    }

    /// Its mode when the user set none (None: the conversation's), never freer than the
    /// conversation that starts it.
    pub fn mode(self) -> Option<Mode> {
        match self {
            Agent::Explorer | Agent::Planner | Agent::Reviewer => Some(Mode::Plan),
            Agent::Worker => None,
        }
    }
}

/// Each agent's own rule, effort and mode, as the phone's page reads them with its texts
/// (`phone::web`): it shows and writes the agents without a copy of them.
pub(crate) fn for_page() -> serde_json::Value {
    let rule = |r: Rule| match r {
        Rule::Light => "light",
        Rule::Best => "best",
        Rule::OtherBest => "other",
        Rule::Own => "own",
    };
    Agent::ALL
        .map(|a| {
            serde_json::json!({
                "name": a.name(),
                "rule": rule(a.rule()),
                "effort": a.effort(),
                "mode": a.mode(),
            })
        })
        .into()
}

/// What the user changed of a ready-made agent, as the settings file keeps it (`[[agent]]`):
/// each field absent while it is a1pa's. Cloned with the settings it is part of.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Changed {
    /// The agent's name (`explorer`, `planner`, `reviewer`, `worker`).
    pub name: String,
    /// A model fixed in place of its rule: a connector and one of its models.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub connector: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effort: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mode: Option<Mode>,
    /// The user's own note, in place of a1pa's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub when: Option<String>,
    /// Hidden from the agents: `list_models` does not give it, `start_chat` does not take it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub hidden: bool,
    /// What a newer version wrote in it, written back as it was.
    #[serde(flatten, default)]
    pub more: toml::Table,
}

impl Changed {
    /// The same agent back to a1pa's: what this version knows of it goes, what a newer version
    /// wrote stays (AGENTS.md §5). Every interface's "Back to default".
    pub fn back(&self) -> Changed {
        Changed {
            // Owned: the settings keep the line.
            name: self.name.clone(),
            more: self.more.clone(),
            ..Default::default()
        }
    }

    /// Whether this version reads something changed in it ("Back to default" is offered).
    pub fn known(&self) -> bool {
        self.connector.is_some()
            || self.model.is_some()
            || self.effort.is_some()
            || self.mode.is_some()
            || self.when.is_some()
            || self.hidden
    }

    /// A mode this version reads in place of a newer one's kept as written: the line would
    /// say it twice.
    pub(crate) fn settled(mut self) -> Changed {
        if self.mode.is_some() {
            self.more.remove("mode");
        }
        self
    }

    /// Whether it changes nothing (its line goes from the file).
    pub fn is_default(&self) -> bool {
        self.connector.is_none()
            && self.model.is_none()
            && self.effort.is_none()
            && self.mode.is_none()
            && self.when.is_none()
            && !self.hidden
            && self.more.is_empty()
    }
}

/// The ready-made agents as this version reads them. One that names no agent of this version
/// (a newer one's), and a mode this version does not know, are kept as written and written back,
/// changing nothing here; one without its name is left out and logged, and the rest still reads.
pub(crate) fn lenient<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Vec<Changed>, D::Error> {
    let list = Vec::<toml::Value>::deserialize(d)?;
    // Owned: the settings keep them.
    Ok(list
        .into_iter()
        .filter_map(|v| {
            let toml::Value::Table(mut t) = v else {
                tracing::warn!("a ready-made agent of the settings file is no table");
                return None;
            };
            let unread_mode = t
                .get("mode")
                // Cloned: a value of a few characters, read as a mode.
                .filter(|m| Mode::deserialize((*m).clone()).is_err())
                .is_some();
            let mode = if unread_mode { t.remove("mode") } else { None };
            match Changed::deserialize(toml::Value::Table(t)) {
                Ok(mut c) => {
                    if let Some(mode) = mode {
                        c.more.insert("mode".into(), mode);
                    }
                    Some(c)
                }
                Err(e) => {
                    tracing::warn!("a ready-made agent of the settings file does not read: {e}");
                    None
                }
            }
        })
        .collect())
}

/// What the user changed of `agent`, if anything.
pub fn changed(cfg: &Config, agent: Agent) -> Option<&Changed> {
    cfg.agents
        .iter()
        .find(|c| c.name.trim().eq_ignore_ascii_case(agent.name()))
}

/// When to take `agent`: the user's own note, else a1pa's.
pub fn note_of(cfg: &Config, agent: Agent) -> &str {
    changed(cfg, agent)
        .and_then(|c| c.when.as_deref())
        .filter(|w| !w.trim().is_empty())
        .unwrap_or(agent.note())
}

/// Whether the agents see `agent` (the user hid none of them by default).
pub fn shown(cfg: &Config, agent: Agent) -> bool {
    !changed(cfg, agent).is_some_and(|c| c.hidden)
}

/// What `agent` runs on now for a conversation on `own` (its pick), among `views`, and in which
/// mode (None: the conversation's): the user's fixed model while its connector can take a call
/// and offers it, else its rule; a connector signed out or not installed is passed over. None:
/// nothing can run it.
pub fn resolve(
    cfg: &Config,
    agent: Agent,
    own: Option<&Pick>,
    views: &[ConnectorView],
) -> Option<(Pick, Option<Mode>)> {
    let set = changed(cfg, agent);
    let up = |id: &str| {
        views
            .iter()
            .find(|v| v.config.id == id && v.link.reachable())
    };
    let fixed = set.and_then(|c| {
        let view = up(c.connector.as_deref()?)?;
        let model = c.model.as_deref()?;
        Offering::of(view).offers(model).then_some((view, model))
    });
    let (view, model) = match fixed {
        Some(found) => found,
        None => by_rule(agent.rule(), own, views, &up)?,
    };
    let o = Offering::of(view);
    // The conversation's own pick, when the agent runs on its model.
    let same = own
        .filter(|p| p.connector == view.config.id && (p.model == model || o.same(&p.model, model)));
    // The user's effort, else the agent's, where the model takes it; the Worker keeps the
    // conversation's on the conversation's own model.
    let wanted = set.and_then(|c| c.effort.as_deref()).or(agent.effort());
    let effort = match wanted {
        Some(e) if o.takes_effort(model, e) => Some(e.to_string()),
        Some(_) => None,
        None => same.and_then(|p| p.effort.clone()),
    };
    let mode = mode_of(cfg, agent);
    // Owned: the child's meta keeps its pick.
    let pick = Pick {
        connector: view.config.id.clone(),
        model: model.to_string(),
        effort,
        // The conversation's speed for the Worker on its model; the others at their normal one.
        speed: same
            .filter(|_| agent.rule() == Rule::Own)
            .and_then(|p| p.speed.clone()),
    };
    Some((pick, mode))
}

/// The mode `agent` starts in (None: the conversation's), the user's else its own: never freer
/// than the conversation that starts it, which bounds it.
pub fn mode_of(cfg: &Config, agent: Agent) -> Option<Mode> {
    changed(cfg, agent).and_then(|c| c.mode).or(agent.mode())
}

/// What `agent` runs on now for a new conversation, as the settings show it in every interface
/// ("Automatic: Haiku 5.5"). None: nothing can run it.
pub fn for_new(
    cfg: &Config,
    agent: Agent,
    views: &[ConnectorView],
) -> Option<(Pick, Option<Mode>)> {
    resolve(cfg, agent, crate::new_pick(cfg).as_ref(), views)
}

/// The connector and model rule `rule` finds, the conversation's own pick being `own`.
fn by_rule<'v>(
    rule: Rule,
    own: Option<&'v Pick>,
    views: &'v [ConnectorView],
    up: &impl Fn(&str) -> Option<&'v ConnectorView>,
) -> Option<(&'v ConnectorView, &'v str)> {
    let mine = own.and_then(|p| up(&p.connector));
    // The conversation's own model, as its connector lists it, else as the conversation names
    // it (what it runs on now, an account's model listed by an alias): the rule's last resort.
    let as_own = || {
        let (view, p) = (mine?, own?);
        let o = Offering::of(view);
        let listed = o
            .models()
            .into_iter()
            .find(|m| *m == p.model || o.same(m, &p.model));
        let model = listed.unwrap_or(p.model.as_str());
        Some((view, model))
    };
    let best = |view: &'v ConnectorView| Offering::of(view).best_model().map(|m| (view, m));
    match rule {
        Rule::Own => as_own(),
        // A connector that lists no light model: its middle one, else the conversation's.
        Rule::Light => mine
            .and_then(|v| {
                let o = Offering::of(v);
                o.light_model().or_else(|| o.middle_model()).map(|m| (v, m))
            })
            .or_else(as_own),
        Rule::Best => mine.and_then(best).or_else(as_own),
        Rule::OtherBest => {
            let family = mine.map(|v| provider_of(&v.config));
            // Another provider whose catalog says which model is its best: a server's or an
            // agent's list says nothing of it (its first may be a small model on the machine).
            views
                .iter()
                .filter(|v| v.link.reachable())
                .filter(|v| !crate::connect::catalog(v.config.kind).is_empty())
                .filter(|v| Some(provider_of(&v.config)) != family)
                .find_map(best)
                .or_else(|| mine.and_then(best))
                .or_else(as_own)
        }
    }
}

/// The ready-made agents the agents see, resolved for conversation `own`, as `list_models` says
/// them first: one line each, then its note. `by_name`: the conversation's start_chat takes
/// `agent` (an older one copies the values).
pub(crate) fn for_agents(
    cfg: &Config,
    own: Option<&Pick>,
    views: &[ConnectorView],
    by_name: bool,
) -> String {
    use std::fmt::Write as _;
    // Allocated: the answer's lines, once per call.
    let mut out = String::new();
    for agent in Agent::ALL.into_iter().filter(|a| shown(cfg, *a)) {
        let Some((pick, mode)) = resolve(cfg, agent, own, views) else {
            continue;
        };
        if out.is_empty() {
            out.push_str(if by_name {
                "Ready-made agents (to start a chat as one, pass its name as start_chat's agent; what you pass beside it wins):\n"
            } else {
                "Ready-made agents (to start a chat as one, pass its connector, model, effort and mode to start_chat):\n"
            });
        }
        let _ = write!(
            out,
            "  \"{}\": {} {}",
            agent.name(),
            pick.connector,
            pick.model
        );
        if let Some(e) = &pick.effort {
            let _ = write!(out, ", effort {e}");
        }
        // The freest, which the conversation bounds, is the conversation's own.
        let word = match mode {
            Some(Mode::Plan) => "mode plan",
            Some(Mode::Supervised) => "mode supervised",
            Some(Mode::Edits) => "mode edits",
            Some(Mode::Auto) => "mode auto",
            Some(Mode::Full) | None => "your mode",
        };
        let _ = write!(out, ", {word}");
        // One line: the user's own note may hold line breaks. Allocated: its words, once per
        // agent listed.
        let note = note_of(cfg, agent).split_whitespace().collect::<Vec<_>>();
        let _ = writeln!(out, ". When to use it: {}", note.join(" "));
    }
    out
}

#[cfg(test)]
mod tests;
