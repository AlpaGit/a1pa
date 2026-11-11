//! An agent of the user's own, through the Agent Client Protocol, or Pi's or OpenCode's own
//! (`[connector.agent]`, docs/CONNECTORS.md §1.4): how it starts and what it told of itself when
//! read. A preset fills it once; the user may change any of it.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// How an agent starts, and what it offers.
// Clone: part of `ConnectorConfig`, copied out of the settings' lock for each reader.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentSettings {
    /// The preset it was made from (`agents::presets`); None: set up from nothing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preset: Option<String>,
    /// The program: a name found on the PATH, or a path.
    pub command: String,
    /// How a1pa speaks with it; None: the Agent Client Protocol.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub protocol: Option<AgentProtocol>,
    /// The registry entry a1pa fetched its program from (`agents::fetched`), and can fetch
    /// again; None: the user's own program.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub registry: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub args: Vec<String>,
    /// Variables of the user's own, added to the environment it starts with.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub env: BTreeMap<String, String>,
    /// The variables whose value the screen hides (`env`'s names): display only, the file
    /// keeps them as typed (AGENTS.md §3, no security theater).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sensitive: Vec<String>,
    /// Its models, as it listed them; empty: it lets none be chosen (its own default runs).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub models: Vec<AgentModelSettings>,
    /// Whether it takes images, as it told; None: not read yet.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub images: Option<bool>,
    /// Its profiles (its own ways of working: Kiro's agents, another agent's modes), as it
    /// listed them; empty: it offers none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub profiles: Vec<AgentProfileSettings>,
    /// The profile a new session of its runs in, as it told; None: it offers none, or did not say.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub profile: Option<String>,
}

/// How a1pa speaks with an agent that does not speak the Agent Client Protocol.
// Clone, Copy: a tag, part of `AgentSettings`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AgentProtocol {
    /// Pi's own RPC mode (`pi --mode rpc`).
    Pi,
    /// OpenCode's server, by HTTP (`opencode serve`): the agent's command is its address.
    #[serde(rename = "opencode")]
    OpenCode,
}

/// A profile an agent listed.
// Clone: part of `AgentSettings`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentProfileSettings {
    pub id: String,
    /// Its name as the agent shows it, when it differs from the id.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// What the agent says of it, in its words.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub about: Option<String>,
}

impl AgentProfileSettings {
    /// Its name as the agent shows it, else its id.
    pub fn label(&self) -> &str {
        self.name.as_deref().unwrap_or(&self.id)
    }
}

/// A model an agent listed.
// Clone: part of `AgentSettings`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentModelSettings {
    pub id: String,
    /// Its name as the agent shows it, when it differs from the id.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The reasoning efforts it takes, as the agent offered them when read; empty: none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub efforts: Vec<String>,
}
