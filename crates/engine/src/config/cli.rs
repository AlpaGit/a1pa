//! An account's CLI as the user changed how it starts (`[connector.cli]`, docs/CONNECTORS.md
//! §1.5): another program, arguments of their own, variables of their own. And the models a
//! connector's user added or named (`[connector.own_models]`). Nothing here is needed: an
//! account runs the CLI found on the PATH, as it is, with the models its kind knows.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// How an account's CLI starts, beyond its defaults.
// Clone: part of `ConnectorConfig`, copied out of the settings' lock for each reader.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CliSettings {
    /// The program: a name found on the PATH, or a path; None: the CLI's own name on the PATH.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub program: Option<String>,
    /// Arguments added to each call's (Claude Code's turn, Codex's app server).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub args: Vec<String>,
    /// Variables of the user's own, set last: they win over the app's and over a1pa's.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub env: BTreeMap<String, String>,
    /// The variables whose value the screen hides (`env`'s names): display only, the file
    /// keeps them as typed (AGENTS.md §3, no security theater).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sensitive: Vec<String>,
}

impl CliSettings {
    pub fn is_default(&self) -> bool {
        *self == CliSettings::default()
    }

    /// Whether the CLI starts the same way under both: what the screen hides is no part of it.
    pub fn starts_as(&self, other: &CliSettings) -> bool {
        (&self.program, &self.args, &self.env) == (&other.program, &other.args, &other.env)
    }
}

/// Whether two connectors' CLIs start the same way (none set: the CLI's defaults).
pub fn same_start(a: Option<&CliSettings>, b: Option<&CliSettings>) -> bool {
    let bare = CliSettings::default();
    a.unwrap_or(&bare).starts_as(b.unwrap_or(&bare))
}

/// The models a connector's user added by hand, and their names for models.
// Clone: part of `ConnectorConfig`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct OwnModels {
    /// Ids sent as they are, after the connector's own: its CLI or its agent says whether it
    /// runs them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub added: Vec<String>,
    /// The user's name for a model, by id: a built-in one or one added.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub names: BTreeMap<String, String>,
}

impl OwnModels {
    pub fn is_default(&self) -> bool {
        *self == OwnModels::default()
    }
}
